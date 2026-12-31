# Windows GPUI adapter

WP-504 supplies clipboard and native drop images to the split input, corresponding
to `src/widgets/splits/Split.cpp` and `src/widgets/helper/ResizingTextEdit.cpp`.

In `window.rs`, `image_format` and `dropped_image` call OLE through unsafe
Windows bindings. The data object is available during synchronous drop dispatch
on the UI thread. The image is copied before releasing its storage medium.
In `clipboard.rs`, `read_files` passes the clipboard-owned HDROP directly to
DragQueryFileW while the clipboard guard is live.

In `events.rs`, `handle_mouse_leave_msg` also sends `MouseExited`, as the other platforms
do. Without it the tooltip of the chat stayed when the pointer left the window.

In `events.rs`, the button messages also ask for `WM_MOUSELEAVE`, as moves do. Without
it, a click that no move followed left its button hovered for good.
