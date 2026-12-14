# Build and release

Keep `cut-planning` and the matching `bin-packing` checkout side by side.
The Rust dependency uses that path during development and the version in
[Cargo.toml](../Cargo.toml) on crates.io. The npm build copies matching packing
types into each package. Neither JavaScript package requires a solver install.

Set absolute `CARGO_TARGET_DIR`, `CUT_PLANNING_DIST` and `TMPDIR` paths outside
the checkout. Use the pinned Rust toolchain, Node 26, TypeScript, Taplo, typos,
the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` at the version in
Cargo.lock. Set `WASM_BINDGEN` or `TSC_PATH` to use a local executable or
TypeScript compiler script.

```sh
./scripts/check-quality.sh
npm --prefix bindings run build
./scripts/check-artifact.sh
```

Use `npm --prefix bindings/node run build` for just the host addon and
`npm --prefix bindings/wasm run build` for just WebAssembly. Set
`BIN_PACKING_NODE` to the built native solver directory and `BIN_PACKING_WASM`
to its Node WASM entry file for `./scripts/check-bindings.sh --skip-build`.
Set `PLAYWRIGHT_PATH` to the installed Playwright package for browser tests.

## Registry boundary

1. Publish Bin Packing first. Keep the solver tag in
   [verify.yml](../.github/workflows/verify.yml) aligned with the Cargo dependency.
2. Rehearse with **Run workflow**. This checks six native installations, the
   complete npm tarball set and a Cargo publish dry run. Dispatch never publishes.
3. Configure [npm trusted publishing](https://docs.npmjs.com/trusted-publishers/)
   for both packages and the six optional dependencies, and
   [crates.io trusted publishing](https://crates.io/docs/trusted-publishing)
   for the crate. Register the repository and `verify.yml`. If a registry requires
   an initial upload, bootstrap from the verified release before enabling automation.
4. A stable `vMAJOR.MINOR.PATCH` tag push publishes the tested npm tarballs,
   Rust crate and GitHub release. For a partial release, check registry versions
   and recover only missing artifacts from the same build.
