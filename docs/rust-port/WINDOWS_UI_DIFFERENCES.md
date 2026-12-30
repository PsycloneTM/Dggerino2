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
| WIN-01 | Shared controls fixed and tested; specialised controls remain open | Settings now has Tab/Shift+Tab navigation and focus indications on shared buttons, checkboxes and dropdowns. Dropdowns support arrows, Home/End, Enter/Space and Escape. | Native pictures confirm Theme focus, opening with Space and skipping the disabled system-theme controls to Zoom. Automated tests additionally verify selection, Escape, activation and restoring a checkbox. Check specialised pickers/editor controls separately. |
| WIN-02 | Main spacing fixed; native before/after captured | Overall size was already correct. Windows content now uses separate inner and footer margins, and the Selected preview aligns with the bottom of the C++ content. | The new capture matches the gradient's horizontal start and the preview's vertical start; footer allocation is within roughly one pixel. Small preset-row baseline differences remain. Recent-colour order comes from a C++ QSet and is not a stable ordering target. |
| WIN-03 | Ordering fixed; legacy font coverage remains open | Names now sort without putting capital prefixes first. ROG Fonts appears in the expected neighbourhood; SF Sports Night was an ordering difference, not evidence of an extra family. Roman and Script are still absent in the Rust capture. | Investigate legacy Windows font support separately. A native GDI query finds these families but exposes only 400/700 for Segoe UI, so replacing the current weights with that query would regress the six correct Segoe UI weights. No such replacement was made. |
| WIN-04 | Needs more cases | The old list says weights differ, but **Segoe UI already shows the same 300, 350, 400, 600, 700 and 900 weights in both Windows captures**. | Check additional families, including variable fonts, before changing the weight list. Preserve correct per-family weights; do not replace them with a fixed list. |
| WIN-05 | Earlier finding | Split menu was measured as 12 pixels narrower in Rust. | Recapture the same service/split/rights state and compare text, font, padding, shortcut columns and submenu placement. Size to the same content without clipping longer labels. |
| WIN-06 | Existing patch verified in Windows captures | Highlight editor and colour picker now show Minimize/Maximize/Close like C++. Current dialog captures verify the pending window-options changes. | Retain the patch, test parent/topmost behaviour and ensure other dialogs keep their intended controls. |
| WIN-07 | Fixed and captured on Windows | The Windows navigation width no longer reserves ten extra pixels. At equal client size, the right-side controls and scrollbar line up with the reference. | Preserve the existing Unix allocation and readable labels. Other DPI values remain unverified. |
| WIN-08 | Confirmed, small | Pick Font's list starts several pixels higher in Rust; preview and lower buttons are close. Overall window size already matches. | Compare the top row and list/preview spacing after family enumeration is corrected; avoid changing a matching overall size. |
| WIN-09 | Earlier finding | A grey square behind the user-card avatar remained in the broader comparison notes. | Confirm on Windows with the same avatar/loading state and theme. Do not treat unrelated live-account data as a rendering difference. |
| WIN-10 | Confirmed in paired Windows captures and C++ source | The builtin First Message editor's “When highlight matches” group begins roughly 12 pixels lower in Rust. Rust also focuses Name on opening while C++ does not show an initial focus outline. C++ `ConfigureDialog.cpp` creates an editable `QLineEdit` for Name, so keep it editable. | Adjust the shared outcome layout only after checking a user-defined form; avoid shifting one form into a new mismatch. Compare `cpp-highlight-editor-before.jpg` and `rust-highlight-editor-current.jpg`. |
| WIN-11 | Fixed for the default form; argument forms remain open | The Windows hotkey-editor size matches C++ (415 × 400 client area). The field column now starts at the C++ position in a fresh portable capture. | Check action-specific argument labels and preserve readable long labels. Evidence: `cpp-hotkey-editor-before.jpg` and `rust-hotkey-editor-aligned.jpg`. |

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
