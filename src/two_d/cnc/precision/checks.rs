//! Topological ordering and geometric checks on the actual emitted paths.
use super::*;
use crate::irregular::{IrregularBin, IrregularOptions, Shape2D};
use geo::{
    BoundingRect, Coord, Distance, Euclidean, LineString, MultiPolygon, Polygon, Relate,
    Validation, coordinate_position::CoordPos, dimensions::Dimensions,
};
use rstar::{
    AABB, RTree,
    primitives::{GeomWithData, Rectangle},
};

fn envelope(path: &PrecisionPath) -> (AABB<[f64; 2]>, f64) {
    let mut lo = [path.start.x, path.start.y];
    let mut hi = lo;
    let mut prev = path.start;
    for s in &path.segments {
        let (c, r) = match *s {
            Segment::Line { end } => (end, 0.),
            Segment::Arc { center, .. } => (center, length(prev, center)),
        };
        lo[0] = lo[0].min(c.x - r);
        lo[1] = lo[1].min(c.y - r);
        hi[0] = hi[0].max(c.x + r);
        hi[1] = hi[1].max(c.y + r);
        prev = end(s);
    }
    // A transformed tangent may land just beyond a reconstructed radius.
    // Widen both the index search and the contact test. This can only add
    // prerequisites, never relax required spacing between paths.
    let scale = lo.into_iter().chain(hi).map(f64::abs).fold(0., f64::max);
    let error = 16. * f64::EPSILON * scale;
    (AABB::from_corners(lo.map(|v| v - error), hi.map(|v| v + error)), error)
}

// Winding around a witness. The principal angle is sufficient for a line or
// an arc whose supporting circle excludes the witness. From inside a circle,
// the ray rotates monotonically in the direction of traversal, even on a
// major arc. Boundary contact conservatively requires the enclosed cut first.
fn inside(p: Point, path: &PrecisionPath, error: f64) -> bool {
    let mut a = path.start;
    let mut winding = 0.;
    for segment in &path.segments {
        let b = end(segment);
        if length(p, b) <= error {
            return true;
        }
        let cross = (a.x - p.x) * (b.y - p.y) - (a.y - p.y) * (b.x - p.x);
        let dot = (a.x - p.x) * (b.x - p.x) + (a.y - p.y) * (b.y - p.y);
        let mut angle = cross.atan2(dot);
        if let Segment::Arc { center, clockwise, .. } = *segment {
            let r = length(a, center);
            let d = length(p, center);
            if (d - r).abs() <= error
                && sweep(a, p, center, clockwise).abs()
                    <= sweep(a, b, center, clockwise).abs() + error / r
            {
                return true;
            }
            if d < r {
                let sign = if clockwise { -1. } else { 1. };
                angle = if a == b { sign * TAU } else { sign * (sign * angle).rem_euclid(TAU) };
            }
        } else if dot <= 0. && cross.abs() <= error * length(a, b) {
            return true;
        }
        winding += angle;
        a = b;
    }
    winding.abs() > std::f64::consts::PI
}

pub(super) fn dependencies(paths: &mut [PrecisionPath]) -> Result<(), CncError> {
    let index = RTree::bulk_load(
        paths
            .iter()
            .enumerate()
            .filter(|(_, p)| p.hole_index.is_none())
            .map(|(id, p)| GeomWithData::new([p.start.x, p.start.y], id))
            .collect(),
    );
    let mut edges: usize = paths.iter().map(|p| p.after.len()).sum();
    for i in 0..paths.len() {
        if paths[i].hole_index.is_none() {
            continue;
        }
        let (bounds, error) = envelope(&paths[i]);
        for candidate in index.locate_in_envelope_intersecting(bounds) {
            let outer = candidate.data;
            if !paths[outer].after.contains(&i) && inside(paths[outer].start, &paths[i], error) {
                edges += 1;
                check_dependencies(edges)?;
                paths[i].after.push(outer);
            }
        }
        paths[i].after.sort_unstable();
    }
    Ok(())
}

fn ring(path: &PrecisionPath) -> LineString {
    LineString(
        std::iter::once(path.start)
            .chain(path.segments.iter().map(end))
            .map(|p| Coord { x: p.x, y: p.y })
            .collect(),
    )
}

