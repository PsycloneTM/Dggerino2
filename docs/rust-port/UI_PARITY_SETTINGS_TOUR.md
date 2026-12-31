# Windows UI parity tour with changed settings

## Interaction rerun

The updated tour adds emote, viewer button and tab hover, Settings description hover on the label and info icon, disabled theme hover, checkbox toggle and restore, and search focus. The existing click scenes cover menus, the picker and the close confirmation. Both portable copies used Compact tabs, Extend wrapped tabs on, and tab close buttons off at startup. Use `--pointer` to include real hover in future runs.

Results are in `target/ui-tour/interaction-states/20261230-201442-798607/`. See `control-details.png` for crops with C++ on the left.

- **Emote hover:** both buttons now highlight and neither shows an Emotes tooltip. Rust's highlight is slightly farther left in the capture. Both clicks open the picker. Its title bar and initial search focus still differ.
- **Destiny.gg Subs:** C++ lists Tier 5 and Patreon emotes while anonymous. Rust shows “no subscription emotes available” in this run. This is a picker parity issue. An earlier run showed those groups in both copies, so reproduce with a fixed emote manifest or a longer load window before attributing it to entitlement filtering.
- **Settings descriptions:** Rust shows the same text from the label and info icon. No C++ tooltip was visible in either capture, although its source attaches the description to both. Treat this as a timing or capture question. Rust's tooltip also remained visible in the capture immediately after unchecking the option.
- **Checkbox and disabled control:** both copies visibly unchecked and restored Extend wrapped tabs. The dark system theme selector looked disabled in both.
- **Search focus:** after the scripted click, C++ draws a blue focus outline around Settings search. The Rust capture has no visible outline. The scene checks the visual response to the click, without asserting keyboard input reached the field.
- **Viewer button and tab:** both show hover feedback. Compare small offsets and background differences separately from the changing chat content.

Checked afterwards: the Subs groups went missing because the window stopped taking updates after the viewer list closed (WIN-15, fixed). The picker does have a title bar: the tour captures only the inside of a window, and C++ draws its title bar inside (WIN-16).

Also rechecked: the tooltip is gone after ticking and unticking the box, and the search outline now shows (WIN-18). The colour square and sliders take no keys in C++ either, so that is not a difference.

## Earlier settings run

Compared C++ Chatterino DGG Nightly 2.5.6 and the Rust debug build in separate anonymous portable profiles. Both used Compact tabs, Extend wrapped tabs enabled, and Show tab close button disabled. All 25 regular scenes captured. A separate pointer scene checked the emote button under the same settings. The tour kept the main windows open between scenes with the same layout.

Screenshots are under `target/ui-tour/settings-variant/20261230-200316-328585/`. The hover screenshot detail is under `target/ui-tour/settings-hover/20261230-200710-804573/detail.png`, with C++ on the left.

| Area | What still differs |
| --- | --- |
| Emote button hover | C++ fills the button background and shows no tooltip in the two-second capture. Rust shows an “Emotes” tooltip above the button without the same visible fill. The idle icon and placement are close. |
| Emote picker after opening | C++ shows a title bar with window controls. Rust starts at an already focused search box with a blue outline, and the picker tabs and emote groups sit higher. |
| Input context menu | Paste appeared enabled in C++ and disabled in Rust. Recheck with a known clipboard value and matching input state before treating this as a behavior bug. |
| Chat and split header | The same messages can wrap at different points, and the header text and controls have slight alignment differences. Both copies showed the pinned DGG message in this run. |
| Settings sidebar and controls | Small typography, icon, spacing and border differences recur across pages. The General screenshot confirms the changed tab settings. Preserve centered Settings placement and readable headings. |
| Settings tables | Compare header sizing, row density and scrollbar styling in Commands, Highlights, Ignores, Filters and Hotkeys. Nicknames retains readable heading text. |
| Close confirmation and viewer list | The confirmation controls and viewer-list scrollbar have small styling differences. The captured menu entries and viewer list groups were otherwise broadly aligned. |

The anonymous Twitch tab uses lowercase `nymn`. The mixed-services scene is a visual comparison because the C++ fixture lacks the Kick tab. Live messages, service state and app version labels contribute to pixel differences. This run covered Windows only and did not test every combination of settings or hover state.
