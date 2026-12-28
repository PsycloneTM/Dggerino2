# app

The application binary.

- **Replaces (C++):** `src/main.cpp` wiring (the logic lives in `app-core`)
- **Owning WP:** WP-108 (entry point), WP-309 (beta), WP-507 (release packaging)
- **Tests to port:** -
- **Planned dependencies (plan section 4.2):** app-ui, app-core, twitch-chat, kick, dgg, emote-providers, chat-rules, platform
- **Status:** opens destiny.gg chat and handles startup recovery.

## Beta builds

In GitHub Actions, open a successful Build run on main and download the
`dggerino-beta` artifact for your OS and CPU. Extract the zip and run the
Windows installer or macOS package, or install the Ubuntu package with
`sudo apt install ./dggerino-beta_*.deb` from a folder containing just that version.
These builds are unsigned for distribution. Each Build run uses its run number
as the last version component. Install a newer package to upgrade manually.

The beta shares settings with the C++ app. Close it and back up your settings
before first launch. The separate archive artifact also includes the CLI.
