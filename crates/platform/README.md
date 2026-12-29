# platform

Operating system services. SPDX-License-Identifier: MIT

- **Replaces:** `src/controllers/sound/*`, `src/singletons/Toasts.*` (WP-306). Later WPs add the
  rest of the plan's §4.3 row.
- **Owner:** WP-306, WP-504 and WP-506.
- `uploader` replaces `src/singletons/ImageUploader.*` and `src/util/ImageUploader.*`.
  It prepares local images, imports and exports ShareX settings, posts files via `chat-net`
  and records public and deletion links in `ImageUploader.json`. Treat the log and
  exported headers as private. The confirmation and queue live in `app-ui/src/live/upload.rs`.
- `streamlink`, `custom_player` and `incognito` cover the external-player and private-browser
  launchers from WP-506; `xdg` provides the freedesktop directory and desktop-file helpers used by
  private-browser discovery.
- **Status:** compiles. The application uses `sound` and `toasts`.
- **Build:** Linux needs the ALSA headers (`libasound2-dev` or `alsa-lib-devel`).

## WP-506 follow-up (2026-12-28)

- `apps/app/src/main.rs` calls console attachment through an `app-ui` re-export before
  `--version` output and verbose logging, matching `src/main.cpp` without a new dependency.
- `app-ui::run_chat` registers SIGINT/SIGTERM for the lifetime of the event loop, including
  recovery windows, and dispatches `App::quit` to the UI thread. Existing quit observers save
  the layout. Signal registrations support repeated delivery and close/join their workers on drop.
- `windows` owns startup registration; `app-ui::autostart` only adapts the settings page.
  The existing Rust `Dggerino` registry value is retained; commands quote the executable and
  include `--autorun`. Tests do not access the registry.
- `xdg` ports directory ordering/defaults, desktop/mimeapps groups, both Exec escaping layers,
  desktop-specific MIME precedence, removals, added-association fallback and the bounded
  `xdg-settings` fallback. Browser executable paths are parsed only once.
- `custom_player` now preserves URI-unreserved punctuation like `QUrl::toPercentEncoding`.
- All 15 C++ cases in `IncognitoBrowser.cpp`, `XDGDesktopFile.cpp`, `XDGDirectory.cpp` and
  `XDGHelper.cpp` have equivalents in `incognito::tests` and `xdg::tests`. The XDG cases run
  on Windows too, using injected environment values and temporary files. Additional cases cover
  MIME precedence, duplicate/malformed groups, empty paths, startup quoting and URI encoding.

Verified on Windows:

- `cargo test --locked --offline -p platform --lib`: 39 passed.
- `cargo check --locked --offline -p app`: passed (no launch).
- `cargo clippy --locked --offline -p platform --all-targets --no-deps -- -D warnings`: passed.
- `rustfmt` on changed Rust files and `git diff --check`: passed.
- `python tools/check_port_coverage.py docs/RUST_PORT_PLAN.md <local-cpp-reference>`:
  passed, 2,000 files / zero unmapped / 549 C++ cases accounted for. This checks inventory,
  not runtime parity.

All Cargo commands used `CARGO_TARGET_DIR` under the system temp folder. No dependencies were
added; `Cargo.lock` remained byte-for-byte unchanged. No application was launched and the user's
profile was not accessed. The whole-workspace test/Clippy suites were not run.

Remaining: native console attachment, browser launching, registry changes and Unix GUI shutdown
need platform smoke tests. Only the Windows target is installed here, so the Unix signal test
and Linux/macOS builds were not run. Streamlink's `Choose` window, its error window and Flatpak host launching
were added afterwards and have not been run with Streamlink. macOS default-browser discovery still uses command-line metadata
rather than the native C++ helper (a temporary-string lifetime bug was fixed, but not built on
macOS). On Linux and FreeBSD, selections and copies are also the X11 or Wayland selection,
and a middle click pastes it; on macOS a window kept on top stays managed (both in `app-ui`,
not tried by hand). The activation-policy helper is only for the browser extension host, which is
not ported. `--help` remains the existing unimplemented Args feature; console wiring
here covers the implemented version and verbose paths.

**Unsafe code:** `console.rs` allows the Windows `AttachConsole` call with the documented parent
process sentinel. It passes no pointers; Rust output uses the OS standard handles rather than the
C++ CRT's `freopen_s`. Live console behavior has not been verified.
`windows.rs` makes the start menu shortcut that notifications need, with COM calls.