fn fixture(
    shape: &Shape2D,
    options: &PrecisionOptions,
    budget: &mut usize,
) -> Result<(MultiPolygon, f64), CncError> {
    let mut margin: f64 = 0.;
    let mut line = |source: &Contour2D| -> Result<_, CncError> {
        if !matches!(source, Contour2D::Polygon { .. }) {
            margin = options.max_deviation;
        }
        Ok(ring(&project(source, None, options, budget)?))
    };
    let mut polygons = Vec::new();
    for component in &shape.components {
        polygons.push(Polygon::new(
            line(&component.exterior)?,
            component.holes.iter().map(&mut line).collect::<Result<_, _>>()?,
        ));
    }
    let geometry = MultiPolygon(polygons);
    if !geometry.is_valid() {
        return Err(CncError::Geometry(
            "ambiguous stock or defect boundary at this tolerance".into(),
        ));
    }
    Ok((geometry, margin))
}

fn overlap(a: &MultiPolygon, b: &MultiPolygon, gap: f64) -> bool {
    a.relate(b).get(CoordPos::Inside, CoordPos::Inside) == Dimensions::TwoDimensional
        || (gap > 0. && Euclidean.distance(a, b) < gap)
}

pub(super) fn validate(
    paths: &[PrecisionPath],
    bin: &IrregularBin,
    limits: &IrregularOptions,
    options: &PrecisionOptions,
) -> Result<(), CncError> {
    // Stock and defect boundaries never snap to the output grid. Reserve
    // their full possible chord error before accepting a clearance.
    let check = PrecisionOptions {
        resolution: None,
        max_deviation: options.max_deviation.min(options.convert(limits.curve_tolerance)),
        ..options.clone()
    };
    let mut budget = 4_000_000;
    let (stock, margin) = fixture(&bin.shape, &check, &mut budget)?;
    let clearance = options.convert(bin.spacing.max(limits.bin_spacing)) + margin;
    let defects = bin
        .defects
        .iter()
        .map(|d| fixture(d, &check, &mut budget))
        .collect::<Result<Vec<_>, _>>()?;
    let spacing = options.convert(limits.item_spacing);
    let mut index = RTree::<GeomWithData<Rectangle<[f64; 2]>, MultiPolygon>>::new();
    for group in paths.chunk_by(|a, b| a.placement_index == b.placement_index) {
        let mut polygons = Vec::new();
        let mut holes = Vec::new();
        for p in group {
            if p.hole_index.is_some() {
                holes.push(ring(p));
            } else {
                polygons.push(Polygon::new(ring(p), std::mem::take(&mut holes)));
            }
        }
        let material = MultiPolygon(polygons);
        let fail = |reason: &str| {
            CncError::Geometry(format!(
                "placement {} after approximation: {reason}",
                group[0].placement_index
            ))
        };
        if !material.is_valid() {
            return Err(fail("invalid polygon topology"));
        }
        if !stock.relate(&material).is_covers()
            || (clearance > 0.
                && stock
                    .iter()
                    .flat_map(|p| std::iter::once(p.exterior()).chain(p.interiors()))
                    .any(|edge| Euclidean.distance(edge, &material) < clearance))
        {
            return Err(fail("stock containment or margin"));
        }
        if defects.iter().any(|(defect, margin)| {
            overlap(defect, &material, options.convert(limits.defect_spacing) + margin)
        }) {
            return Err(fail("defect clearance"));
        }
        let b = material.bounding_rect().ok_or_else(|| fail("empty polygon"))?;
        let envelope = |gap: f64| {
            AABB::from_corners(
                [b.min().x - gap, b.min().y - gap],
                [b.max().x + gap, b.max().y + gap],
            )
        };
        if index
            .locate_in_envelope_intersecting(envelope(spacing))
            .any(|other| overlap(&other.data, &material, spacing))
        {
            return Err(fail("overlap or item clearance"));
        }
        index.insert(GeomWithData::new(Rectangle::from_aabb(envelope(0.)), material));
    }
    Ok(())
}
