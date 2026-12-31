# Windows UI differences and work order

This compares the portable C++ Chatterino DGG build with the Rust build on
Windows. The table below records observed differences, fixes, intentional
departures, and checks still needed. It does not imply that uninspected screens
match.
Use it with [UI_PARITY_UPDATES.md](UI_PARITY_UPDATES.md) and the full
[UI_SOURCE_CHECKLIST.md](UI_SOURCE_CHECKLIST.md).

**Current result:** All 13 initial Settings pages were photographed in both
builds. The documented Windows fixes cover controls, pickers, menus, cards,
highlight forms, and chatter-list placement. WIN-04 (variable font weights),
the badge image in WIN-10, some keyboard-only controls in WIN-01, and the
coverage gaps listed below remain open. See the
[paired picture gallery](../../target/windows-ui-review/index.html) for the
captured baseline and follow-up views. Pictures under `target/` are local build
artifacts and are not stored in Git.

## Comparison setup

- Local branch: `fix/ui-cpp-parity`, checkout `worktrees/ui-parity`.
- Starting commit for this pass: `7322ee0`, plus existing uncommitted dialog,
  highlight-editor and window-control changes. Preserve those edits.
- Reference: **Chatterino DGG Nightly 2.5.6**, not Chatterino 7TV. The portable
  reference executable's SHA-256 is
  `BBAC5F536F59A785389431A265183C8A3BFAF9C8711BDF1BC610C59808EF6899`.
- Rust: a fresh Windows debug build from this checkout, copied to its own portable
  folder as `UiParityRust.exe`. Debug/version naming is not a UI defect.
- Both copies have a `modes` file containing `portable`, separate empty settings
  and anonymous profiles. Chat font starts at the Windows default Segoe UI, 10 pt.
  Neither the installed applications nor their profiles are the test copies.
- Only the primary 2560 × 1440 monitor is used. Do not close, move or resize other
  monitor windows. Only operate on positively identified test windows.
- Settings captures have matching 915 × 600 client areas (917 × 632 including the
  Windows frame). Pick Font captures have matching 450 × 450 client areas.
- Evidence files are in `target/windows-ui-review/` in this checkout. Save only
  the owned dialog image, not the parent capture containing occluded desktop content.

## Keep these intentional differences

1. **Settings stays centred over the main window**, even when the pointer is on
   another monitor. Do not copy C++'s pointer-monitor relocation. The owner
   reconfirmed this preference for the Windows pass.
2. The emote menu opens like Settings instead of restoring its last screen position.
3. Keep readable Rust wrapping/layouts where C++ clips text. Fix Rust-only clipping.
4. Respect all existing [DEVIATIONS.md](DEVIATIONS.md) entries. Different product
   names, build information and profile paths are not missing UI features.
5. Do not copy C++'s checked startup-registration state into Rust or alter the
   owner's registry. Each application keeps its own existing registration value.

## Differences to work through

“Confirmed” means observed in this Windows pass. “Earlier finding” comes from the
existing missing-items document and still needs a current Windows capture.
Existing code is not treated as fixed until tested and rendered.

