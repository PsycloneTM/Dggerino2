# Rust port workspace

Rust port of Dggerino (Chatterino DGG). See [`docs/RUST_PORT_PLAN.md`](docs/RUST_PORT_PLAN.md).
The C++ tree is the specification; read plan sections 0 to 3 before touching anything.

## Layout

| Path | What |
|---|---|
| `crates/` | Reusable library crates, grouped by package name. Each crate owns its Rust `src/`, tests, and README |
| `apps/` | Executable workspace members (`app` and `dgg-cli`); binaries depend on libraries in `crates/` |
| `docs/rust-port/` | `PARITY.md`, `DEVIATIONS.md`, ADRs, settings compatibility, freeze/baseline record, UI validation checklist and M0 status |
| `tools/` | Source/fixture generation and migration utilities |
| `fixtures/` | 244 C++ snapshots plus selected inline APNG, DGG frame and link parser vectors; see `fixtures/README.md` and `fixtures/manifest.json` |
| `benchmarks/` | Standalone Criterion microbenchmarks for implemented core paths |
| `Cargo.toml` | Workspace: shared package metadata and lints |
| `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `deny.toml` | Pinned toolchain and tooling config |

`twitch-pubsub` is not a crate yet: it waits for ADR-007.

## Checks (what CI runs; see `.github/workflows/rust.yml`)

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo bench --manifest-path benchmarks/Cargo.toml --bench baselines --no-run
cargo deny check
python3 tools/check_port_coverage.py docs/RUST_PORT_PLAN.md <frozen C++ tree>
```

The frozen C++ commit is pinned in the `coverage` job of that workflow (see
`docs/rust-port/BASELINE.md`). The repository variables `CPP_REPOSITORY` and `CPP_REF` override it.

Lints (`Cargo.toml`): `unsafe_code = deny`, `missing_docs`, and clippy `unwrap_used`, `expect_used`,
`panic`, `todo`, `print_stdout`/`print_stderr` (all become errors under `-D warnings`). Tests may
use `unwrap`/`expect`. The CLI binary may `#![allow(clippy::print_stdout)]` locally.

## Rules that are easy to miss

- Crates have no dependencies until their WP needs them, and `Cargo.lock` is committed; after adding
  one, run `cargo update -w` and commit the lock change with it.
- Core crates never depend on a UI toolkit; only `app-ui` does.
- The MIT licence applies to the Rust port (ADR-010). Root `REUSE.toml` annotates Rust source as MIT
  and the copied golden snapshots as CC0-1.0.
- Settings behavior is specified in `docs/rust-port/SETTINGS_COMPATIBILITY.md` (ADR-003); regex
  semantics are decided in `docs/rust-port/ADRs/ADR-004-regex.md`.
- The C++ baseline recipe and freeze rules are in `docs/rust-port/BASELINE.md` and `FREEZE.md`.
- UI acceptance gates are recorded in `docs/rust-port/WP-004-UI-VALIDATION.md`; don't mark WP-004
  complete until the prototype has passed the platform matrix.

## Fixture and benchmark commands

From the repository root, with the C++ tree at `../Dggerino-dgg`:

```sh
python3 tools/export_cpp_fixtures.py ../Dggerino-dgg --output /tmp/dggerino-fixtures
diff -ru fixtures/snapshots /tmp/dggerino-fixtures/snapshots
diff -ru fixtures/inline/apng /tmp/dggerino-fixtures/inline/apng
cmp fixtures/inline/dgg-frame.json /tmp/dggerino-fixtures/inline/dgg-frame.json
cmp fixtures/inline/link-parser.json /tmp/dggerino-fixtures/inline/link-parser.json
cmp fixtures/manifest.json /tmp/dggerino-fixtures/manifest.json
cargo bench --manifest-path benchmarks/Cargo.toml --bench baselines
```

The standalone benchmark package intentionally does not participate in the application workspace
or its lockfile. CI regenerates fixtures from the frozen source and byte-compares them with the
committed set.
