# UI updates needed to match the C++ build on each OS

## Decision and scope

This is the working UI comparison and update plan, not a claim that every screen
already matches. The target is the C++ application **on the same OS**, with its
factory appearance settings. Linux screenshots must not determine Windows or
macOS measurements.

**Keep Rust's improvements where C++ clips text and Rust displays it correctly.**
Do not introduce clipping, hide useful text, or add a horizontal scrollbar merely
to reproduce a C++ layout defect. Conversely, headings clipped in Rust still need
fixing. Match content, hierarchy and behaviour while preserving this readability
exception. This records the owner's explicit preference for this comparison.

Existing accepted differences in [DEVIATIONS.md](DEVIATIONS.md) are excluded from
the update backlog unless the owner separately changes that decision. A different
profile path, product name, version, current chat message, cache size or platform
is not by itself a UI defect.

## Reference and evidence

- C++: Chatterino DGG Nightly 2.5.6, `5efc6db23`, dated 2026-12-14. The running
  binary's About page reports Qt 6.11.1. Source reference:
  `Dggerino-dgg(19)/Dggerino-dgg`.
- Rust: baseline `580a169`, branch `fix/ui-cpp-parity`, including local UI changes.
  Some fixes are in local commit `8135cfe`; subsequent changes are not yet merged.
- Rendered platform: Ubuntu 22.04 under WSL2, isolated Xvfb/Openbox X11 display,
  anonymous factory profiles. No Windows desktop control or real account used.
- Main windows: factory 600 × 500 client area at scale 1. Settings captures:
  931 × 600 client area for both implementations, after C++'s content minimum
  increased its original 915-pixel width. Channel picker: 300 × 290 on Linux.
- Chat font remains the default Arial, 11 pt. Arial is absent here; fontconfig
  resolves it to Nimbus Sans. Settings controls resolve to DejaVu Sans. The older
  manually selected DejaVu chat-font captures are diagnostic only, not the final
  default baseline.
- Evidence directory: `ui-comparison` in the main folder, `Downloads/Dggerino2-main`, outside Git.
  `index.html` displays paired captures. Names in the tables below identify exact
  image pairs: `cpp-<name>.png` and `rust-<name>.png`.
- Reviewed captures: all 13 initial settings pages, all 11 General section anchors,
  channel picker Twitch/DGG pages, factory empty window, and live DGG pinned/chat
  view. This does not cover every scrolled row, dialog state or platform.

## What C++ actually varies by platform

The application explicitly selects **Qt Fusion** in `src/RunGui.cpp`; it does not
simply use the OS's default widget theme. Fonts, DPI, window-manager behaviour,
platform integration and build options still affect the result.
`resources/qss/settings.qss` explicitly sets Segoe UI at 14 pixels for settings,
with Segoe UI Light for section titles, subtitles and navigation. These are
distinct from the per-OS chat defaults. Missing faces are substituted by Qt.

| Rule | Windows | macOS | Linux | FreeBSD / other Unix |
| --- | --- | --- | --- | --- |
| Default chat family/size, `singletons/Settings.hpp` | Segoe UI, 10 pt | Helvetica Neue, 16 pt | Arial, 11 pt | Falls through to Arial, 11 pt |
| Custom UI font styles, `singletons/Fonts.cpp` | Default family, independent of chosen chat family | Same rule | Same rule | Same rule |
| QWidget controls | Qt Fusion with resolved widget font and metrics | Same principle; verify Cocoa integration separately | Same principle; resolved font depends on installed fonts/configuration | Must capture on actual FreeBSD; Linux is not proof |
| New main window, `widgets/Window.cpp` | 600 × 500 multiplied by application scale | Same formula | Same formula | Same formula |
| Initial settings size, `dialogs/SettingsDialog.cpp` | Requests 915 × 600; layout minimum can enlarge it | Same source request | Same source request | Same source request |
| Window frame, `widgets/BaseWindow.cpp` | Windows-specific handling, including Windows 10 versus 11 borders | macOS managed/topmost handling | X11/Wayland and window-manager handling | Check actual backend and available helpers |
| Menus and keys | Windows shortcuts and titlebar handling | Command-key conventions, menu shortcuts/mnemonics configured in `RunGui.cpp` | Linux shortcuts and menu placement | Verify backend-specific behaviour |
| Browser settings, `settingspages/GeneralPage.cpp` | Windows attachment wording, portable registration button, attach-to-any-browser option | Non-Windows manifest controls | Non-Windows manifest controls plus XDG-path explanation | Check preprocessor branches; do not assume Linux-only wording applies |
| Notifications | Windows options | Some behaviour is an accepted deviation | Depends on `CHATTERINO_WITH_LIBNOTIFY` | Depends on build features/backend |

