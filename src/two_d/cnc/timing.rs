use super::*;

/// Optional calibration for travel between operations. Cutting feed remains constant.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MotionProfile {
    /// Symmetric acceleration and deceleration, stock units per second squared.
    pub rapid_acceleration: Option<f64>,
    /// Load, reference and unload overhead once per nonempty sheet, in seconds.
    pub load_seconds: f64,
    /// Initial tool. None means the first requested tool is already loaded.
    pub mounted_tool: Option<usize>,
}

pub(super) struct Timing<'a> {
    pub machine: &'a Machine,
    pub profile: MotionProfile,
    // Irregular contours can index signed coordinates by their sorted rank.
    // Integer operation callers always use their original physical grid.
    #[cfg(feature = "irregular")]
    pub axes: Option<&'a [Vec<f64>; 2]>,
}

impl<'a> Timing<'a> {
    pub fn new(machine: &'a Machine, profile: MotionProfile) -> Result<Self, CncError> {
        machine.validate()?;
        if profile.rapid_acceleration.is_some_and(|a| !a.is_finite() || a <= 0.)
            || !profile.load_seconds.is_finite()
            || profile.load_seconds < 0.
            || profile.mounted_tool.is_some_and(|i| i >= machine.tools.len())
        {
            return Err(CncError::InvalidParameter("motion profile"));
        }
        Ok(Self {
            machine,
            profile,
            #[cfg(feature = "irregular")]
            axes: None,
        })
    }
    pub fn home(&self) -> [u32; 2] {
        #[cfg(feature = "irregular")]
        if let Some(axes) = self.axes {
            return std::array::from_fn(|i| axes[i].partition_point(|&v| v < 0.) as u32);
        }
        [0, 0]
    }
    pub fn coords(&self, point: [u32; 2]) -> [f64; 2] {
        #[cfg(feature = "irregular")]
        if let Some(axes) = self.axes {
            return [axes[0][point[0] as usize], axes[1][point[1] as usize]];
        }
        [f64::from(point[0]), f64::from(point[1])]
    }
    pub fn travel(&self, from: Option<&Operation>, to: &Operation) -> f64 {
        let a = from.map_or_else(|| self.home(), |op| op.end);
        #[cfg(feature = "irregular")]
        if let Some(axes) = self.axes {
            let delta = |i: usize| axes[i][a[i] as usize] - axes[i][to.start[i] as usize];
            return delta(0).hypot(delta(1));
        }
        distance(a, to.start)
    }
    pub fn changed(&self, prev: Option<&Operation>, op: &Operation) -> bool {
        prev.map(|p| p.tool).or(self.profile.mounted_tool).is_some_and(|t| t != op.tool)
    }
    pub fn rapid(&self, length: f64) -> f64 {
        if length == 0. {
            return 0.;
        }
        let Some(a) = self.profile.rapid_acceleration else {
            return length / self.machine.rapid_per_minute * 60.;
        };
        let v = self.machine.rapid_per_minute / 60.;
        if length <= v * (v / a) { 2. * (length / a).sqrt() } else { length / v + v / a }
    }
}

/// Select an order using the calibrated travel time of each leg.
///
/// # Errors
/// Rejects invalid timing or operations, cycles and non-finite results.
pub fn plan_profiled_route(
    machine: &Machine,
    ops: &[Operation],
    profile: MotionProfile,
) -> Result<Route, CncError> {
    let timing = Timing::new(machine, profile)?;
    validate_operations(machine, ops)?;
    route::schedule(&timing, ops)
}
