#![cfg(feature = "two-d")]
#[path = "support/invariants.rs"]
mod invariants;

#[test]
fn replay_seeded_jobs() {
    let mut seed = 42_u32;
    for _ in 0..128 {
        let mut input = [0; 100];
        for b in &mut input {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (seed >> 24) as u8;
        }
        invariants::check(&input);
    }
}
