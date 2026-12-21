<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# M0 status — Foundations

**M0 is not closed.** The repository-side preparation is in place, but the exit criteria require
successful Rust CI on three operating systems and completion of the egui/cosmic-text validation.
Those runs cannot be claimed from the current Linux editing environment, which has no Rust toolchain
or Qt 6 development environment.

| WP | Status | Evidence | Remaining gate |
|---|---|---|---|
| WP-001 — Workspace + CI | IN PROGRESS | 18-member workspace (16 libraries, 2 binaries); pinned toolchain; fmt/clippy/test matrix; cargo-deny and REUSE jobs; Appendix G checker; standalone Criterion harness and compile job | Run CI on Linux/macOS/Windows; cargo-deny and REUSE pass locally (see `../M1_PROGRESS.md`) |
| WP-002 — Parity checklist | IN PROGRESS | `PARITY.md`; checker reports 2,000 files, 0 unmapped, 273 rules, 249 settings, 96 commands, 76 hotkeys and 549 test cases; 1,396 changelog entries + 9 DGG README claims indexed | Review all 1,405 candidate mappings against source changes and parity rows; all currently remain `UNREVIEWED` |
| WP-003 — Fixture extraction | IN PROGRESS | 244 snapshots, 8 APNG byte arrays, 5 DGG frame inputs, 70 link-parser cases; SHA-256 manifest; deterministic exporter and CI comparison | Export additional inline vectors as their owning port WPs identify them; current generated set matches the source archive |
| WP-004 — egui validation | TODO | Seven-gate acceptance matrix documented in `WP-004-UI-VALIDATION.md` | Implement a real `ChannelView` prototype and run throughput, selection, IME, accessibility, window, settings-widget and licence gates on target platforms |
| WP-005 — Settings spec | DONE | ADR-003 and `SETTINGS_COMPATIBILITY.md` specify paths, migrations, unknown-key preservation, backups and account fields | Implementation remains WP-108/WP-308, outside M0 |
| WP-006 — C++ freeze + baseline | IN PROGRESS | `FREEZE.md` and `BASELINE.md` document allowed changes and reproducible build recipe | Run configure/build/CTest in a canonical checkout with Git submodules and Qt 6 installed |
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
