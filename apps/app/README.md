# app

The application binary.

- **Replaces (C++):** `src/main.cpp` wiring (the logic lives in `app-core`)
- **Owning WP:** WP-108 (entry point), WP-309 (beta), WP-507 (release packaging)
- **Tests to port:** -
- **Planned dependencies (plan section 4.2):** app-ui, app-core, twitch-chat, kick, dgg, emote-providers, chat-rules, platform
- **Status:** opens destiny.gg chat and handles startup recovery.

## Beta builds

Every commit to `dgg` replaces the
[nightly release](https://github.com/PsycloneTM/Dggerino2/releases/tag/nightly-build), which holds:

- Windows: an installer, a portable zip, a plain zip and debug symbols, for x86-64 and, marked
  experimental, for ARM64
- macOS 13 and later: a universal disk image
- Linux: packages for Ubuntu 22.04, 24.04 and 26.04, an AppImage and a Flatpak bundle

The builds are unsigned. Each Build run uses its run number as the last version component. Install a
newer package to upgrade manually.

The installed beta shares settings with the C++ app. Close it and back up your settings before first
launch. The portable zip keeps its settings beside the program.

A Build run offers the same files, each as a download of its own. Its `with-cli-<system>` downloads
hold the bare programs, including the CLI.
