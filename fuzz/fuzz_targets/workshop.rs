#![no_main]

#[path = "../../tests/support/invariants.rs"]
mod invariants;
libfuzzer_sys::fuzz_target!(|bytes: &[u8]| invariants::check(bytes));
