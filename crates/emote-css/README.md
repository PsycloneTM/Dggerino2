# emote-css

DGG `emotes.css` engine and animation baking. Qt-free; independent of networking and the UI.

> **2026-12-20:** the full workspace tests (462) were run and passed with Rust 1.100.1 on x86_64 Linux.
> Notes below that say tests were not run or compiled are older than this.

- **Replaces (C++):** `providers/dgg/DggEmoteCss.*`, `providers/dgg/DggCssAnimation.*`
- **Owning WP:** WP-104 (port `DggCssAnimation` first, then `DggEmoteCss`)
- **Tests to port:** `DggEmoteCss` (51 tests; all 51 ported: 7 `DggCssAnimation.*` in `tests/animation.rs` and 44 `DggEmoteCss.*` in `tests/emote_css.rs`)
- **Planned dependencies (plan section 4.2):** chat-util
- **Status:** IMPLEMENTED. Step (a) (`DggCssAnimation`: `calc()`, value parsers, timing functions,
  keyframes, `Animation`, `compute_at`, `bake`, `bake_layers`, matrices) and step (b)
  (`DggEmoteCss`: stylesheet parsing, selector matching, cascade, per-emote style, sprite
  animations, baked poses, `::before`/`::after` overlays, image layers, unsupported-feature
  notes) are ported. All 51 C++ tests are ported (`tests/animation.rs` and `tests/emote_css.rs`),
  alongside 21 additional animation tests (`tests/animation.rs`) and 32
  selector/cascade/pseudo-element/sprite-layer/parser regression tests (`tests/regressions.rs`) — 104
  tests total. The current source changes have not been compiled in this environment because the
  Rust toolchain is unavailable; run the workspace checks before merging.

## Layout

| Module | C++ source (`DggCssAnimation.cpp`) |
| --- | --- |
| `text` | strings and numbers, `parseNumberPrefix` |
| `calc` | `CalcParser`, `evalCalc`, `isCalcExpression` |
| `values` | the value types of the header |
| `parse` | the property-value parsers, "invalid vs unsupported" checks |
| `geometry` | matrices, `matrixOf`, `originPx`, `clipPx` |
| `interp` | interpolation of every property |
| `timing` | `TimingFunction`, `AnimationSpec`, `parseAnimationList` |
| `anim` | `parseDeclaration`, `Animation`, `computeAt` |
| `bake` | `bake`, `bakeLayers` |

| Module | C++ source (`DggEmoteCss.cpp` / `SpriteSheet.hpp`) |
| --- | --- |
| `lex` | "Strings", "Numbers", "Block scanning" |
| `selector` | `dggcss` types, "Selectors", structural pseudo-classes |
| `matching` | `DggEmoteContext`, "Matching against a chat-gui message" |
| `props` | "Values": `var()`, `steps()`, filters, keyframe helpers, `poseOf` |
| `sprite` | data side of `SpriteSheet.hpp` (`SpriteSheetSpec`, poses, overlays) |
| `combine` | slide heuristics, `parseAnimationsOf`, `combineWithSprite` |
| `bakeanim` | `bakeAnimations`, `applyStaticTransform` |
| `compute` | `computeStyle` |
| `pseudo` | `::before` / `::after` |
| `layers` | `applyImageLayers`, radial mask |
| `style` | `DggEmoteStyle` |
| `emote_css` | `DggEmoteCss::parse`, `resolve` |

## Differences from the C++ code

- `Box` is `BoxSize` (it would shadow `std::boxed::Box`). `Animation::build`, `bake` and
  `bake_layers` return `Result<_, String>` instead of an `optional` plus an out-parameter.
- `parse_number_prefix` returns `(value, bytes_used)`. The C++ code accumulated digits in a `long
  double`; Rust has none, so a mantissa of 2^53 or more, or an exponent beyond 22, is handed to the
  standard library's correctly rounded `f64` parser. Everything else is the same exact computation.
- `set_prop` ignores a value of the wrong type (C++ would throw `std::bad_variant_access`).
- Text is handled as UTF-8 `&str` with byte offsets; only ASCII characters are ever split on.
- The C++ locale test has no counterpart: nothing here reads the C locale.
- CSS conformance fixes (also recorded in `docs/rust-port/DEVIATIONS.md` and locked by
  `tests/regressions.rs`): `:where()` contributes zero specificity, nested `:hover` inside
  `:not()`/`:is()`/`:where()`/`:has()` evaluates to `false` in static evaluation, `*` matches
  all supported message DOM nodes, and `strip_comments` preserves `/* ... */` inside quoted
  strings.

This crate has no dependencies yet so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
