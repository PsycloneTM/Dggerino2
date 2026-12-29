<img src="resources/icon.png" alt="Dggerino logo" width="96">

# Dggerino

[![Build](https://github.com/PsycloneTM/Dggerino2/actions/workflows/build.yml/badge.svg?branch=dgg)](https://github.com/PsycloneTM/Dggerino2/actions/workflows/build.yml?query=branch%3Adgg)

Dggerino is a chat client for [destiny.gg](https://destiny.gg), written in Rust by Cyclone. It is a
rewrite of [Chatterino DGG](https://github.com/PsycloneTM/Dggerino), a fork of Chatterino 7, itself
a fork of [Chatterino 2](https://github.com/Chatterino/chatterino2).

It is in beta: destiny.gg chat works and Kick chat works in part. Twitch is written but was only
tried against test servers.

## Features

- destiny.gg chat with history and reconnecting
- DGG emotes (including animated ones), combos, flairs, nick colours and rainbow nicks
- Pinned messages, polls and chat events such as subscriptions, gifts and donations
- User cards, a viewer list and the list of DGG embeds
- Sending messages with a DGG login key
- Tabs, splits, highlights, ignores, nicknames and name and emote completion

## Downloads

Every commit to `dgg` publishes a
[nightly build](https://github.com/PsycloneTM/Dggerino2/releases/tag/nightly-build) for Windows,
macOS and Linux (Ubuntu packages, AppImage and Flatpak). The builds are unsigned.

When a newer build is out, a button appears in the title bar. On Windows, the
installed and the portable version update themselves; elsewhere the button opens the download page.

The installed builds share their settings with Chatterino DGG, so close it and back up your settings
before the first launch. The Windows portable zip keeps its own settings beside the program.

## Issues and community

Report crashes and odd behaviour in the
[issues](https://github.com/PsycloneTM/Dggerino2/issues). Without a GitHub account, you can use the
[DGG Discord](https://discord.com/invite/destiny).

## Development

The C++ application is the specification. See [`docs/RUST_PORT_PLAN.md`](docs/RUST_PORT_PLAN.md) and
read its sections 0 to 3 before touching anything.

### Layout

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

### Checks (what CI runs; see `.github/workflows/`)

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

### Rules that are easy to miss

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

### Fixture and benchmark commands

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