There **are** explicit OS-version checks: `BaseWindow.cpp` detects Windows 11
(build 22000 and later) and changes border/layout handling. The chat-font defaults
above are OS-family choices, not per-version choices. Qt-version branches also
exist, for example timestamp `tnum` support in `Fonts.cpp` for Qt 6.7 and later.
Record OS build, Qt version, DPI and display backend with future captures.

## Findings and required updates

These are observations in the baseline Linux captures. Their existence on Windows,
macOS or FreeBSD has not been established. Priority describes visual/readability
impact, not an assertion of a crash or lost feature. The implementation log below
records subsequent fixes; keep the baseline evidence for before/after comparison.

| ID | Priority | Surface and evidence pair | Difference | Update / acceptance check | Likely Rust source |
| --- | --- | --- | --- | --- | --- |
| UI-01 | High | Nicknames, `nicknames` | Rust wraps “Enable regex” and “Case-sensitive” below a header too short to show both lines. C++ shows these labels on one line. | Size columns from measured label width or grow the header; no cut-off labels at the factory size, scaled size or narrower window. | `live/tables.rs`, `columns`, `table` |
| UI-02 | High | Ignore Messages, `ignores` | Rust clips wrapped Case-sensitive/Replacement labels. C++ fits these headings in its captured layout. | Apply the shared header fix, preserving useful Pattern width and readable full labels. | `live/tables.rs` |
| UI-03 | High | Commands, `commands` | Rust's Show In Message Menu heading wraps into more lines than its allocated height. C++ also has a constrained heading, so its clipping is not a target. | Fit or wrap the full Rust heading with a sufficient height; retain Rust's better result wherever it already fits. | `live/tables.rs` |
| UI-04 | Medium | General, `general-interface` and other `general-*` pairs | Right navigation starts farther right and its links have a larger vertical pitch in Rust. Form controls start at a different horizontal position. | Match the same-OS sidebar and form proportions, but keep Rust's readable controls instead of C++'s horizontal overflow/clipping. | `live/settings.rs`, `live/general_rows.rs` |
| UI-05 | Medium | General Chat/Messages/Emotes/Advanced | Small extra row/heading gaps accumulate down the page; later rows drift relative to C++. | Measure shared checkbox, section and subtitle spacing once, then recheck every General section. Do not change saved default values. | `live/settings.rs`, `live/general_rows.rs` |
| UI-06 | Medium | Nicknames/Filters, `nicknames`, `filters` | Table toolbar and header start lower in Rust; Filters' lower checkbox starts higher. | Match outer margins, explanatory-text height and table allocation, independently of header readability fixes. | `live/tables.rs`, `live/pages.rs` |
| UI-07 | Medium | Hotkeys, `hotkeys` | Name column is narrower in Rust; category heading and row baseline/weight differ. | C++ source confirms ResizeToContents for the first column, not a spanning category cell. Match content-based widths and HotkeyModel's explicit fonts; test long custom names and key combinations. | `live/tables.rs` |
| UI-08 | Medium | Highlights, `highlights` | Inner tabs, description, toolbar and table start at different heights. Visible colour chips and some audio/action symbols differ. | Align geometry. Separately compare serialized default highlight outcomes before changing colours/symbol semantics; screenshot differences alone do not prove a wrong default. | `live/highlights.rs`, `live/pages.rs`; rules defaults |
| UI-09 | Medium | Ignores, `ignores` | Inner panel and toolbar padding are larger in Rust. | Fix shared tabbed-panel geometry; verify Users as well as Messages. | `live/pages.rs`, `live/tables.rs` |
| UI-10 | Medium | Moderation Logs, `moderation` | Rows drift progressively lower in Rust. Table begins roughly 20 pixels lower. The description wraps differently. | Match tabbed-page margins and inter-row spacing. Compare with equal-length sample paths; old/new profile paths and log sizes naturally differ. | `live/pages.rs`, `live/tables.rs` |
| UI-11 | Medium | Live Notifications, `notifications` | Rust's explanation wraps to an additional line and checkbox rows are farther apart, moving the action selector lower. | Adjust content width/text metrics and row spacing while keeping the explanation readable. Recheck Selected Channels. | `live/pages.rs`, `live/settings.rs` |
| UI-12 | Medium | Shared settings forms | Text appears somewhat heavier/wider in several Rust widgets even after selecting the same resolved family and grayscale mode. | Compare family, actual weight, point/pixel conversion, line height and rasterization separately. Do not globally reduce weight or change OS defaults just to fit one screenshot. Exact edge pixels may differ between Qt and GPUI. | `fonts.rs`, shared widget builders |
| UI-13 | Low | Channel picker, `channel`, `channel-dgg` | Rust's OK/Cancel buttons omit the icons visible in C++ Fusion. Tab widths, bottom margin and DGG paragraph baseline differ slightly. | Match same-OS button/icon/layout details without changing channel selection behaviour. C++ Multi versus Rust disabled Multi is excluded. | `live/change_channel.rs`, `live/popup.rs` |
| UI-14 | Low | Accounts, `accounts` | Empty account panel starts slightly lower and ends slightly higher in Rust. | Match container margins; populated rows/account status still need separate comparison. Do not add a real account for the visual test. | `live/pages.rs`, account components |
| UI-15 | Low | External Tools, `external` | Remaining form-column/button widths and a few baselines differ. | Recheck at equal client width after shared geometry fixes; keep full labels and the restored explanatory paragraph. Scroll to uploader/spelling sections before calling this page matched. | `live/pages.rs` |
| UI-16 | Low | About, `about` | Logo is smaller/placed differently; group indentation, path wrapping and vertical spacing differ. | Match visual hierarchy and logo dimensions where desired. Rust's name/build/OS/dependency information must remain truthful; do not copy the C++ version or Qt dependency list. | `live/pages.rs`, About content |
| UI-17 | Medium | Main DGG view, `default-dgg-chat` | Pinned-message wrapping now agrees, but the captured banner height/baselines differ by several pixels. | Compare DggPinnedBanner margins, header/footer line heights and message view height with the same message. Do not tune against independently changing live chat rows. | `live.rs` banner helpers, `channel_view.rs` |
| UI-18 | Low | Multiple settings pages | Checkbox/radio rendering, dropdown arrows, button gradients and focus/disabled styling are close approximations rather than exact Fusion widgets. | Use a shared control-state sheet per OS: normal, hover, pressed, focused, disabled, checked and indeterminate where applicable. Fix common primitives before per-page offsets. | `live/settings.rs`, `live/change_channel.rs`, `input.rs` |
| UI-19 | Low | Linux Browser Integration explanation, `general-browser` | C++ includes the additional sentence about `$XDG_CONFIG_HOME` and `$XDG_DATA_HOME` in the manifest path; Rust's captured explanation omits it. | Restore the Linux-specific guidance if that expansion is supported; otherwise describe the actual supported syntax. Do not imply functionality based on copied text, and do not add this Linux-only sentence to every OS. | `live/general_rows.rs`; C++ `settingspages/GeneralPage.cpp` |

