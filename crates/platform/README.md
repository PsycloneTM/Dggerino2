# platform

Operating system services. SPDX-License-Identifier: MIT

- **Replaces:** `src/controllers/sound/*`, `src/singletons/Toasts.*` (WP-306). Later WPs add the
  rest of the plan's §4.3 row.
- **Owner:** WP-306 and WP-504.
- `uploader` replaces `src/singletons/ImageUploader.*` and `src/util/ImageUploader.*`.
  It prepares local images, imports and exports ShareX settings, posts files via `chat-net`
  and records public and deletion links in `ImageUploader.json`. Treat the log and
  exported headers as private. The confirmation and queue live in `app-ui/src/live/upload.rs`.
- `streamlink`, `custom_player` and `incognito` cover the external-player and private-browser
  launchers from WP-506; `xdg` provides the freedesktop directory and desktop-file helpers used by
  private-browser discovery.
- **Status:** compiles. `sound` is used by the application; `toasts` is not yet.
- **Build:** Linux needs the ALSA headers (`libasound2-dev` or `alsa-lib-devel`).
