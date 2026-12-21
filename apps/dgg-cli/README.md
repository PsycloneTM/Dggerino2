# dgg-cli

Headless DGG client: the M1 acceptance harness, kept for diagnostics.

- **Replaces (C++):** (no C++ counterpart)
- **Owning WP:** WP-109
- **Tests to port:** - (`tests/session.rs` runs a session against a local stand-in server)
- **Status:** text front end of `DggChatServer`. Run against the live site on Windows.

```sh
cargo run -p dgg-cli                      # guest, read only
DGG_LOGIN_KEY=<key> cargo run -p dgg-cli  # send, /w, /die, vote by number, /reconnect, /quit
```