## Keep: readable Rust layouts and legitimate differences

| Surface | Keep / do not treat as a regression |
| --- | --- |
| General forms | C++ currently overflows horizontally and clips parts of dropdowns and long descriptions at this size. Rust's fitting/wrapping layout is preferred. Do not reproduce that clipping. |
| Streamer Mode, Link Previews, Browser Integration | Rust fits/wraps explanatory text that C++ cuts off horizontally. Preserve that improvement while matching surrounding spacing. |
| Other labels | If Rust already fits a label C++ clips, keep the readable Rust result. This is not permission to leave Rust-only clipping such as UI-01/02/03. |
| Factory fonts | Keep Segoe UI 10 / Helvetica Neue 16 / Arial 11 according to OS. A missing Arial face may resolve to another installed family without changing the saved setting. |
| Live chat | Different arrivals, scrolling position, emote animation frame and network loading are not visual defects without a synchronized message fixture. |
| Build/profile text | Different names, versions, filesystem paths, log/cache usage and truthful dependency information are expected. |
| Highlights tip | C++ selects from a tip list; different selected advice is not by itself a missing feature. |

## Corrections already made locally; retain and recheck

These changes are not all on the main branch. Retest them after any rebase/merge.

| ID | Correction | Current evidence / limitation |
| --- | --- | --- |
| FIX-01 | Empty split prompt uses C++ ChatMedium settings instead of inheriting the smaller UI font | Rendered factory window; test doubles chat size without changing tab height |
| FIX-02 | Chat, custom UI and QWidget-style control fonts are selected separately | Source comparison and Linux settings captures; Windows/macOS rendering still unverified |
| FIX-03 | Shorter Linux control heights and first-section padding | General and External Tools captures; not a universal OS measurement |
| FIX-04 | Restore Custom Player's missing explanation and Logging punctuation | Source and rendered text checked |
| FIX-05 | New main window requests 600 × 500 times application scale, preserving saved geometry | Factory captures and scale/saved-geometry regression test |
| FIX-06 | Resolve absent Arial through the Linux system's font configuration | WSL fontconfig returns Nimbus Sans; saved Arial/11 defaults retained. Fixed-order database fallback only if the query tool is unavailable |
| FIX-07 | Follow configured grayscale versus LCD text rendering on Unix | Grayscale captures remove the observed coloured text fringes; Windows/macOS mode unchanged |
| FIX-08 | Linux channel picker height/row spacing and focused input outline | Twitch/DGG captures; outline visible with Channel selected and input focused |
| FIX-09 | Streamlink label column no longer overlaps its input | External Tools capture; native controls on other OSes unverified |
| FIX-10 | Pinned/banner messages reserve no space for a hidden scrollbar and do not intercept that edge as scrollbar input | C++ MessageView full-width layout; rebuilt banner wraps at the same words; regression test |

