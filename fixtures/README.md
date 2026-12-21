<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# C++ compatibility fixtures (WP-003)

The fixture set is exported from the frozen C++ source tree by
`tools/export_cpp_fixtures.py`. The manifest records SHA-256 and byte length for every file.

## Contents

- 244 snapshots: EventSub (82), IrcMessageHandler (120), Settings (26), ImageUploader (16).
- 8 APNG fixture byte arrays from `tests/src/ApngDecoderFixtures.inc`.
- 5 raw DGG protocol frame inputs from `tests/src/DggFrame.cpp`.
- 70 link parser cases from `tests/src/LinkParser.cpp`.

`PluginMessageCtor` snapshots are intentionally excluded because Lua/plugin support is out of
scope. `tests/snapshots/REUSE.toml` is metadata, not a test fixture.

## Rebuild / verify

From the repository root, with the frozen C++ tree available at `../Dggerino-dgg`:

```sh
python3 tools/export_cpp_fixtures.py ../Dggerino-dgg --output /tmp/dggerino-fixtures
diff -ru fixtures/snapshots /tmp/dggerino-fixtures/snapshots
diff -ru fixtures/inline/apng /tmp/dggerino-fixtures/inline/apng
cmp fixtures/inline/dgg-frame.json /tmp/dggerino-fixtures/inline/dgg-frame.json
cmp fixtures/inline/link-parser.json /tmp/dggerino-fixtures/inline/link-parser.json
cmp fixtures/manifest.json /tmp/dggerino-fixtures/manifest.json
```

Do not regenerate fixtures from a moving C++ tree without recording its Git SHA and submodule
status. New inline fixtures should be exported by the work package that ports the owning C++ test.
Never place real access tokens or other secrets in fixtures.
