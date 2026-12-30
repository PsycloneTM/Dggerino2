# Windows UI differences and work order

This is the Windows work register. Document the baseline first, then update each
row as it is fixed and checked. It is not a claim that uninspected screens match.
Use it with [UI_PARITY_UPDATES.md](UI_PARITY_UPDATES.md) and the full
[UI_SOURCE_CHECKLIST.md](UI_SOURCE_CHECKLIST.md).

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
| WIN-01 | Confirmed | Tab stays in the Rust Settings search field. Buttons, checkboxes and dropdowns lack the expected focus indication. | Add a usable Tab/Shift+Tab sequence, skip disabled controls, show the appropriate keyboard focus treatment and support keyboard activation. Test navigation and activation, not just a border. |
| WIN-02 | Earlier finding | Colour picker size/spacing differs. Its current local window-control patch also needs checking. | Capture both pickers at the same colour, compare preview/gradient/sliders/fields/default swatches/button rows, then adjust shared layout. Preserve colour values and Cancel behaviour. |
| WIN-03 | Confirmed | Pick Font's family lists differ. Around Segoe UI, Rust offers entries such as SF Sports Night while C++ offers ROG Fonts, Roman and Script in the corresponding neighbourhood. See the font captures below. | Compare native family enumeration, aliases/private/vertical/raster font handling and sort order. Match the native Windows family list rather than hard-coding the visible example names. |
| WIN-04 | Needs more cases | The old list says weights differ, but **Segoe UI already shows the same 300, 350, 400, 600, 700 and 900 weights in both Windows captures**. | Check additional families, including variable fonts, before changing the weight list. Preserve correct per-family weights; do not replace them with a fixed list. |
| WIN-05 | Earlier finding | Split menu was measured as 12 pixels narrower in Rust. | Recapture the same service/split/rights state and compare text, font, padding, shortcut columns and submenu placement. Size to the same content without clipping longer labels. |
| WIN-06 | Existing patch; native check pending | Highlight editor previously exposed only Close where C++ also has Minimize/Maximize. Pending changes update Windows window options; the colour picker is affected too. | Verify the actual titlebar controls and parent/topmost behaviour, and ensure other dialogs keep their intended controls. |
| WIN-07 | Confirmed | At the same Settings client size, Rust's General content scrollbar and right-side controls sit about 10 pixels left of C++'s. The right navigation is correspondingly wider. | Compare navigation width/margins and the available form width. Keep Rust's readable text and do not reproduce C++ overflow. |
| WIN-08 | Confirmed, small | Pick Font's list starts several pixels higher in Rust; preview and lower buttons are close. Overall window size already matches. | Compare the top row and list/preview spacing after family enumeration is corrected; avoid changing a matching overall size. |
| WIN-09 | Earlier finding | A grey square behind the user-card avatar remained in the broader comparison notes. | Confirm on Windows with the same avatar/loading state and theme. Do not treat unrelated live-account data as a rendering difference. |

### Font evidence before changes

| C++ | Rust |
| --- | --- |
| [Pick Font before](../../target/windows-ui-review/cpp-font-before.jpg) | [Pick Font before](../../target/windows-ui-review/rust-font-before.jpg) |

## Windows checks still outstanding

These are coverage gaps, not claims of missing functionality.

- Emote menu opens in the Settings position on the main monitor, including after
  moving the main window or opening from a popup chat window.
- Settings remains over its main window when the pointer is on a different monitor.
  Test without touching or closing any unrelated other-monitor window.
- Colour picker, Pick Font and hotkey editor: opening, focus, default state,
  selection, Apply/OK/Cancel, sizing and titlebar controls.
- Highlight editor: all builtin/user-defined forms and outcome-row layout, including
  the existing uncommitted label-column changes.
- User card and chatter list placement. Their pointer/split-relative rules are
  distinct from the intentional centred-Settings rule.
- Chat line height with identical installed fonts, scale, messages and loaded
  emotes. Do not tune heights against different live messages or a substitute-font
  mismatch. Nimbus Sans metric differences are already recorded in the broader plan.
- Split/menu hover, disabled, checked, submenu and keyboard states.
- Primary-monitor screen edges, saved geometry, normal/maximized windows and Windows
  DPI. Current captures at one scale do not prove every DPI or Windows version.

macOS, FreeBSD and Wayland remain in the broader plan; they are not validated by
this Windows work.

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