Latest local validation: formatting, Clippy for all app-ui targets, 229 app-ui tests,
five completion checks and the memory-fault minidump check pass; one test ignored.
Release build succeeds in WSL2.
These checks do not establish visual parity on an unrendered OS.

## Accepted deviations: not tasks in this backlog

The full authority is [DEVIATIONS.md](DEVIATIONS.md), not this summary. Relevant
examples include disabled Multi-channel selection, font-selection UI, unsupported
Lua plugins, restore-backup dialog structure, one-level command menus, some
non-Windows menu/tooltip placement, shared emote-tab scrolling, badge names without
pictures, row movement by buttons, Kick login's explicit buttons, overlay shadow
and Wayland click-through limitations, overlay controls not fully exposed, and
single-combination hotkey capture. Sound backend and notification implementation
differences are also documented. Do not silently turn these back into parity bugs.

## Remaining screen-by-screen comparison checklist

This section is a coverage plan. An unchecked item means **not yet verified**, not
that the feature is absent or broken. Run the same checklist on each OS.
The companion [C++ source checklist](UI_SOURCE_CHECKLIST.md) inventories every
widget implementation file, including shared controls and less frequently opened
windows. It keeps unreviewed components visible rather than implying that 13
settings captures cover the whole application.

| Area | States to compare | C++ reference | Rust starting point |
| --- | --- | --- | --- |
| Main window | Empty/default, populated, maximized, restored, saved layout, narrow/wide; titlebar and minimum size | `widgets/Window`, `BaseWindow`, `BaseWidget` | `live.rs`, `live/geometry.rs`, `live/surfaces.rs` |
| Tabs | Top/bottom/left/right, wrapped, scrolling, selected/unread/mention, close/plus buttons, drag and menus | `Notebook`, `helper/NotebookTab`, `MicroNotebook` | `tabs.rs`, `live/panes.rs`, menus |
| Splits | Horizontal/vertical splits, dividers, selected border, resize handles, empty page, drag overlay | `splits/Split*`, `DraggedSplit`, `SplitOverlay` | `live/splits.rs`, `live/panes.rs` |
| Headers | Twitch/Kick/DGG, offline/live, header tooltip, mode badges, chatter button and menu | `splits/SplitHeader` | `live/chrome.rs`, platform-specific live modules |
| Messages | Shared fixed fixture: timestamps, badges, username weights, links, wrapping, ASCII art, reply context, highlights, deleted/history messages, selection | `helper/ChannelView`, `messages/layouts/*` | `channel_view.rs`, chat-layout, fonts |
| Images/emotes | Same loaded assets at same scale/frame, zero-width layers, animated effects, emoji, tooltips, thumbnail size | message elements/layout, `TooltipWidget` | image pipeline, channel view, tooltip |
| Chat input | Empty/disabled, multiline, counters, reply mode, completion, spelling, caret, selection, IME and context menu | `splits/SplitInput`, completion widgets | `input.rs`, `live/complete.rs`, replies |
| Banners | DGG pin/poll, Twitch pin, Kick prediction; expanded/collapsed, long content, progress/countdown | `DggPinnedBanner`, `DggPollBanner`, `PinnedMessageWidget`, `KickPredictionWidget`, `SplitBanner` | banner helpers, `live/twitch_pin.rs`, `live/kick_prediction.rs` |
| All settings | Each page and subsection, every inner tab, populated lists, scrolled end, search matches/no matches, reset/cancel/save | `settingspages/*`, `dialogs/SettingsDialog` | `live/settings.rs`, pages, tables, highlights |
| General extra rows | Scroll beyond initial Advanced capture; badges, overlay and all lower settings; test long labels/tooltips | `settingspages/GeneralPage` | `live/general_rows.rs` |
| Accounts/login | All service tabs, empty/populated account menus, selected/expired/error states; never enter credentials for captures | account widgets, `dialogs/LoginDialog`, login pages | `live/account_menu.rs`, login/account modules |
| Channel chooser | All service pages, each Twitch special channel, errors, keyboard focus, OK/Cancel | `dialogs/SelectChannelDialog` | `live/change_channel.rs` |
| Editors | Nicknames/commands/ignores, highlight configuration, hotkey editor, filter editor/selector, badge picker, font/colour pickers | `dialogs/*`, `controllers/highlights/ConfigureDialog`, `helper/*Dialog` | `live/editors.rs`, filters, highlights, dialogs |
| User cards | Each service, long names, avatar/loading/error states, notes, mod controls, follow/block states where supported | `dialogs/UserInfoPopup` | `live/card.rs`, Kick card, moderation |
| Search and switcher | Search text/results/empty state, history search, quick switcher, keyboard selection | `helper/SearchPopup`, `dialogs/QuickSwitcher*` | `live/history_search.rs`, switcher |
| Emote chooser/lists | All tabs, empty/loading/populated lists, search and resizing, avatars, viewer/followed lists | `dialogs/EmotePopup`, chatter/viewer/followed widgets | `live/lists.rs`, followed, emote popup |
| Menus/tooltips | Main/tab/split/message/link/emote menus, shortcuts, checked/disabled actions, submenus, edge placement | menu builders, `TooltipWidget` | `live/menus.rs`, tooltip |
| Overlays/extra windows | Open/close, drag/resize, scale, transparency, click-through, pinning, shadows, additional chat windows | `OverlayWindow`, `OverlayInteraction`, popup/embed windows | `live/overlay.rs`, topmost, surfaces |
| Recovery/update dialogs | Welcome, restore, crash, update, confirmation, Streamlink quality/error; short and long text | `dialogs/*`, update widgets | restore/crash/update/Streamlink/confirm modules |
| Theme/scale/accessibility | Dark/light/system theme, 100/125/150/200%, large font, keyboard-only focus and contrast | theme/scale/widget source | appearance, theme, fonts, shared controls |

