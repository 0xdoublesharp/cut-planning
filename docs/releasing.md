# Build and release

## Build from source

Run the Rust example with the toolchain in [rust-toolchain.toml](../rust-toolchain.toml).

```sh
git clone --depth 1 --branch v0.9.1 https://github.com/0xdoublesharp/bin-packing.git
git clone https://github.com/0xdoublesharp/cut-planning.git
cd cut-planning
cargo run --locked --example saw_planner
```

This prints the three passes for four equal panels as JSON. To use the
crate from a neighboring Rust project, run `cargo add --path ../cut-planning`.

## Build the JavaScript packages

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
Set `PLAYWRIGHT_PATH` to Playwright for browser tests and `WEBPACK_PATH` to
webpack for the production bundle check.

With the native package built, run `node examples/plywood.mjs > cuts.html`
from the checkout with `CUT_PLANNING_DIST` still set. Open the guide offline.
Use `node examples/contours.mjs` to compare CNC routes with and without
a shared edge.

## Coverage and proofs

Use the same environment as the package build. The [coverage job](../.github/workflows/coverage.yml)
installs the pinned Rust nightly and LLVM tools. Run
`./scripts/check-coverage.sh` to check the 99% minimum for both production
lines and branches.

For the [proof suite](../scripts/check-proofs.sh), install the Lean toolchain
in [lean-toolchain](../proofs/lean-toolchain) with Elan, plus Java and TLAPS.
Set `TLA2TOOLS` to the absolute path to `tla2tools.jar`. With the packages
built, run the following from the Cut Planning checkout.

```sh
export CUT_PLANNING_PROOFS="$(mktemp -d "$TMPDIR/packing-proofs.XXXXXXXX")"
git -C ../bin-packing archive HEAD:proofs | tar -xf - -C "$CUT_PLANNING_PROOFS"
./scripts/check-proofs.sh
```

Lean checks certificates from Rust and the JavaScript packages. TLAPS proves
the cut and ownership rules. TLC checks the finite workshop model and the
cut traces.

[Lean and TLA+](../.github/workflows/proofs.yml) run on proof changes, on
Rust planner changes reaching `main`, and on manual dispatch. The hosted
job checks Rust certificates. Use the local package builds above to include
JavaScript certificates.

## First publication with a release candidate

Bin Packing must be on crates.io at the required version and the matching
GitHub tag must exist. Match the version in [Cargo.toml](../Cargo.toml)
and the default tag in [the release workflow](../.github/workflows/release.yml).
The path dependency alone cannot pass a registry dry run.

1. Set the crate, bindings, lockfiles and optional dependencies to `0.1.0-rc.1`.
   Push the candidate to `main` and verify CI, coverage and proofs.
   Restrict who can push release tags. Check that you can publish a new
   crate and publish under the npm organization.
2. In **Actions → Release Cut Planning → Run workflow**, select
   `main` and the matching Bin Packing tag. This reuses the Linux x64, wrapper and
   WASM packages tested by [CI](../.github/workflows/ci.yml), builds the
   other five native targets, verifies eight npm archives and runs `cargo publish --dry-run`.
   Manual runs never upload to either registry.
3. In a clean checkout of that same commit, set `RUN_ID` to the successful run
   ID from its URL. Verify the commit and download the tested files.

```sh
set -eu
test -z "$(git status --porcelain)"
test "$(gh run view "$RUN_ID" --json headSha --jq .headSha)" = "$(git rev-parse HEAD)"
test "$(gh run view "$RUN_ID" --json conclusion --jq .conclusion)" = success
stage=$(mktemp -d "$TMPDIR/cut-release.XXXXXXXX")
gh run download "$RUN_ID" --pattern 'npm-*' --dir "$stage"
mkdir "$stage/packages"
cp "$stage"/npm-*/*.tgz "$stage/packages/"
node scripts/check-release.mjs "$stage/packages"
cargo publish -p cut-planning --locked --dry-run
```

