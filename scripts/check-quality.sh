#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo fmt --manifest-path fuzz/Cargo.toml -- --check
taplo fmt --check
typos
node scripts/check-release.mjs
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo clippy --manifest-path fuzz/Cargo.toml --locked --bins -- -D warnings
cargo test --workspace --all-targets --all-features --locked
cargo test --doc --all-features --locked
cargo doc -p cut-planning --all-features --locked --no-deps --document-private-items
for flags in '' one-d two-d three-d irregular parallel; do
  cargo check -p cut-planning --no-default-features --features "$flags" --locked
done
for flags in one-d two-d optimize irregular; do
  cargo check -p cut-planning-js --no-default-features --features "$flags" --locked
done