## OS verification matrix

| Platform | Evidence now | Required before declaring parity |
| --- | --- | --- |
| Linux X11 | WSL2 captures of the surfaces listed above | Resolve open findings; finish unchecked surfaces, fixed-message fixtures and scale/theme states; capture on a representative desktop/font setup |
| Linux Wayland | No native Wayland captures in this pass | Repeat native captures for decorations, scale, popup placement, input and overlays; Xvfb is X11, not Wayland evidence |
| Windows 10 | Source rules only in this pass | Capture C++ and Rust on Windows 10; check border/maximized geometry, Segoe UI defaults, DPI, focus/menu/notification states |
| Windows 11 | Source rules only in this pass | Separate Windows 11 frame/border check; normal/maximized, taskbar edge and mixed-DPI states; do not copy Linux control constants |
| macOS | Source rules only in this pass | Native C++/Rust captures with Helvetica Neue default, Retina scaling, titlebar/traffic lights, Command shortcuts, popup/topmost/Spaces behaviour |
| FreeBSD | Source fall-through and existing cfg branches only | Native captures with actual installed fonts, window manager/backend and notification/build features. Do not mark verified because Linux passes |

Windows desktop control is not authorized for this task. Future Windows/macOS/
FreeBSD evidence can be supplied by captures from those systems; WSL2 cannot prove
their native rendering.

