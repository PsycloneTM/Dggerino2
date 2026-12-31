# C++ and Rust UI parity test matrix

Compare portable Chatterino DGG (C++) with portable Dggerino (Rust) on Windows first. Repeat applicable rows with a same-OS reference for each additional platform. Use the [C++ source inventory](UI_SOURCE_CHECKLIST.md) to account for every surface and the [Windows findings](WINDOWS_UI_DIFFERENCES.md) for measured differences and prior evidence.

## Set up each comparison

- Record both commits or build identifiers, OS version, display scale and resolution, theme, chat font family/size/weight, app zoom, client dimensions, and profile fixture.
- Start with separate portable profiles and each app's untouched defaults. Compare defaults first. Then use identical settings, channels, messages, images, and account permissions when isolating rendering differences. Use test fixtures for account, moderation, and failure states.
- Capture the same step in both apps. Record window and client dimensions separately. Save screenshots for appearance and short action traces for focus, timing, positioning, and persistence. Use the main monitor for desktop interaction and leave unrelated windows alone.
- Record one result per surface and state using the result template below. Recheck affected states after changes. Use the [deviations list](DEVIATIONS.md) to confirm intentional differences.

## Screens and workflows

### Automated Windows tour

Run the [Windows tour](../../tools/ui_tour.py) with Python and Pillow. Give it
two dedicated portable test directories with the runtime files and a `modes` file
containing `portable`. Name their executables `DggCompareCpp.exe` and
`DggCompareRust.exe`. The tour writes its fixture layout into each directory
and opens its own copies on the primary monitor. It groups takes by layout and
keeps the main windows open between takes in each group. Consecutive Settings
pages use the same dialog.

```powershell
python -B tools/ui_tour.py --cpp 'C:\tour\cpp' --rust 'C:\tour\rust'
```

The scene list covers all 13 initial Settings pages, main window and tab
states, menus and popups, a paired Twitch tab, and mixed service tabs with Kick
in Rust. Each completed scene saves screenshots and updates the report under
`target/ui-tour/`. Use `--only twitch-tab-title mixed-service-tabs` to run the
channel batch. Inspect the Twitch title after the display name arrives. In an
anonymous profile, a live badge request can fail while bundled global badges
still render. Capture a message with a known global badge to verify that fallback.

The tour covers the states defined in [scenes.json](../../fixtures/pixel/scenes.json).
Use the single-pair capture for matrix rows that need additional fixtures or
interaction, such as signed-in states, custom badges, or another DPI.

For a Windows screenshot pair, open the same state in both portable copies and
run the [capture script](../../tools/capture_ui_parity.py) with Python and Pillow.
Use a unique title substring for each target window. Both windows must be visible
and entirely on the primary monitor.

```powershell
python tools/capture_ui_parity.py WIN-04-bahnschrift --cpp 'C:\portable-cpp\chatterino.exe' --cpp-title 'Pick Font' --rust 'C:\portable-rust\UiParityRust.exe' --rust-title 'Pick Font'
```

Each run saves the original PNGs, a labeled `pair.png`, and `capture.json` in a new
folder under `target/ui-parity-captures/`. Link the pair from the result row.

| Surface | States and comparisons to run |
| --- | --- |
| Startup and main window | First run, normal reopening, restore after crash, offline startup, update available, native title bar controls, app icons, account and settings buttons, empty view, notification badges, tray and taskbar behavior. |
| Tabs and splits | Empty, single and many tabs; selected, unread and highlighted states; overflow, wrap, close buttons, add, rename, reorder, drag and drop, resize handles, split focus, pop out and reattach. Check saved layout after reopening. |
| Channel selection and split menus | Every shared service and channel type, invalid and empty values, recent choices, loading and offline states. Compare menu entry order, availability by permission, separators, shortcuts, hover, checked rows, submenus and edge placement. |
| Chat message layout | Same message stream with timestamps, names, badges, links, emotes and replies. Compare baselines, wrapping, spacing, selection, compact modes, mentions, first messages, subscriptions, announcements, deleted messages, moderation notices, Unicode, emoji, mixed scripts and long unbroken text. |
| Chat scrolling and selection | Live follow, scrolled history, new-message indicator, jump to bottom, wheel and trackpad, scrollbars, highlight markers, drag selection across rows, double-click words, clipboard and platform selection behavior. |
| Chat input and completion | Anonymous, connected and disconnected; placeholder, send and history, edit and undo, multiline, limits, paste, IME, command/name/emote suggestions, no results, reply preview and cancel; Ctrl/Shift/Alt interactions and focus after send. |
| Emotes, badges and link previews | Loaded, loading, unavailable, animated and static assets; transparency, image scaling, tooltips, preview placement, emote menu search, grouping, favorites, insertion, scrolling and launch from main or popup chat. |
| User card and chatter list | Default, custom and animated avatar; anonymous, self, moderator and other user; counts, filtering, scrollbars, loading/error states, moderation options, placement near edges and launch from popup chat. |
| Search, reply threads and auxiliary panels | Empty, loading, results, no results and error; jump to result, copy, context actions, reopen and size. Include followed channels, DGG embeds, filters, split instructions and chat mode dialogs where supported. |
| Overlay and popup chat | Open, drag, resize, topmost, click-through, opacity, zoom, focus, close, restore, and clipping at edges. Compare content from the same split and verify the main window remains usable. |
| Accounts and sign-in | Empty and populated account lists, selection, switches, expired login, cancelled login, validation and errors. Compare enabled actions and native prompt placement using test accounts or fixtures. |
| Settings pages | General, Accounts, Nicknames, Commands, Highlights, Ignores, Filters, Hotkeys, Moderation, Live Notifications, External Tools, Plugins and About. Check all nested tabs and scrolled sections, search hits and no hits, table sorting and edits, enable/disable dependencies, restore defaults, Apply/OK/Cancel and reopen. |
| Settings editors and pickers | Highlight built-ins plus Message/User/Badge/Filter, badge icons, filter creator, hotkey editor across categories, file pickers, color controls, fonts including variable weights, editing and validation, reset, confirmation, preview and cancel. |
| External actions and failures | Streamlink quality selection and errors, opening links, custom sounds, file dialogs, notifications, reconnect, crash recovery, alerts and progress. Use controlled fixtures and compare what happens after dismissal or retry. |

