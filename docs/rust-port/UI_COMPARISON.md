# UI comparison with C++

## Reference and setup

This comparison is in progress. It does not establish complete UI parity.

The C++ reference is Chatterino DGG Nightly 2.5.6, commit `5efc6db23`, built on
2026-12-14. Its source is the frozen `Dggerino-dgg(19)/Dggerino-dgg` tree.
The Rust baseline is `580a169`, with the changes on `fix/ui-cpp-parity`.

Both Linux applications run on the same isolated Xvfb display under WSL2 with
Openbox. Test profiles are separate and anonymous. The main windows have matching
650 by 900 client areas. Settings start at 915 by 600. Both chat profiles use
DejaVu Sans at 11 points, since Arial is absent from the Linux installation.
Qt can increase a dialog's minimum width for its contents.

The first Rust captures used an older integration binary. Final captures use a
fresh release build from the source above. Findings below were rechecked in that
build. No Windows desktop control is used for the WSL2 comparison.

## Changes verified in this pass

| C++ behaviour | Rust correction | Evidence |
| --- | --- | --- |
| `SplitContainer::paintEvent` uses `ChatMedium` for the empty-page prompt | Resolve its family, weight and size from the chat settings | Rendered prompt and `an_empty_split_uses_the_chat_font_size` interaction test, including unchanged tab height |
| `Fonts::fontFamily` keeps `UiMedium` independent of the chat font | Main window uses the default UI family | Source comparison; chat views keep their own message font |
| QWidget form controls use a UI font | Settings and form dialogs choose an installed system sans-serif family on Linux and the system UI font on Windows/macOS | Rendered settings; the WSL2 fontconfig preference names absent FreeSans, so an installed fallback is required |
| Linux settings controls have shorter heights | Match measured search, combo, checkbox and dialog-button heights and first-section padding | General page captures at equal client dimensions |
| External Tools explains where the custom-player action appears | Restore the missing second paragraph | C++ `ExternalToolsPage.cpp` and rendered Rust page |
| Logging explanation separates the path and next sentence | Restore the missing full stop | C++ Moderation page and rendered Rust page |

The geometry changes apply to Linux and FreeBSD. Windows and macOS geometry is
unchanged. FreeBSD has not been rendered in this comparison.

## Captured settings pages

Paired captures cover the initial view of General, Accounts, Nicknames, Commands,
Highlights, Ignores, Filters, Hotkeys, Moderation, Live Notifications, External
Tools, Plugins and About. These are visual observations of the initial pages,
not proof that every control, subsection, scrolled row or modal works.

Both implementations include the experimental DGG wording in the channel picker.
The differing Highlights tip is selected from a list in C++; it is not a parity
defect. Product naming, unimplemented plugin controls and other accepted
differences remain governed by `DEVIATIONS.md`.

## Validation

- Rust formatting and Clippy for all app-ui targets pass.
- App-ui tests pass with 223 cases, plus 5 minidump checks. One case is ignored.
- The release application builds successfully in WSL2.
- The rebuilt app has been inspected on the isolated display.

## Remaining comparison work

- Main chat rendering with matched fonts, message density and scale settings.
- Populated tables, row editing, scrollbars and every General subsection.
- Channel, login, font, color, highlight, hotkey and filter dialogs.
- Emote menus, user cards, search, context menus and overlays on all three sites.
- Wrapped and vertical tabs, split resizing and additional chat windows.
- Windows and macOS appearance using their native fonts and decorations.

Font rasterization differs between Qt and GPUI. Matching labels or passing tests
alone does not establish that the rendered layouts match. Retain captures and
recheck each changed surface before marking the comparison complete.
