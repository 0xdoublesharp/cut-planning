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
Set `PLAYWRIGHT_PATH` to Playwright for browser tests and `WEBPACK_PATH` to
webpack for the production bundle check.

## First publication

Bin Packing must be on crates.io at the required version and the matching
GitHub tag must exist. For 0.1.0 those are `bin-packing 0.8.0` and `v0.8.0`.
The path dependency alone cannot pass a registry dry run.

1. Create the public `0xdoublesharp/cut-planning` repository, push the reviewed
   commit to `main` and enable GitHub Actions. Restrict who can push `v*` tags.
   Confirm access to publish under the npm organization and to create a crate.
2. In **Actions → Verify and release Cut Planning → Run workflow**, select
   `main` and the matching Bin Packing tag. This builds and tests the native
   targets, verifies eight npm archives and runs `cargo publish --dry-run`.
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
  npm publish "$archive" --ignore-scripts --access public
done
```

6. Confirm all eight versions on npm and the crate on crates.io. Under
   **GitHub → Settings → Secrets and variables → Actions → Variables**, add
   the repository variable `MANUALLY_PUBLISHED_TAG` with value `v0.1.0`.
   Push that tag on the rehearsed commit. [verify.yml](../.github/workflows/verify.yml)
   rechecks the artifacts and creates the GitHub release. Only that exact
   tag skips registry uploads. Leave the variable in place to protect retries.

## Trusted publishing for subsequent versions

Both registries use **GitHub Actions**, owner `0xdoublesharp`, repository
`cut-planning`, workflow filename `verify.yml` and an empty environment.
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
    --file verify.yml --allow-publish || break
  sleep 2
done
```

Rehearse the new version by manual dispatch. Pushing its matching stable
`vMAJOR.MINOR.PATCH` tag then publishes the packages, crate and GitHub
release. After a partial upload, check each registry and recover only
missing artifacts from the same run.