4. **The next uploads are public and versions are immutable.** Use the
   [crates.io token page](https://crates.io/settings/tokens) to create a
   short-lived token with permission to publish a new crate. Use
   [`cargo login`](https://doc.rust-lang.org/cargo/commands/cargo-login.html)
   at its prompt and run `cargo publish -p cut-planning --locked`. Revoke
   the temporary token and clear that login with `cargo logout`.
5. Use `npm login` and `npm whoami` with an authorized account and 2FA.
   From the same shell, publish the verified archives in this order. The
   wrapper depends on the six platform packages. These initial local
   uploads lack GitHub Actions provenance.

```sh
for archive in "$stage"/packages/*-darwin-* "$stage"/packages/*-linux-* \
  "$stage"/packages/*-win32-* "$stage"/packages/*-wasm-* \
  "$stage"/packages/*-planning-[0-9]*; do
  npm publish "$archive" --ignore-scripts --access public --tag next
done
```

6. Confirm all eight versions on npm and the crate on crates.io. Check
   `npm dist-tag ls PACKAGE` for each first upload. Verify that `next`
   points to the candidate and check whether npm also assigned `latest`.
   If it did, remove only the candidate's `latest` alias before stable
   publication. Keep `next` on the candidate.
7. Under
   **GitHub → Settings → Secrets and variables → Actions → Variables**, add
   the repository variable `MANUALLY_PUBLISHED_TAG` with value `v0.1.0-rc.1`.
   Push that tag on the rehearsed commit. [release.yml](../.github/workflows/release.yml)
   rechecks the artifacts and creates the GitHub prerelease. Only that exact
   tag skips registry uploads. Leave the variable in place to protect retries.

## Trusted publishing for subsequent versions

Both registries use **GitHub Actions**, owner `0xdoublesharp`, repository
`cut-planning`, workflow filename `release.yml` and an empty environment.
The release job already requests `id-token: write`. Keep registry tokens
out of repository secrets.

* **crates.io** — As a crate owner, open **cut-planning → Settings →
  Trusted Publishing → Add → GitHub** and save those fields.
  [crates.io setup](https://crates.io/docs/trusted-publishing)
* **npm** — Just before the next release, open **Packages → each package →
  Settings → Trusted publishing → GitHub Actions**. Allow direct
  `npm publish`. Stage-only access cannot run this workflow. Save once for
  `@0xdoublesharp/cut-planning`, once for `@0xdoublesharp/cut-planning-wasm`
  and once per full name in [optionalDependencies](../bindings/node/package.json).
  The first successful automated publish must occur within two days of
  creating each configuration. Recreate expired entries.
  [npm setup](https://docs.npmjs.com/trusted-publishers/)

For a new set of npm publishers, [npm trust](https://docs.npmjs.com/cli/v11/commands/npm-trust/)
can save all eight entries from the repository root. This changes package
settings. Use npm 11.15 or later with 2FA and package write access.
Check existing entries first with `npm trust list PACKAGE`.

```sh
for package in $(node -p 'const p = require("./bindings/node/package.json");
  [p.name, p.name + "-wasm", ...Object.keys(p.optionalDependencies)].join("\n")'); do
  npm trust github "$package" --repo 0xdoublesharp/cut-planning \
    --file release.yml --allow-publish || break
  sleep 2
done
```

## Releases with OIDC

For the first stable release, change all package versions to `0.1.0` and
switch installation examples from the candidate to the stable packages.
Leave `MANUALLY_PUBLISHED_TAG` set to the original bootstrap tag.

For each release, check CI, coverage and proofs on `main`, then rehearse
that commit by manual dispatch. Push the matching `vMAJOR.MINOR.PATCH` tag
on the same commit to publish the crate, npm packages under `latest`, and
the GitHub release. A `-rc.N` suffix selects npm `next` and a GitHub
prerelease. Verify the published versions, npm provenance, crate checksum
and a clean install. After a partial upload, check each registry and recover only
missing artifacts from the same run.
