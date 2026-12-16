//! Run `cargo run --release --example cnc_stream_scale` for isolated cases,
//! or append `-- SHEETS PIECES_PER_SHEET OPERATIONS_PER_PIECE` for one case.
//! RSS snapshots include the input, packing storage and allocator reserves.
//! The memory regression separately measures live Rust allocations on the
//! delivery thread. The counting allocator is linked only by this example.

use std::{env, error::Error, process::Command, time::Instant};

use cut_planning::two_d::{CandidateOptions2D, RectDemand2D, Sheet2D, TwoDProblem, cnc::*};
use serde_json::json;

fn rss_kib() -> Option<u64> {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    std::str::from_utf8(&output.stdout).ok()?.trim().parse().ok()
}

fn open(sheets: usize, pieces: usize, passes: usize) -> Result<CncSession, Box<dyn Error>> {
    let quantity = sheets.checked_mul(pieces).ok_or("piece count overflow")?;
    if quantity == 0 || passes == 0 || pieces.saturating_mul(passes) > 250_000 {
        return Err("expected positive counts and at most 250,000 operations on each sheet".into());
    }
    let problem = TwoDProblem {
        sheets: vec![Sheet2D {
            name: "stock".into(),
            width: pieces.try_into()?,
            height: 1,
            quantity: Some(sheets),
            kerf: 0,
            cost: 1.,
            edge_kerf_relief: false,
        }],
        demands: vec![RectDemand2D {
            name: "part".into(),
            width: 1,
            height: 1,
            quantity,
            can_rotate: false,
        }],
    };
    let machine = Machine {
        tools: vec![Tool { feed_per_minute: 60., clearance: 0 }],
        rapid_per_minute: 600.,
        change_seconds: 0.,
        engage_seconds: 0.1,
    };
    let template = (0..passes)
        .map(|pass| Operation {
            tool: 0,
            start: [0, 0],
            end: [1, 0],
            distance: 1.,
            after: pass.checked_sub(1).into_iter().collect(),
        })
        .collect();
    Ok(start_cnc(
        problem,
        Default::default(),
        &CandidateOptions2D { max_solves: 1, ..Default::default() },
        machine,
        vec![template],
        Some(MotionProfile { load_seconds: 30., ..Default::default() }),
        Default::default(),
    )?)
}

fn run(sheets: usize, pieces: usize, passes: usize) -> Result<(), Box<dyn Error>> {
    let input_rss = rss_kib();
    let start = Instant::now();
    let mut session = open(sheets, pieces, passes)?;
    let quantity = sheets * pieces;
    let ranking = start.elapsed();
    let operations = quantity as u64 * passes as u64;
    assert_eq!(session.summary().sheet_count, sheets);
    assert_eq!(session.summary().operation_count, operations);
    let ranked_rss = rss_kib();
    let mut samples = Vec::new();
    let mut machine_seconds = 0.;
    let mut first = None;
    let mut delivery = std::time::Duration::ZERO;
    for index in 0..sheets {
        let pull = Instant::now();
        let sheet = session.next_sheet()?.ok_or("missing sheet")?;
        delivery += pull.elapsed();
        first.get_or_insert(ranking + delivery);
        assert_eq!(sheet.sheet_index, index);
        assert_eq!(sheet.stock_index, 0);
        assert_eq!(sheet.layout.placements.len(), pieces);
        assert_eq!(sheet.demand_indices, vec![0; pieces]);
        assert!(sheet.copy_indices.into_iter().eq(index * pieces..(index + 1) * pieces));
        let plan = sheet.plan;
        assert_eq!(plan.operations.len(), pieces * passes);
        assert_eq!(plan.route.order.len(), pieces * passes);
        // Each copy is a chain. Replay without retaining earlier sheets.
        let mut next = vec![0; pieces];
        for &id in &plan.route.order {
            let placement = plan.placement_indices[id];
            assert_eq!(id, placement * passes + next[placement]);
            next[placement] += 1;
        }
        assert!(next.iter().all(|&count| count == passes));
        machine_seconds += plan.route.total_seconds;
        if index == 0 || index == sheets / 2 || index + 1 == sheets {
            samples.push((index + 1, rss_kib()));
        }
    }
    assert!(session.next_sheet()?.is_none());
    assert_eq!(machine_seconds, session.summary().total_seconds);
    println!(
        "{}",
        json!({
            "sheets": sheets, "pieces": quantity, "operations": operations,
            "ranking_ms": ranking.as_secs_f64() * 1000.,
            "first_sheet_ms": first.expect("positive count").as_secs_f64() * 1000.,
            "delivery_ms": delivery.as_secs_f64() * 1000.,
            "machine_seconds": machine_seconds,
            "input_rss_kib": input_rss, "ranked_rss_kib": ranked_rss,
            "sheet_rss_kib": samples, "finished_rss_kib": rss_kib(),
        })
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let counts = env::args().skip(1).map(|s| s.parse()).collect::<Result<Vec<usize>, _>>()?;
    match counts.as_slice() {
        &[sheets, pieces, passes] => run(sheets, pieces, passes),
        [] => {
            // Use a fresh process for each workload to isolate allocator reserves.
            let exe = env::current_exe()?;
            for case in [
                [10, 1, 4096],
                [100, 1, 4096],
                [1000, 1, 4096],
                [2, 1, 300],
                [21, 1, 50_000],
                [50, 2000, 25],
                [100, 10_000, 25],
            ] {
                if !Command::new(&exe).args(case.map(|n| n.to_string())).status()?.success() {
                    return Err(format!("stream workload {case:?} failed").into());
                }
            }
            Ok(())
        }
        _ => Err("usage: cnc_stream_scale [sheets pieces_per_sheet operations_per_piece]".into()),
    }
}

// Separate the temporary packing allocations from the retained session plus
// the incremental high-water mark of pulling and discarding complete sheets.
#[cfg(test)]
fn delivery_peak(sheets: usize) -> u64 {
    let mut stream = None;
    let setup = allocation_counter::measure(|| {
        stream = Some(open(sheets, 1, 4096).expect("fixed-size memory fixture"));
    });
    let mut stream = stream.expect("open");
    let delivery = allocation_counter::measure(|| {
        while let Some(sheet) = stream.next_sheet().expect("pull") {
            std::hint::black_box(sheet);
        }
    });
    assert_eq!(stream.delivered(), sheets);
    let retained = u64::try_from(setup.bytes_current).expect("live session");
    let peak = retained + delivery.bytes_max;
    println!(
        "{sheets} sheets, setup peak {} B, retained {retained} B, delivery peak {peak} B",
        setup.bytes_max
    );
    peak
}

#[test]
fn repeated_sheet_delivery_stays_within_ten_percent() {
    delivery_peak(10);
    let baseline = delivery_peak(100);
    let scaled = delivery_peak(1000);
    assert!(baseline > 0 && scaled * 10 <= baseline * 11, "{baseline} to {scaled} bytes");
}
