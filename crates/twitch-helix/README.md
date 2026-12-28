# twitch-helix

Typed Twitch Helix REST client (about 78 methods) with error mapping.

- **Replaces (C++):** `providers/twitch/api/*`
- **Owning WP:** WP-402
- **Tests to port:** `Helix`
- **Depends on:** chat-net, chat-model
- **Status:** all methods are ported. `tests/requests.rs` checks them against a local server, not
  against real Twitch. Nothing in the application uses them yet.

`Helix` is the client. Its methods are async and return typed answers from `types.rs`, or a
`HelixError` whose `ErrorKind` tells what went wrong. The C++ has an enum per method; here one enum
covers all. Dropping a future cancels its request.

This crate must not depend on any UI toolkit (plan section 3.5).
