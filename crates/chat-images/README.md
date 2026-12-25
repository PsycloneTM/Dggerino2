# chat-images

Image decode (PNG/JPEG/GIF/WebP/APNG), built-in APNG decoder, shared images with expiry, `ImageSet`, shared animation clock, emoji set.

> **2026-12-20:** the full workspace tests (462) were run and passed with Rust 1.100.1 on x86_64 Linux.
> Notes below that say tests were not run or compiled are older than this.

- **Replaces (C++):** `messages/{Image,ImageSet,ApngDecoder}`, `singletons/helper/GifTimer`, `providers/emoji/*` `util/LoadPixmap`, `messages/SpriteSheet`
- **Owning WP:** WP-105
- **Tests to port:** `Image`, `ApngDecoder` (+fixtures), `SpriteSheet`, `Emojis`
- **Dependencies:** `chat-util`, and `chat-model` (for `Emote<ImageSet>` in the emoji set) and `emote-css` (the `SpriteSheetSpec` data types; the plan lists only `chat-util`, so section 4.2 needs both edges added). Third party: `image` (png, jpeg, gif, webp), `png`, `crc32fast`, `bitflags`, `serde`, `serde_json`, `tracing`.
- **Status:** IN PROGRESS. Core decode, APNG, sprite-sheet and emoji implementations are present. Committed regression tests now compare all four original C++ APNG fixture animations pixel-for-pixel and cover static PNG decode, RAM limits, sprite slicing/durations and emoji short codes. Tests have not been run in this environment. Overlay text is drawn by the renderer `app-ui` installs (`overlay_text.rs`). Animated AVIF decoding was added and has not been compiled or tested yet. Open: `grid` AVIF is not decoded.

## Modules

| File | Replaces (C++) | Contents |
|------|----------------|----------|
| `apng.rs` | `messages/ApngDecoder` | `is_apng`, `decode_apng`: splits chunks itself, repackages each frame as a plain PNG, decodes it with the `png` crate and composites on the canvas. Same limits as C++ (canvas <= 8192, <= 2000 frames, RAM cap, delays <= 10 ms become 100 ms, minimum 20 ms) |
| `bitmap.rs` | `QPixmap`/`QImage` | `Bitmap`: premultiplied RGBA8, smooth `scaled`; `limited_autoscale_size` |
| `decode.rs` | `Image::actuallyLoad`, `detail::readFrames` | `decode_image`: APNG, GIF, WebP (still and animated), PNG, JPEG; autoscale limit (2x), 20 MiB RAM cap, 10 ms -> 100 ms delay rule |
| `clock.rs` | `GifTimer` | `AnimationClock`: position follows wall time, `tick` clamps 1 ms..1 min |
| `frames.rs` | `detail::Frames` (`CachedFrames`, `PosedLiveFrames`) | loop on the shared clock, or one-shot; or the image's frames with CSS poses on their own clock (`new_posed`); debug counters |
| `image.rs` | `Image`, `ImageExpirationPool` | lazy loading, URL sharing, `from_sprite_sheet` (shared by `url#spec key`, the sprite branch of loading), `canvas_margins`, autoscale, `free_old_images` (10 min lifetime), `advance_animations` |
| `image_set.rs` | `ImageSet` | 1x/2x/3x, `get_image`, `get_image_or_loaded`, `to_json` |
| `runtime.rs` | singletons (network, GIF timer, window manager, settings) | `ImageLoader` trait, `ImageRuntime`, `install_runtime` |
| `sprite.rs` | `messages/SpriteSheet.cpp` (image side) | `slice_sprite_sheet`, `apply_sprite_filters` (colour functions, `drop-shadow()`), `apply_sprite_pose` (filters, polygon clip, opacity, affine transform), `pad_sprite_frame`. The spec types come from `emote-css` |
| `sprite/overlay.rs` | `SpriteSheet.cpp` `drawOverlay`, shadows, `composeFrame` | `::before`/`::after` boxes: text lines (wrap, line height, absolute position), outer and inset box shadows, filters, transform about the origin, canvas, canvas mirror |
| `sprite/layers.rs` | `composeImageLayers` | image layers (size, position, tiling, filters, opacity) and the radial mask |
| `sprite/text.rs` | `overlayFont`, `wrapText` | `OverlayTextRenderer` trait (`metrics`, `advance`, `draw`), `OverlayFont`, `overlay_font` |
| `load_pixmap.rs` | `util/LoadPixmap` | `load_bitmap_from_url`: first frame of an image through the `ImageLoader` |
| `decode/avif.rs` | Qt AVIF plugin | Still and animated AVIF (feature `avif`, default) |
| `emoji.rs` | `providers/emoji/Emojis`, `EmojiStyle` | table from `data/emoji.json`, `parse`, `replace_short_codes`, `set_emoji_set` |

