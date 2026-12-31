# chat-util

Small pure helpers: runtime-free and toolkit-free.

> **2026-12-20:** the full workspace tests (462) were run and passed with Rust 1.100.1 on x86_64 Linux.
> Notes below that say tests were not run or compiled are older than this.

- **Replaces (C++):** `src/util/*`, `src/common/{LinkParser,Aliases,FlagsEnum}`, `src/messages/AsciiArt`
- **Owning WP:** WP-101
- **Status:** implementation first pass is complete for the currently allocated helpers; 14 committed regression tests now cover key helper contracts. Full source-test traceability and execution on the pinned toolchain remain outstanding.

2026-12-24: the cases of `Aliases, AsciiArt, CancellationToken, ExponentialBackoff, FormatTime,
Helpers, IrcHelpers, LinkParser, OnceFlag, RatelimitBucket` are in `tests/` (`cpp_*.rs`, and the
existing `format_time.rs` and `link_parser.rs`). The new files have not been run.

## Ported

`aliases`, `ascii_art`, `backoff` (ExponentialBackoff), `badge_registry`, `cancellation`,
`debug_count` (DebugCount), `format_time`, `fuzzy`, `geometry` (DistanceBetweenPoints), `helpers`
(see the module doc for what is deliberately left out), `irc_helpers`, `link_parser`
(+ `data/tlds.txt` from `resources/tlds.txt`), `once_flag`, `paths` (CombinePath, `QDir::cleanPath`),
`ratelimit`, `sample_data` (SampleData, + `data/sample/*`), `tab_history`.

`data/sample/*` is generated from the C++ by `rust/tools/gen_sample_data.py` and must not be edited
by hand.

## Replaced by std / serde (no code, behaviour confirmed)

| C++ | Rust |
|---|---|
| `util/Variant.hpp` (`Overloaded` visitor) | plain `match` |
| `util/TypeName.hpp` (`type_name<T>()`) | `std::any::type_name::<T>()` |
| `util/SharedPtrElementLess.hpp` | `Ord` on the element; `Arc<T>` orders by `T`, so `BTreeSet<Arc<T>>` works. Only used by the account managers (WP-108/WP-106/WP-403/WP-501) |
| `util/WeakPtrHelpers.hpp` (`weakOwnerEquals`) | `Weak::ptr_eq`. Only used by plugin code (WP-701) |
| `util/FilesystemHelpers.hpp` (`stdPathToQString` etc.) | `Path::to_string_lossy` / `PathBuf::from`; see the note in `paths` |
| `util/serialize/{Container,List}.hpp` | `serde` derives on `Vec<T>` / `HashMap<String, V>`. Leniency of pajlada's deserialiser is a WP-108 decision, see DEVIATIONS.md |
| `common/FlagsEnum.hpp` | `bitflags` where needed (belongs to the crate that defines the flags) |

## Not in this crate

`util/MultiChannel*` (in `app-ui/src/live/multi.rs`, with the split UI), `util/Twitch.*` (WP-404).

Intentional differences from C++ are listed in `docs/rust-port/DEVIATIONS.md`.


## Regression coverage added

`tests/parity_helpers.rs` adds 14 tests for aliases, ASCII-art threshold, exponential backoff, cancellation scopes, IRC tag escapes, `OnceFlag`, rate limiting, Unix/Windows path cleaning, tab history, fuzzy conversion, Unicode slicing/truncation, duration parsing, neutrality, batching and emote ordering. These tests are committed but were **not executed in this environment** because `cargo`/`rustc` are unavailable. This is focused coverage, not a claim that every C++ test mapped to WP-101 has been ported.