| ID | Status | Difference and evidence | Required update / check |
| --- | --- | --- | --- |
| WIN-01 | Fixed and tested for the listed controls | Highlight editor checkboxes and colour button, colour swatches, the three Pick Font lists, spin boxes (arrow keys) and hotkey shortcut boxes (Tab leaves them) now work from the keyboard. Commit `7b6c7c0`; tests `pickers_can_be_used_by_keyboard`, `tab_leaves_the_shortcut_box`. | The colour square and sliders remain mouse only. The highlight form's right-click setting menus have no keyboard route. No native focus pictures for the new controls. |
| WIN-02 | Fixed and captured | Preset rows, Selected swatch and footer buttons are within about 2 px of the C++ picture. Windows dialog buttons are now 80 by 26. Commit `811a00d`; `rust-colour-spacing.png`. | Recent-colour order comes from a C++ QSet and is not a target. |
| WIN-03 | Accepted by the owner | Roman and Script are vector `.fon` fonts that DirectWrite, which GPUI draws with, cannot use. Ordering was fixed earlier. | Nothing. Recorded in [DEVIATIONS.md](DEVIATIONS.md). |
| WIN-04 | Weights fixed and captured; family names differ | A variable font offered only weight 400. Bahnschrift now offers 300, 350, 400, 600 and 700 as C++ does, and the preview follows the choice. | C++ also lists each width and weight as a family of its own ("Bahnschrift Condensed"); Rust lists one "Bahnschrift", and shows a scrollbar on a list that does not scroll. Cascadia and Segoe UI Variable not captured. |
| WIN-05 | Fixed and captured | On Windows both menus are already 253 px wide, so the old 12 px finding (a Linux capture) does not apply. The difference was the shortcuts: C++ starts them in one column. Commit `6443d1c`; `cpp-split-menu-win.png`, `rust-split-menu-win.png`. | Submenu placement and hover states not compared. |
| WIN-06 | Existing patch verified in Windows captures | Highlight editor and colour picker now show Minimize/Maximize/Close like C++. Current dialog captures verify the pending window-options changes. | Retain the patch, test parent/topmost behaviour and ensure other dialogs keep their intended controls. |
| WIN-07 | Fixed and captured on Windows | The Windows navigation width no longer reserves ten extra pixels. At equal client size, the right-side controls and scrollbar line up with the reference. | Preserve the existing Unix allocation and readable labels. Other DPI values remain unverified. |
| WIN-08 | Fixed and captured | List, preview and buttons are within about 2 px of C++. Pick Font also no longer focuses its search box, matching C++. Commit `811a00d`; `rust-font-spacing.png`. | None found at this scale. |
| WIN-09 | Not reproduced on Windows | Anonymous destiny.gg cards show the default avatar with no grey square in either app. The capture found a different bug: the Rust card was 38 px too tall, because Windows dropped the fitted size before the window was shown. Fixed in `80aaa13`; content is now 418 by 492 as in C++. | Cards with a custom or animated avatar were not captured. Reply-thread windows fit their size the same way and have not been checked. |
| WIN-10 | Fixed and captured for all four user kinds | Message, User, Badge and Filter forms match within a few pixels, with no focus ring on Name. The Badge list now fills its row (`07fd47e`) and the Add menu has the native size (`50df1dd`). | The C++ badge list shows the badge picture beside its name; Rust has no badge images to show. Other built-in rows were not captured again. |
| WIN-11 | Fixed and captured | Selection hotkeys now offer No and Yes with No first, as `ActionNames.hpp` has them (Rust had With and Without selection, the wrong default). Long argument labels stay on one line and widen the window. Commit `b64e738`; `cpp-hotkey-long-label.png`, `rust-hotkey-long-label.png`. | Only the Split input box actions were stepped through. |
| WIN-12 | Fixed, position checked | The chatter list opened 18 px higher than the C++ one, over the split header. Its frame now starts under the header (`cd01074`). | Popup chat windows, screen edges and other DPI not checked. |
| WIN-13 | Fixed | The Rust app had a "Connecting... / Disconnected" bar with a Reconnect link above the chat, which C++ does not have. | Removed. The chat lines, the split menu's Reconnect and Ctrl+F5 are as before. |
| WIN-14 | Fixed, real pointer not checked | The stream preview, button highlights and tooltips stayed, or came back with the next message, after the pointer jumped out of the window. | GPUI no longer counts anything as hovered once the pointer has left (`2a49e14`), and a click also asks Windows to report the leaving (`805108d`). Test `leaving_the_window_ends_every_hover`; scripted captures before and after. |
| WIN-15 | Fixed and captured | After a popup such as the viewer list closed, the emote menu could stay empty ("no subscription emotes available"): the tasks that bring the window its updates had stopped for good. | Fixed in `44c18a4`; test `a_closed_window_does_not_end_the_tasks_of_a_view`. |
| WIN-16 | Fixed and captured | The emote menu's search box was 2 px higher than in C++, which moved its tabs and groups down. Both have a title bar; a report that Rust had none came from a capture of the inside of the window only. | Rows now match. |
| WIN-17 | Fixed and captured | Chatter list scrollbar: same width as C++, but Rust filled the track and the handle where C++ draws only raised edges. | Matched in the dark theme; the light theme was not compared. |
| WIN-18 | Fixed and captured | Settings search drew no blue outline when clicked. | None found. |
| WIN-19 | Fixed, not captured | The input menu greyed out Paste for a copied picture with the image uploader off; C++ offers it. | The menu was not captured with a picture on the clipboard. |
| WIN-20 | Fixed and captured | The line between splits used the wrong theme colour, the input box was 2 px wider, and every split header had a "+". C++ draws `tabs.dividerLine` and has "+" on the top-right split only. Dark, Black, Light, White and System otherwise matched on destiny.gg and Twitch, as did a switch from Dark to Light while running. | The "+" fix first had no effect on screen (the header is built after all splits are placed); fixed again 2026-12-30 and captured. Custom themes and other live switches are not checked. |
| WIN-21 | Fixed, tested | A tooltip already counting down appeared after the pointer had left the window. | None found. |
| WIN-22 | Built, partly captured | Multi (combined channels) was missing. Merged messages, the platform badges, title and input hint were captured with three live chats. | The dialog tab, Set Context menu, replies and moderation from a combined split are not checked on screen. With destiny.gg typed into and not logged in, early captures showed the hint without "in destiny.gg"; a test of the same setup passes. |
| WIN-23 | Fixed and captured | 7TV name paints were drawn for Twitch names only; C++ draws Kick paints too. | None found. |
| WIN-24 | No code difference found | The name in a channel-point redemption line was green in C++ and grey in Rust (one live example). Both paint any user link, so the 7TV paint had probably not arrived yet. | Look again if seen. |
| WIN-25 | Fixed, tested | With emote scale 2, Rust wrapped a large emote where C++ did not: it left 16 px for the scrollbar, C++ leaves 8. | None found. |
| WIN-26 | Fixed and captured | Multi: the input menu lacked the line under Set Context, its choices used boxes instead of a dot, and the dialog tab lacked the report link and the list box. | Replies and moderation from a combined split need a login and are not checked. |
| WIN-27 | Fixed, tested | With emote images off, the pinned banner still drew pictures; SEND was blue instead of the text colour. | None found. |
| WIN-28 | Fixed, not captured | Kick split headers read "name (Kick)"; C++ shows the name alone. | Capture. |
| WIN-29 | Open | Kick splits start empty; C++ loads the channel's recent messages (`privateChannelHistory`). | Port with WP-501. |
| WIN-30 | Open | Kick has no reply button, reply sending or reply threads. | Port with WP-501. |
| WIN-31 | Open, listed in DEVIATIONS | Kick channel 7TV emotes show as words. | WP-501. |
| WIN-32 | Open | C++ shows a moderation-mode button in the Kick header; Rust shows none (seen not logged in). | Check `hasModRights` and the button. |