## Reproducible comparison and completion gate

1. Record C++/Rust commit, Qt version, OS build, backend, monitor scale, application
   scale, theme, locale, installed/resolved fonts and client dimensions.
2. Start separate factory test profiles. Do not modify the owner's installed
   profile. Use default text/settings for the baseline; mark nondefault tests.
3. Capture the same state at equal **client** dimensions. Decorations are compared
   separately. Use identical fixed messages for line/row/emote comparisons.
4. Capture normal/hover/focus/disabled/error states. Check long labels, wider fonts,
   scaling, horizontal/vertical overflow and keyboard navigation.
5. Record each finding with OS, evidence pair, expected C++ behaviour, Rust
   difference, source location and an acceptance check. Exclude accepted deviations
   and keep-readable exceptions. Never infer “missing” from merely being offscreen.
6. Fix shared primitives before per-screen offsets. Recheck all their users on each
   affected OS and keep saved layouts/settings compatible.
7. For each matrix row, retain before/after screenshots and applicable interaction
   tests. Close findings only after rendered verification. Build/test success alone
   is insufficient. Report unavailable platforms as unverified.

Recommended order: UI-01/02/03 readability, shared tabbed-panel/control geometry,
General navigation and column proportions, main chat/banner fixtures, remaining
dialogs/menus/overlays, then native platform confirmation. Preserve Rust's readable
layouts throughout.

## Implementation log on the local branch

- `f04fc2e` saves the previously uncommitted fixes and the three comparison documents.
- Unix font lookup now resolves and caches every requested family, including fonts
  carried over from another OS, without rewriting the saved font name. If the
  fontconfig query is unavailable, installed-font lookup remains available and the
  text-rendering mode keeps the platform recommendation rather than forcing gray.
  The Debian package requires the `fontconfig` command tools; the AppImage includes
  `fc-match`. Package scripts have syntax validation; the resulting packages still
  require runtime verification. The Flatpak runtime also needs a native check.
- The font changes pass WSL2 app-ui Clippy and four font tests, including missing
  family substitution and unavailable smoothing-query behaviour. Windows/macOS
  font selection remains unchanged.
- UI-01, UI-02 and UI-03: table columns now measure the actual control font and
  retain one line for each explicit header line. Data rows use the same widths.
  Linux release captures `rust-nicknames-updated.png`, `rust-ignores-updated.png`
  and `rust-commands-updated.png` show complete labels. A rendered regression test
  checks that label bounds stay inside their cells. Formatting and app-ui Clippy
  pass; 228 app-ui tests and five additional checks pass, with one ignored test.
  Native Windows/macOS/FreeBSD confirmation remains pending.
- UI-04 and UI-07: General navigation now measures the stylesheet's explicit
  Segoe UI Light substitute, fits its longest label and retains Qt's extra gap
  before Beta. Hotkeys' first column sizes to its row/category contents, and its
  row/category fonts follow HotkeyModel. The earlier suggestion of a spanning
  category cell was corrected after reading the C++ source. The WSL2 captures
  `rust-general-updated.png` and `rust-hotkeys-updated.png` track this work.
  Remaining form alignment and toolbar/header baselines are still open.
- Settings fonts follow `settings.qss` instead of assuming every widget inherits
  the OS's native family. Windows explicitly requests Segoe UI; Unix resolves that
  request through fontconfig. The existing macOS system-font fallback remains
  until a native missing-Segoe reference is available. This is not a claim that
  UI-12 or all platform font matching is complete.
- UI-05/06/08/09/10/11 shared spacing: Unix settings use the reference's 17-pixel
  text line and 24-pixel checkbox-row minimum, smaller Fusion inner tabs and
  six-pixel table-toolbar spacing. Wrapped checkbox labels can increase row height;
  do not reintroduce C++'s clipped-label behaviour. Per-page details such as
  Notifications' extra wrapped sentence and remaining Logs spacing are not claimed
  closed by the common adjustment.
- UI-08 colour/sound investigation: the frozen C++ `FirstMessageHighlight.hpp`
  specifies `(72, 127, 63, 60)`, matching Rust. C++ `controllers/highlights/Model.cpp`
  also uses the same music-note/mute resources selected by Rust. The captured
  reference executable shows different swatches for some default rows even though
  both anonymous profiles serialize only their built-in IDs. Keep the source-matched
  values until the reference executable/source agreement is established; do not
  change highlight behaviour merely to match an unexplained screenshot difference.
