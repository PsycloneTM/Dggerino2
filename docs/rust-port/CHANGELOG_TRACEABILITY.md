# Changelog and README claim traceability

<!-- Generated from the frozen C++ source tree by tools/gen_parity.py. -->

- Changelog entries indexed: **1396**.
- DGG README claims indexed: **9**.
- Total traceability rows: **1405**.
- Review status totals: {'REVIEWED': 1362, 'OUT-OF-SCOPE': 40, 'DUPLICATE': 3}.
- Candidate owners are triage suggestions, not an assertion of completed Rust parity.
- Plugin/Lua changelog entries are marked `OUT-OF-SCOPE` in accordance with plan section 1.2.

## Candidate mapping totals

| Candidate owner | Rows |
|---|---:|
| `NONE` | 278 |
| `WP-404` | 97 |
| `WP-410` | 93 |
| `WP-301` | 88 |
| `WP-203` | 82 |
| `WP-304` | 69 |
| `WP-303` | 68 |
| `WP-409` | 66 |
| `WP-302` | 61 |
| `WP-305` | 55 |
| `WP-407` | 52 |
| `OUT-OF-SCOPE` | 40 |
| `WP-202` | 38 |
| `WP-507` | 33 |
| `WP-201` | 24 |
| `WP-306` | 24 |
| `WP-506` | 24 |
| `WP-505` | 22 |
| `WP-105` | 20 |
| `WP-102` | 17 |
| `WP-108` | 17 |
| `WP-503` | 17 |
| `WP-411` | 14 |
| `WP-405` | 12 |
| `WP-408` | 12 |
| `WP-101` | 11 |
| `WP-402` | 11 |
| `WP-504` | 10 |
| `WP-103` | 8 |
| `WP-401` | 8 |
| `WP-406` | 8 |
| `WP-308` | 6 |
| `WP-001` | 4 |
| `WP-403` | 4 |
| `WP-107` | 3 |
| `WP-307` | 3 |
| `WP-106` | 2 |
| `WP-104` | 1 |
| `WP-501` | 1 |
| `WP-502` | 1 |
| `WP-602` | 1 |

## Review instructions

1. Review low-confidence and `NEEDS-REVIEW` rows first.
2. Confirm each candidate against the source change and the relevant row in `PARITY.md`.
3. `AGENT-REVIEWED` means an agent chose the owner from the entry text alone; a person signs it off. Owner `NONE` means there is no behaviour to port.
4. Change `review_status` to `REVIEWED`, `OUT-OF-SCOPE`, or `DUPLICATE` in this CSV; regeneration preserves decisions by source file and entry text. New or reworded rows start `UNREVIEWED`.
5. A row is not considered ported merely because it has an owner. The owning WP must implement it and update its parity row.

The CSV is the machine-readable review queue and preserves the source section and line for each entry. Re-check rows if their source summary or candidate owner changes.
