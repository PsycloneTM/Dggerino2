<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# Rust port microbenchmarks (WP-001)

This separate Criterion package provides initial performance baselines for work already present in
`emote-css` and `chat-util`. It is deliberately outside the main workspace so Criterion does not
change the application `Cargo.lock` or become a production dependency.

Run from the repository root:

```sh
cargo bench --manifest-path rust/benchmarks/Cargo.toml --bench baselines
```

Record the Rust toolchain, CPU, OS, commit SHA and Criterion output when comparing runs. These are
microbenchmarks, not a substitute for the WP-004 UI workload test or end-to-end profiling.
