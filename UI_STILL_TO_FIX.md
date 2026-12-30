# Dggerino Windows UI: work register

Work is active on local branch `fix/ui-cpp-parity` in `worktrees/ui-parity`.
Nothing is pushed. The detailed differences, evidence and work order are in
[WINDOWS_UI_DIFFERENCES.md](docs/rust-port/WINDOWS_UI_DIFFERENCES.md).

## Still open

- WIN-03: Roman and Script are old vector fonts that the Rust drawing toolkit cannot use. Accept, or ask for extra work.
- WIN-04: variable fonts (Bahnschrift, Cascadia) still need a C++ comparison of their weights.
- WIN-10: the badge list has no badge pictures.
- WIN-01: the colour square, sliders and right-click setting menus are mouse only.
- Chatter list scrollbar looks wider than in C++.

## Fixed in the last pass

- Keyboard use of the pickers, highlight editor and shortcut boxes.
- Colour picker and Pick Font spacing and buttons (WIN-02, WIN-08).
- Split menu shortcut column (WIN-05); the width already matched on Windows.
- User card was too tall (WIN-09; no grey square found).
- Highlight editor kinds, badge row, Add menu (WIN-10).
- Hotkey choices are No/Yes, and long labels widen the window (WIN-11).
- Chatter list opened too high (WIN-12). Chat line height already matches.

## Not checked yet

- Emote menu after moving the main window or from a popup chat window.
- User card near a screen edge, reply-thread window size.
- Settings with the pointer on the other monitor; menu hover states.
- Other DPI/window states; macOS, FreeBSD and Wayland remain unverified.

## Keep different on purpose

- Settings stays over the main window, regardless of the pointer's monitor.
- The emote menu opens like Settings rather than restoring its last position.
- Keep Rust's readable layout where C++ clips text.
- Do not close, move or resize unrelated windows on other monitors.
