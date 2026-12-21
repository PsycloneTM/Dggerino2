<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# C++ source freeze policy (WP-006)

The archived C++ source is the behavioral specification for the Rust port. Freeze feature
development in the C++ tree while the port is underway.

## Allowed changes

- Security fixes, including credential leakage, unsafe parsing and vulnerabilities.
- DGG protocol fixes required to keep the existing client operational (wire-format changes,
  authentication/session handling, reconnect correctness and endpoint changes).
- Build fixes required to reproduce the frozen baseline or keep CI/security checks operational.
- Narrow fixture-export changes approved for WP-003.

## Not allowed

- New user-facing features, UI redesigns, refactors, dependency swaps or unrelated cleanup.
- Changes made solely to make the C++ implementation resemble the Rust implementation.
- Silent changes to settings paths, protocol contracts or test expectations.

## Required process for an allowed change

1. Keep the change isolated and explain why it meets one of the allowed categories.
2. Add or update a C++ regression test where practical.
3. Record the source commit, changed files and behavior in `rust/docs/rust-port/DEVIATIONS.md`.
4. Port the change to the matching Rust WP and add a Rust regression test.
5. Re-run the coverage checker and relevant fixture/differential tests.

The freeze does not prevent security or DGG protocol maintenance; it prevents unrelated scope drift.