## How the app wires it up

1. Implement `ImageLoader` (fetch the URL, or read `:/` resources, on a worker thread and call `done` with the bytes) and call `install_runtime` once.
2. Run a UI timer every `FRAME_LENGTH_MS`: `let pos = clock.tick(Instant::now()); advance_animations(pos);` then repaint.
3. Run `free_old_images()` every `IMAGE_POOL_CLEANUP_INTERVAL`.
4. To draw overlay text, implement `OverlayTextRenderer` (cosmic-text in `app-ui`) and call `runtime.set_text_renderer(Some(..))` before images load.
5. `on_layout_invalidated` should coalesce calls (the C++ code queues one per event-loop turn).

## Differences from C++

- No Qt: frames are `Arc<Bitmap>` (premultiplied RGBA8), not `QPixmap`.
- Errors are typed (`DecodeError`); C++ marks the image empty.
- `Image::from_bitmap` does not cache by source (C++ `fromResourcePixmap` keyed on the pixmap address).
- A new image counts as "used now"; C++ starts `lastUsed_` at the clock's epoch.
- Emoji text is UTF-8, so positions are byte offsets. An emoji entry with unparsable code points is skipped (C++ kept a half-filled entry).
- The `IEmojis` interface (a mocking seam) is not ported; `Emojis` is a plain struct.
- `data/emoji.json` and its licence (`data/emoji-data-source.txt`) are copied from `resources/`; REUSE annotations for them are not added.
- Overlay text goes through `OverlayTextRenderer` (C++ used `QPainter`/`QFont`). Without one, overlays keep their shadows but lose their text (one `tracing` warning). Font sizes are fractional px; the C++ 8x text scale trick for Qt's whole-pixel sizes is not needed and not ported.
- Image layers: tiling uses a tile rounded to whole pixels, indexed per pixel (the C++ brush path), also for the few-tiles case; boxes over 16M px and overlay layers over 128 MiB are skipped. Animated images with image layers are composed per native frame, as in C++.
- AVIF: own HEIF reader + `re_rav1d` instead of `image/avif-native`, because `mp4parse` is MPL-2.0 (ADR-010, `deny.toml`).
- Sprite sheets: working buffers are straight RGBA8 internally and converted to premultiplied at the end (Qt used `ARGB32`). Poses are drawn with an inverse-mapped bilinear sampler and a 4x4 sample polygon clip, not Qt's rasteriser, so edge pixels can differ slightly. `slice_sprite_sheet` returns nothing when a single frame is bigger than `max_bytes` (C++ built it anyway). `emote_css::drop_shadow_reach` caps at 1024 px (C++ 4096).
- A sprite image never has an autoscale.
- `Image` is `Arc`-based and thread safe; frames are guarded by a mutex instead of "GUI thread only".

Core crates must not depend on any UI toolkit (plan section 3.5).


## Regression coverage added

- `tests/apng_parity.rs`: four original C++ APNG fixture animations (`none`, `background/over`, `previous`, and palette frames), exact premultiplied pixel comparisons, duration checks, malformed/truncated input and memory-cap behavior. Expected RGBA buffers were extracted from the original C++ `ApngDecoderFixtures.inc`.
- `tests/image_parity.rs`: static RGB/RGBA reference images, pre-decode RAM limit, sprite-sheet frame slicing and timing, and embedded emoji short-code boundaries.

These tests are committed but have not been executed here; verify them with the pinned Rust toolchain before marking WP-105 done.
