<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# M0 status — Foundations

> The spike and its `--spike` flag have since been removed from the code. What follows is a record; to run it, check out a commit that still has `crates/app-ui/src/platform.rs`.

**M0 is not closed.** The repository-side preparation is in place, but the exit criteria require
successful Rust CI on three operating systems and completion of the egui/cosmic-text validation.
Those runs cannot be claimed from the current Linux editing environment, which has no Rust toolchain
or Qt 6 development environment.

| WP | Status | Evidence | Remaining gate |
|---|---|---|---|
| WP-001 — Workspace + CI | DONE | All eight workflows passed on `main` at `77e74a3`, including build and test on Linux/macOS/Windows | None |
| WP-002 — Parity checklist | DONE | `PARITY.md` current; coverage checker passes; all 1,405 traceability rows reviewed by Claude in a second pass (2026-12-21), 23 reassigned. The owner delegated sign-off and did not read the rows. Owners were judged from entry text, with code checks on doubtful ones | — |
| WP-003 — Fixture extraction | IN PROGRESS | 244 snapshots, 8 APNG byte arrays, 5 DGG frame inputs, 70 link-parser cases; SHA-256 manifest; deterministic exporter and CI comparison | Export additional inline vectors as their owning port WPs identify them; current generated set matches the source archive |
| WP-004 — GPUI validation | IN PROGRESS | Spike in `app-ui` (`cargo run --release -p app -- --spike`); gate 7 passes locally on Linux; test script in `WP-004-TEST-SCRIPT.md` | Gates 1–6 on real machines; gates 4–6 also need spike work |
| WP-005 — Settings spec | DONE | ADR-003 and `SETTINGS_COMPATIBILITY.md` specify paths, migrations, unknown-key preservation, backups and account fields | Implementation remains WP-108/WP-308, outside M0 |
| WP-006 — C++ freeze + baseline | DONE | `FREEZE.md`, `BASELINE.md`; pinned commit built in the `C++ baseline` workflow, CTest 970/970 passed, image digest recorded | — |
| WP-007 — Regex decision | DONE | ADR-004 selects PCRE2 semantics; 11-case compatibility corpus records UTF/UCP/case/backreference/lookaround behavior | Regex integration remains WP-304, outside M0 |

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
