# UI comparison with C++

The current findings and cross-platform update plan are in
[UI_PARITY_UPDATES.md](UI_PARITY_UPDATES.md).

The target is C++ on the same operating system, with default appearance settings.
Keep Rust's readable layouts wherever C++ clips text; Rust-only clipping remains
an update task. Existing documented deviations are excluded.

The current reference is C++ Chatterino DGG 2.5.6, commit `5efc6db23`, compared with
Rust based on `580a169` plus the local `fix/ui-cpp-parity` changes. C++ selects Qt
Fusion explicitly; fonts, scale and platform window handling still differ by OS.
The running reference reports Qt 6.11.1.

Current rendered evidence is Linux X11 under WSL2 only. Anonymous factory profiles
use Arial 11, resolved here by fontconfig to Nimbus Sans. Main windows are 600 by
500 at scale 1; paired settings captures are 931 by 600. Earlier DejaVu chat-font
captures were diagnostic and are superseded by the factory captures.

The local screenshot gallery is `ui-comparison/index.html` in the main folder (`Downloads/Dggerino2-main`), outside Git.
It includes all 13 initial settings pages, 11 General section anchors, channel
picker pages and the main DGG banner/chat view. The plan distinguishes observed
findings, local corrections, accepted differences and unverified surfaces.

Formatting, app-ui Clippy, 229 app-ui tests, five completion checks and the
memory-fault minidump check pass; one test is ignored. The release build succeeds
in WSL2. This does not prove complete UI
parity or native Windows, macOS, Wayland or FreeBSD rendering.
