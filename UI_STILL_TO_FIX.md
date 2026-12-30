# Dggerino Windows UI: work register

Work is active on local branch `fix/ui-cpp-parity` in `worktrees/ui-parity`.
Nothing is pushed. The detailed differences, evidence and work order are in
[WINDOWS_UI_DIFFERENCES.md](docs/rust-port/WINDOWS_UI_DIFFERENCES.md).

## Differences to address

- WIN-01: shared controls now support keyboard focus and activation; check specialised picker/editor controls next.
- WIN-02: main colour-picker spacing and native window controls verified in Windows pictures; small preset-row baselines remain.
- WIN-03/04: font ordering corrected. Legacy Windows families and additional per-family weights still need checking; Segoe UI's weights already match.
- WIN-05: confirm and correct the split-menu width/content measurements.
- WIN-06: highlight-editor and colour-picker window buttons verified in Windows pictures.
- WIN-07: General content/sidebar proportions corrected and captured on Windows.
- WIN-08: Pick Font list spacing differs slightly; its overall size already matches.
- WIN-09: check the user-card avatar background on Windows.
- WIN-10: highlight outcome-group spacing and initial focus.
- WIN-11: hotkey editor size and default-form label column now match in Windows pictures; check action-specific argument labels.

## Not checked yet

- Emote menu opening like Settings on Windows.
- Colour picker, hotkey editor and additional font-family states.
- User-card and chatter-list placement.
- Chat line height with identical messages and fonts.
- Other DPI/window states; macOS, FreeBSD and Wayland remain unverified.

## Keep different on purpose

- Settings stays over the main window, regardless of the pointer's monitor.
- The emote menu opens like Settings rather than restoring its last position.
- Keep Rust's readable layout where C++ clips text.
- Do not close, move or resize unrelated windows on other monitors.