## Run on each applicable surface

### Channel names in tabs

- **Twitch:** Open the same channel with a mixed-case display name in both apps,
  using its lowercase login to open it. Leave the tab title automatic. Capture
  the tab and split header after Twitch supplies the name. Compare capitalization
  and localized names. Repeat after reconnect and reopening the saved layout.
- **Kick and destiny.gg:** Capture each service in its own Rust tab and again
  alongside Twitch. Compare with C++ wherever the reference supports the same
  channel type. Use the service's expected title for Rust-only channel types.
- **Mixed splits:** Check name order, duplicates, truncation, and the result of
  manually renaming the tab and then clearing the custom title.

| Dimension | Compare |
| --- | --- |
| Geometry | Window, content and control size; minimum and maximum; alignment, padding, labels, rows, columns, clipping, scrollbars, content growth, wrapping and empty space. |
| Appearance | Light, dark, system and supported custom themes; fonts, weights, colors, borders, opacity, icons, imagery, default and disabled contrast, animation and tooltip text. |
| Control states | Default, hovered, pressed, focused by keyboard or mouse, selected, checked, mixed, disabled, inactive window, validation error, pending, success, empty and populated. |
| Keyboard and accessibility | Tab and Shift+Tab order, disabled items skipped, focus indication, arrow keys, menu keys, Enter/Space, Escape, accelerators, text editing, shortcuts and conflicts, screen-reader names, roles, values and state announcements. |
| Pointer and input devices | Click, double-click, right-click, drag, drop, wheel and trackpad; touch where supported. Check outside-click dismissal and focus restoration. |
| Window lifecycle | Ownership, initial focus, modality, window stacking, minimize/maximize/restore, repeat open, close parent first, open from popup chat, persistence, taskbar behavior and position at edges. |
| Scaling and placement | 100%, 125%, 150%, 200% where available, app zoom, different sizes, mixed DPI and work areas, saved geometry, off-screen recovery and monitor transitions. Record which configurations were actually run. |
| Content boundaries | Empty, one, many, duplicate, long, localized, malformed and unavailable data; offline and reconnect; concurrent updates while a menu or editor is open. |
| Feedback and timing | Loading, hover delay, animation, reconnect, progress, repeated actions, errors, retry, sound and notification timing. Use an action trace or recording when one image cannot establish behavior. |

## Known acceptance rules and follow-up

- Keep Settings centered over the main window. Verify the emote menu follows the same placement, including when invoked from a popup. Keep readable Rust headings where C++ clips them.
- Keep the accepted Roman and Script omission and other recorded deviations. Treat startup registration and displayed version or profile paths as environment-dependent values.
- Prioritize variable font weights, color and highlight keyboard routes, badge images and a fresh screenshot of the fixed badge dropdown width, chatter list scrollbar, reply-thread sizing, and menu states. The Windows findings contain prior comparisons and open items.

## Result template

| Surface and source | Setup and actions | C++ result | Rust result | Status | Evidence | Follow-up or deviation |
| --- | --- | --- | --- | --- | --- | --- |
| Example: Pick Font / variable weight | Windows, 100%, same installed font, select Bahnschrift | Record list and preview | Record list and preview | Unverified | Add paired captures | Compare list and selected default |

Use **Match**, **Difference**, **Accepted**, **Unverified**, or **Not applicable**. Record a reason for Accepted and Not applicable. A screenshot supports the visible state it shows. Record interaction results separately and keep untested states open. Audit the surface list against both source trees before calling coverage complete.
