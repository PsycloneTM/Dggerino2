<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# M0 status — Foundations

**M0 is closed (project owner, 2026-12-24).** Every M0 work package is `DONE`.

CI last passed on Linux, macOS and Windows at `77e74a3`. That is the evidence for M0; it says
nothing about later code (see the compile state in `../RUST_PORT_PLAN.md` section 7).

| WP | Status | Evidence |
|---|---|---|
| WP-001 — Workspace + CI | DONE | All eight workflows passed on `main` at `77e74a3`, including build and test on Linux/macOS/Windows |
| WP-002 — Parity checklist | DONE | `PARITY.md` current; coverage checker passes; all 1,405 traceability rows reviewed by Claude in a second pass (2026-12-21), 23 reassigned. The owner delegated sign-off and did not read the rows. Owners were judged from entry text, with code checks on doubtful ones |
| WP-003 — Fixture extraction | DONE | 244 snapshots, 8 APNG byte arrays, 5 DGG frame inputs, 70 link-parser cases; SHA-256 manifest; deterministic exporter and CI comparison. Other inline vectors belong to the WPs that port their tests (owner approved, 2026-12-24) |
| WP-004 — GPUI validation | DONE | Owner sign-off of the GPUI gates, 2026-12-21 (ADR-014). The spike code has since been removed |
| WP-005 — Settings spec | DONE | ADR-003 and `SETTINGS_COMPATIBILITY.md`; implementation is WP-108/WP-308 |
| WP-006 — C++ freeze + baseline | DONE | `FREEZE.md`, `BASELINE.md`; pinned commit built in the `C++ baseline` workflow, CTest 970/970 passed, image digest recorded |
| WP-007 — Regex decision | DONE | ADR-004 selects PCRE2 semantics; 11-case compatibility corpus. Regex integration is WP-304 |

## Checks performed for the M0 update

Historical record; current Cargo and REUSE results are in `../M1_PROGRESS.md`.

- Appendix G coverage checker: **passed** — 2,000 source files, 0 unmapped.
- Parity generator freshness check: **passed**.
- C++ fixture regeneration: **passed** — committed generated snapshots, APNG files, DGG frames, link vectors and manifest match the export.
- Python tool syntax checks: **passed**.
- REUSE/benchmark/Cargo CI: **not run locally** — REUSE CLI and Rust/Cargo are unavailable.
- C++ configure/build/CTest: **not completed** — the supplied source archive lacks Git metadata/submodule contents and this environment lacks Qt 6 development files.
- WP-004 platform validation: **not run** — no `ChannelView` prototype exists yet, and IME/accessibility/window tests require native OS sessions.

A WP is not marked DONE solely because its documentation or CI command exists. M0's exit criteria remain open until the outstanding gates above have evidence.
