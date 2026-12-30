# Dggerino Windows UI: work register

Work is active on local branch `fix/ui-cpp-parity` in `worktrees/ui-parity`.
Nothing is pushed. The detailed differences, evidence and work order are in
[WINDOWS_UI_DIFFERENCES.md](docs/rust-port/WINDOWS_UI_DIFFERENCES.md).

## Differences to address

- WIN-01: keyboard navigation and focus outlines on buttons, checkboxes and dropdowns.
- WIN-02: colour picker layout and native window controls, pending Windows comparison.
- WIN-03/04: Pick Font family enumeration and weights for additional families. Segoe UI's weights already match.
- WIN-05: confirm and correct the split-menu width/content measurements.
- WIN-06: verify the pending highlight-editor Minimize/Maximize changes on Windows.
- WIN-07: General content/sidebar proportions differ by roughly 10 pixels at equal size.
- WIN-08: Pick Font list spacing differs slightly; its overall size already matches.
- WIN-09: check the user-card avatar background on Windows.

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