### Font evidence before changes

| C++ | Rust |
| --- | --- |
| [Pick Font before](../../target/windows-ui-review/cpp-font-before.jpg) | [Pick Font before](../../target/windows-ui-review/rust-font-before.jpg) |

## Windows checks still outstanding

These are coverage gaps, not claims of missing functionality.

- Chat line height: checked. With the same live destiny.gg messages, Segoe UI and
  emotes, every line sits at the same height in both (`cpp-chat-lines.png`,
  `rust-chat-lines.png`).
- Emote menu: checked from the main window, where it opens over the middle of it
  as intended. Not checked after moving the main window or from a popup chat window.
- Chatter list: the title bar's disabled button may differ. Not compared with
  both windows focused.
- User card placement with the pointer near a screen edge; reply-thread window size.
- Settings stays over its main window with the pointer on another monitor.
- Split/menu hover, checked and submenu states.
- Saved geometry, maximized windows and Windows DPI other than 100%.

macOS, FreeBSD and Wayland remain in the broader plan; they are not validated by
this Windows work.

## Batched Settings-page review

All 13 initial pages were captured in both portable builds. The local
[26-picture gallery](../../target/windows-ui-review/index.html) retains the
unscaled originals. Five `contact-*.jpg` sheets make the whole pass easy to scan.
The reference About page confirms commit `5efc6db23`, Qt 6.12.0 and Windows 11
26H2 (kernel 10.0.26300). This Windows binary has a different Qt version from the
Linux reference in the earlier report.

| Page | Differences / disposition from this pass |
| --- | --- |
| General | WIN-01 keyboard navigation; WIN-07 content/navigation proportions. Keep each application's actual startup-registration state. |
| Accounts | Empty-list layout is close. Populated rows and account-state indicators are not covered by an anonymous baseline; do not add a real account for this test. |
| Nicknames | Rust's full checkbox-column labels are readable where C++ clips them. Keep Rust. Some column proportions remain different by design to fit the labels. |
| Commands | Keep Rust's readable “Show In Message Menu” heading. Toolbar and initial table layout are close; populated editor states remain a separate check. |
| Highlights | This Windows reference and Rust have matching built-in swatches. The earlier Linux source/binary discrepancy is not a Windows default-value bug. Tips vary randomly and are not a defect. Compare editor forms under WIN-06 and WIN-10. |
| Ignores | Keep Rust's readable headers where C++ truncates them. Small inner-tab/table offsets remain; the Users tab is not covered by this initial-page capture. |
| Filters | Initial content is close; lower-checkbox/table allocation differs slightly. Quick Add/editor and populated/error states still need checking. |
| Hotkeys | The content-sized first column is now close to C++; remaining toolbar/group baseline and font-raster differences are small. Native hotkey-editor validation is still open. |
| Moderation | Logs page is close after the shared spacing changes. Description wrap/path text and timestamp-selector width/baselines still vary slightly. Paths/usage are truthful data, not missing features. Other inner tabs are not covered here. |
| Live Notifications | Initial controls and text now largely fit like C++. Custom-sound button allocation and a few baselines differ slightly. Selected Channels and enabled/disabled states remain separate checks. |
| External Tools | Main Streamlink/player form is close. Small text/link/group-spacing differences remain. Scroll to uploader/spelling controls before marking the entire page matched. |
| Plugins | Missing Lua controls are an accepted deviation. Keep the honest unsupported-plugin explanation. |
| About | Logo size/hierarchy are close. Rust's shorter build/dependency information changes group heights; do not copy C++/Qt version or license claims into Rust. Lower groups require a scrolled check. |

