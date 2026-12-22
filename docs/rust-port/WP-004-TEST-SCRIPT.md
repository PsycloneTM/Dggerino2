<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# WP-004 test script (gates 1 to 6)

> The spike and its `--spike` flag have since been removed from the code. What follows is a record; to run it, check out a commit that still has `crates/app-ui/src/platform.rs`.

Run `cargo run --release -p app -- --spike`. For each run record the commit, OS and version, CPU, GPU, display
refresh rate and scale, and on Linux the desktop and X11 or Wayland. Results go in
`WP-004-UI-VALIDATION.md`. The pass rules there apply; this file only says how to check them.

The spike opens with 500 messages and 16 animated placeholder emotes per row.

## Known limits

- Attaching and embedding are Windows only, as in the C++ client.
- Wayland does not let an application ask to be always on top; the toolbar says so.

## Gate 1: rendering

1. Leave the slider at 16. Count the emotes on screen and record it (at least 200; enlarge the window if needed).
2. Scroll from end to end with the wheel and the touchpad for 30 seconds.
3. Record the "frame interval" readout (16.7 ms or less at 60 fps) and attach a profiler capture,
   since one readout does not show dropped frames.
4. Set the slider to 0, stop touching the window for 30 seconds, and check in Task Manager, Activity
   Monitor or `top` that CPU and GPU use fall to about zero.

## Gate 2: selection and copy

1. Drag from the middle of one message, over emotes, into the middle of a message two rows down.
2. Press Ctrl+C (Cmd+C on macOS), paste into a text editor, and compare with the same selection rules
   in the C++ client: partial first and last lines, line breaks, emote names.
3. Repeat upwards, and across the Arabic and emoji rows.
4. Drag past the top and bottom edges and check the chat scrolls and the selection follows.

## Gate 3: IME

In the input box, on Windows, macOS, Linux X11 and Linux Wayland, with Japanese and one of Chinese or
Korean: compose, check the candidate window sits at the caret, commit, cancel with Esc, then compose in
the middle of existing text. Check that the Enter which commits a composition does not also send the message.

## Gate 4: accessibility

With NVDA, VoiceOver and Orca, Tab and Shift+Tab through the toolbar, the chat list, the settings
table, the colour picker and the input. Record the name, role and state announced for each, and what
cannot be reached. Check that Space or Enter works the checkboxes and buttons, and arrows the sliders.
In the chat list use Up, Down, Page Up, Page Down, Home and End, check each message is read with its
emote names, then copy it with Ctrl+C (Cmd+C).

## Gate 5: windows

Tick "Second window", move it, close it from its title bar and check the box unticks. Test "Always on
top" against another application, then "Frameless", on each platform. On Windows, tick "Attach", focus
a browser within 3 seconds, then move, resize and close the browser; the spike should follow its right
edge and stop when it closes. Repeat on a display with a different scale. Keep emotes animating while
dragging the title bar.

Embedding works as in C++. On Windows, open Notepad, get its window ID in PowerShell with
`(Get-Process notepad).MainWindowHandle`, then run
`cargo run --release -p app -- --spike --x-attach-split-to-window=<id>`. Record whether the chat draws inside
Notepad, moves with it, takes mouse and keyboard input and closes with it. The `created-window` reply
and the `set-channel` message need a host that handles `WM_COPYDATA`, which Notepad does not.

## Gate 6: settings widgets

Tick "Settings table". Add rows, edit cells (including with an IME) and sort by phrase. Click a colour
swatch, then use a preset, each of the red, green and blue sliders, and a hex value followed by Enter.
Record what an editable settings page would still need.
