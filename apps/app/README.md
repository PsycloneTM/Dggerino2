# app

The application binary.

- **Replaces (C++):** `src/main.cpp` wiring (the logic lives in `app-core`)
- **Owning WP:** WP-108 (entry point), WP-309 (beta), WP-507 (release packaging)
- **Tests to port:** -
- **Planned dependencies (plan section 4.2):** app-ui, app-core, twitch-chat, kick, dgg, emote-providers, chat-rules, platform
- **Status:** opens destiny.gg chat and handles startup recovery.

## Beta builds

Every commit to `dgg` replaces the
[nightly release](https://github.com/PsycloneTM/Dggerino2/releases/tag/nightly-build) with a Windows
installer and portable zip, a macOS package and an Ubuntu package. Install the Ubuntu package with
`sudo apt install ./Dggerino-ubuntu-<version>-x86_64.deb`. The builds are unsigned. Each Build run uses
its run number as the last version component. Install a newer package to upgrade manually.

The installed beta shares settings with the C++ app. Close it and back up your settings before first
launch. The portable zip keeps its settings beside the program. The separate `dggerino-<system>`
artifact of a Build run also includes the CLI.