These observations add coverage, not a blanket pass for all subpages, rows, hover,
focus, disabled states or dialogs. Preserve the readable-layout exceptions while
fixing the actionable differences above.

## Work order and verification record

1. Establish the baseline and preserve intentional differences in this document.
2. Fix keyboard navigation/focus, with behavioural tests and Windows rendering.
3. Compare and fix colour/font picker contents and layout.
4. Verify pending editor/window-control changes and menu sizing.
5. Check emote, card and chatter placement and matched-message line height.
6. Record each changed item with its local commit, test result and before/after
   evidence. Keep incomplete rows open. Do not push or merge as part of this task.

Baseline validation: the current uncommitted Windows source builds successfully;
app-ui library tests pass with 232 passed, no failures and one ignored. No keyboard
focus fix is included in that baseline result.

### First shared-control and layout batch

- Clippy passed with warnings denied; app-ui library tests: **233 passed, one ignored**.
  The Windows application also built successfully with the lockfile unchanged.
- The keyboard regression covers opening a dropdown, selecting with Down/Enter,
  changing a closed dropdown with Up, Escape dismissing its list, Tab leaving the
  list, and Space toggling a focused checkbox back to its original value.
- An eight-action native script captured Theme focus, opening its list, Down/Enter
  selecting Black, Up restoring Dark, reopening the list, Escape dismissing it,
  and Tab skipping the disabled controls to Zoom. The temporary profile ends at
  its original Dark theme. The script targets only the identified portable
  Settings window and stops if it leaves the primary monitor or loses focus.
- Updated native captures: `rust-general-after.jpg`, `rust-font-after.jpg`,
  `rust-colour-after.jpg` and `rust-hotkey-editor-after.jpg`. The gallery below
  includes these beside their C++ references. No real account was used.
- Keep WIN-03/04/05/08/09/10/11 and specialised-control coverage open. This batch
  does not claim the entire Windows UI is finished.

### Second batch

- fmt and clippy passed with warnings denied; app-ui library tests **235 passed,
  one ignored**; chat-rules tests passed. Not pushed or merged.
- Both portable copies were driven only with messages posted to their own windows
  and captured with `PrintWindow`. The mouse and keyboard were not used. The test
  processes were closed afterwards.

## General settings by platform (2026-12-30)

Side by side with destiny.gg, Twitch `hexy` and Kick `gemzar`, not logged in. "Seen" means the
same effect in both apps unless noted.

| Setting | destiny.gg | Twitch | Kick |
| --- | --- | --- | --- |
| Timestamp format; show timestamps off | seen | seen | seen |
| Bold and coloured usernames off (mentions only) | no visible change in either | no visible change | no visible change |
| Separate with lines, alternate background | seen | seen | seen |
| Reduce opacity of history | seen | seen | no history in Rust (WIN-29) |
| Reply button | not offered | seen | missing in Rust (WIN-30) |
| Send button | seen | seen | seen |
| Hide reply context | no replies | not told apart in these captures | not told apart |
| Vanity and subscription badges off | none seen | vanity seen | not seen |
| Emote images off | seen; banner fixed (WIN-27) | seen | not captured with gemzar in Rust |
| Emote size, hover size 2x, spacing | seen | seen | size seen; 7TV emotes are words in Rust (WIN-31) |
| Header title, uptime, viewers, game | seen for destiny.gg | offline | Rust shows them; C++ showed the name alone |
| Input box hidden when empty | seen | seen | seen |
| Last-message line | needs a window to lose focus; not checked | not checked | not checked |

This records what was on screen. It was not checked against the C++ source setting by setting.