- UI-05, UI-06, UI-07, UI-09, UI-10, UI-11, UI-14 and UI-15, second pass on Linux: a
  checkbox row is 23 pixels high, or 25 with an info icon, as Fusion lays them out. Table
  headings, Hotkeys, Filters, Logs, Notifications and External Tools follow the measured
  positions, and the Notifications sentence fits on one line. Rows compared at 931 × 600
  are now within about two pixels of the C++ captures. The Accounts list fills the page
  when the window grows; that part applies to every OS.
- UI-13: OK and Cancel have icons on Unix, where Qt's platform themes ask for them. They are
  drawn for this port, not copied from Qt. The dialog's tabs use the theme's tab colours and
  the tab font on every OS, like the notebook in C++. Multi stays greyed.
- UI-16: the logo has its C++ size (500 × 104), the page scrolls with its own scrollbar,
  link lines have the C++ spacing, and the missing "Attributions..." and "People" groups are
  there, the latter read from `resources/contributors.txt` ("People" was removed again on 2026-12-31;
  see `DEVIATIONS.md`). The version, settings path and
  open source text describe the Rust application, not the C++ one.
- UI-17: part of the difference comes from the reference's substitute font. Qt sizes a line
  of Nimbus Sans by the font's Windows metrics (about 20.6 pixels at 11 pt), GPUI by its
  `hhea` table (15 pixels). Both give the same height for Liberation Sans and DejaVu Sans.
  Compare again with one of those before changing message heights.
- UI-19 stays open on purpose: the native messaging manifest is not written yet (WP-503), so
  the sentence about `$XDG_CONFIG_HOME` would describe something that does not work.
- The second pass was captured on Ubuntu under Xvfb, at scale 1, with the same substitute
  fonts as the reference. The new sizes are limited to Linux and FreeBSD, except for the
  About page and the dialog's tab look, which are the same everywhere in C++. Windows,
  macOS, FreeBSD and Wayland are still unverified.
- Window positions follow the C++ source on every OS. The main window and popup chat windows open
  where they last were. The emote menu always opens in the middle of the main window, as the
  settings do, unlike C++ (see DEVIATIONS.md). A user card opens at the pointer, a third of its width and a fifth of
  its height up and left (`/usercard` puts it right at the pointer), and a new card opens
  there again. Reply threads open near the pointer and the chatter list over its split. Other
  dialogs open in the middle of the window they were asked for in, which can be a popup chat
  window. Windows past an edge are moved back by the rules of `util/WidgetHelpers.cpp`, on the
  display of the window they belong to. C++ on Windows instead moves some (Settings, search, the
  highlight window, the quick switcher and user cards) to the pointer's monitor when the pointer is
  on another one. At Cyclone's request Rust keeps dialogs on their window's monitor; user cards
  still open at the pointer.
- On X11 the window manager is now told where a window goes, which GPUI doesn't do, and which
  window a dialog belongs to. Checked with openbox under Xvfb, including a restart. Wayland
  leaves both to the desktop. Windows and macOS have the unit tests only.
- From the C++ source: the search window is 400 wide, its box says "Type to search" and it and
  the emote and settings search boxes have a clear button once they hold text. The emote menu,
  DGG Embeds and Followed Channels open larger at a larger zoom. The quick switcher is 500 by
  300 in the middle of the window, with the C++ icons, 32-pixel rows and bold text; it is still
  drawn inside the chat window, where C++ has a window of its own.
- After captures of the other C++ dialogs: title bars stay on the screen, the emote menu is 500
  high outside Windows, dialogs use the palette grey, OK and Cancel have icons on Unix, menu
  rows are 22 pixels there, buttons have the Fusion hover and pressed shades, a focused line
  edit has a blue line, and Select filters, Rename Tab and Channel Filter Creator have the C++
  sizes. A held checkbox darkens, the filter creator has the indents of the C++ layouts, and the
  highlight window's colour button and sound list fill their row. Still open: keyboard focus on
  buttons, checkboxes and dropdowns, menu width and font, colour picker spacing, Pick Font's
  families and weights, and the grey square behind the user card picture.
