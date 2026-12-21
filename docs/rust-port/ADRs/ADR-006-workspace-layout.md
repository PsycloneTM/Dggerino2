# ADR-006: Rust workspace layout

- **Status:** DECIDED
- **Date:** 2026-12-20

## Context

The initial Rust port mirrored parts of the C++ tree under a top-level `src/` directory. That made package boundaries less obvious and placed binary packages alongside library packages. The migration plan already describes a Cargo workspace built around independent crates.

## Options

1. Keep the C++-inspired `src/` hierarchy.
2. Put all library packages in `crates/` and executable packages in `apps/`.
3. Collapse the workspace into a small number of large crates.

## Decision

Use a conventional Cargo workspace layout:

- `crates/<package>/` contains reusable library packages. Each package has its own `Cargo.toml`, `src/`, tests, and README.
- `apps/<application>/` contains executable packages such as the desktop app and headless DGG CLI. These compose library crates and should not own domain logic that belongs in a reusable crate.
- `tools/`, `fixtures/`, `benchmarks/`, and `docs/` remain at the workspace root.
- Package names and public crate APIs remain unchanged during this directory-only reorganization.
- The C++ source paths cited in porting comments and parity documentation remain unchanged; they identify the upstream source of behavior, not Rust filesystem locations.

Library crates are kept as one directory level below `crates/` rather than mirroring C++ subsystem nesting. Domain ownership is expressed by crate names and dependency direction.

## Consequences

- Cargo workspace members and local path dependencies use the new locations.
- Standalone benchmarks depend on the new crate paths.
- CI path filters watch `crates/**` and `apps/**`.
- No Rust package names, dependencies, or runtime behavior are intentionally changed.
- `cargo metadata`, formatting, compilation, and tests must be run with the pinned toolchain before merging; this environment does not include Cargo.
