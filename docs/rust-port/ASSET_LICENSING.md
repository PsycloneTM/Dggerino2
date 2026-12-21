# Asset licensing

`REUSE.toml` annotates resource files by provenance, checked by SHA-256 against Chatterino2
(`d0b309f7`) and Chatterino7:

- Files matching Chatterino2: MIT, credited to its contributors.
- Files found only in Chatterino7 (mostly Kick badges): MIT, credited to its contributors.
- `emoji.json`, `appdata.xml` and the MIT licence texts: credited as each source declares.
- `icon.ico`, `icon.png`, `icon.svg`, `dggerino.icns` and `badges/platform-{dgg,kick,twitch}.svg`:
  MIT, made by the project owner.
- Existing per-directory annotations (sounds, Fluent icons) are unchanged.

Neither upstream annotates most of these files individually, so MIT is the repository licence.
It does not grant rights in third-party artwork or marks (contributor avatars, Twitch and Kick art).

## Third-party licence texts

Each file in `resources/licenses/` is labelled with the licence it contains, and the official SPDX
texts are in `LICENSES/`. These labels describe notices carried over from the C++ application; they
do not add dependencies to the Rust port. `hunspell.txt` holds only the GPL-2.0 text.
