<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# ADR-004: User-configurable regular-expression engine

- **Status:** DECIDED — PCRE2 semantics
- **Date:** 2026-12-20
- **Owner:** Project owner / port maintainers

## Context

User-saved patterns in the C++ application use `QRegularExpression`, which is backed by PCRE2.
Replacing it with Rust's default `regex` crate would reject existing patterns using look-around
or backreferences. That is a settings-compatibility break, not an acceptable porting difference.

## Source inventory

| User-facing pattern feature | C++ source | Flags/behavior |
|---|---|---|
| Highlight blacklist regex | `HighlightBlacklistUser.hpp` | Case-insensitive + Unicode-properties |
| Ignore phrase regex | `IgnorePhrase.cpp` | Case-sensitive or insensitive + Unicode-properties |
| Nickname replacement regex | `Nickname.hpp` | Case-sensitive or insensitive + Unicode-properties |
| Filter-language `r"..."` / `ri"..."` literal | `RegexExpression.cpp` | Case-sensitive or insensitive; no explicit UCP flag |

The link parser (`src/common/LinkParser.*`) is a dedicated URL recognizer, not a user-configurable
regular-expression field. Fixed internal validation patterns elsewhere in the codebase are not
part of the user-settings compatibility contract; each owning WP may choose a simpler mechanism
when behavior is identical.

## Decision

Use a PCRE2-compatible engine for every user-configurable pattern. The default Rust `regex` crate
is not sufficient. The current implementation candidate is the safe `pcre2` Rust wrapper, with
PCRE2 configured to read UTF-8 subjects because the Rust application stores text as UTF-8.

Map flags per feature, rather than applying Unicode-property mode globally:

| C++ `QRegularExpression` behavior | Rust PCRE2 configuration |
|---|---|
| QString/Unicode text | UTF mode enabled for all user-facing patterns |
| `UseUnicodePropertiesOption` | UCP enabled for highlight blacklist, ignore phrase and nickname patterns only |
| `CaseInsensitiveOption` | PCRE2 caseless enabled where the C++ option is set |
| No pattern options | Case-sensitive, UCP off (filter `r"..."`) |

Preserve the original source string and flags in settings. Invalid expressions must remain invalid
and safely produce no match / no replacement, as the corresponding C++ paths do; do not replace
invalid user patterns with a different expression.

The PCRE2 wrapper is a build-time dependency decision for WP-304, not a dependency added to the
foundation workspace now. Before merging the implementation, validate the wrapper's licensing,
dependency tree, cross-platform builds, UTF/UCP flags and resource-limit behavior with
`cargo deny` and the compatibility corpus. Do not use `pcre2-oxide` as a silent replacement for
the upstream PCRE2 engine without a separate compatibility/license review.

## Security and performance

PCRE2 is a backtracking engine. Preserve C++ behavior, but evaluate user patterns on a bounded
execution path where feasible and add pathological-pattern tests. Never run matching on the UI
thread for potentially expensive user patterns. Document any unavoidable difference in
`DEVIATIONS.md` rather than silently changing syntax.

## Compatibility corpus

`fixtures/inline/regex-compat.json` records representative patterns and expected matching
behavior for lookbehind/lookahead, captures/backreferences, Unicode properties, case sensitivity,
malformed patterns and filter literal flags. The corpus is a starting point; add patterns copied
from real user settings only after redacting private data.

## Consequences

- WP-304 must implement the per-feature flag mapping above.
- The regex compatibility corpus is required before marking regex-related parity rows `DONE`.
- `regex` may still be used for fixed internal patterns where its behavior is proven equivalent.
- Link parsing remains owned by `chat-util` and is tested against the exported 70-case C++ corpus.
