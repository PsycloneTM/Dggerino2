# app-core

Settings, paths, accounts, app context, window descriptors, logging.

- **Replaces (C++):** `Application.*`, `main.cpp`, `RunGui.*`, `singletons/{Settings,Paths,Logging,FileLogger,StreamerMode,WindowManager(data)}`, `common/{Args,Env,Modes,Version,WindowDescriptors,ChatterinoSetting}`, `controllers/{accounts,logging,userdata}`
- **Owning WP:** WP-108 (+ WP-301 window descriptors, WP-306 logging)
- **Tests to port:** `Settings` (+26 snapshots), `Updates` (partly)
- **Planned dependencies (plan section 4.2):** chat-model, chat-net, platform
- **Status:** WP-108 minimal set: args, env, modes, version, paths, logging, settings (atomic save,
  nine backups, change listeners), DGG account storage and `window_layout` (WP-301).
- **Closed splits:** `closed_splits` (WP-301, not compiled).
- **Chat logs:** `chat_log` (WP-306, not compiled, not connected).
- **Not here yet:** settings migrations (WP-304/308), Twitch and Kick accounts.
- **Deferred from the C++ classes:**
  - `Paths`: `Plugins` (out of scope with the Lua plugins); `applicationFilePathHash`, only used by
    native messaging (`platform`, WP-505).
  - `Args`: help text and the argument list reused on restart (`currentArguments`). Parsed but
    not yet acted on: crash recovery, embedding, browser host, scaling and local EventSub.
  - `Env`: recent-messages URL, link-resolver URL and Twitch server host/port/secure, to be added
    with the code that reads them. The proxy URL is read by `chat-net`.
  - `Version`: only the package version and a debug marker. Commit, build date, nightly and OS
    details are not reported.
- **Tests:** the 26 C++ Settings snapshot inputs are checked for loss-free saving only, not for
  migration or cleanup output; WP-304/308 must compare it. Windows and macOS behaviour has not been run.
