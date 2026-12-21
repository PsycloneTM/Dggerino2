# Changelog and README claim traceability

<!-- Generated from the frozen C++ source tree by tools/gen_parity.py. -->

- Changelog entries indexed: **1396**.
- DGG README claims indexed: **9**.
- Total traceability rows: **1405**.
- Review status totals: {'UNREVIEWED': 1405}.
- Candidate owners are triage suggestions, not an assertion of completed Rust parity.
- Plugin/Lua changelog entries are marked `OUT-OF-SCOPE` in accordance with plan section 1.2.

## Candidate mapping totals

| Candidate owner | Rows |
|---|---:|
| `NEEDS-REVIEW` | 274 |
| `WP-201/WP-202/WP-301` | 183 |
| `WP-103/WP-107/WP-203` | 171 |
| `WP-001/WP-505/WP-507` | 134 |
| `WP-302/WP-305` | 109 |
| `WP-104/WP-105/WP-407` | 103 |
| `WP-304` | 89 |
| `WP-401/WP-403/WP-404/WP-406` | 87 |
| `WP-407` | 50 |
| `WP-005/WP-303/WP-308` | 46 |
| `WP-402` | 41 |
| `WP-102` | 38 |
| `OUT-OF-SCOPE` | 36 |
| `WP-306` | 19 |
| `WP-405` | 8 |
| `WP-504` | 8 |
| `WP-106/WP-107` | 3 |
| `WP-107/WP-307` | 2 |
| `WP-501` | 2 |
| `WP-104/WP-105` | 1 |
| `WP-502` | 1 |

## Review instructions

1. Review low-confidence and `NEEDS-REVIEW` rows first.
2. Confirm each candidate against the source change and the relevant row in `PARITY.md`.
3. Change `review_status` to `REVIEWED`, `OUT-OF-SCOPE`, or `DUPLICATE` in this CSV; regeneration preserves decisions by source file and entry text. New or reworded rows start `UNREVIEWED`.
4. A row is not considered ported merely because it has an owner. The owning WP must implement it and update its parity row.

The CSV is the machine-readable review queue and preserves the source section and line for each entry. Re-check rows if their source summary or candidate owner changes.
