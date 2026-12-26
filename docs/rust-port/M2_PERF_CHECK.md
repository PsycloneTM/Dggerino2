# M2 performance check (WP-204)

The bar follows WP-004's gate: a 500-message backlog and at least 200 animated emotes, smooth on a
mid-range laptop.

## Run

Use a release build in portable mode, so that it keeps its data in its own folder and leaves the
installed Chatterino's settings alone. In PowerShell, from the repository root:

```powershell
cargo build --release --locked -p app
New-Item -ItemType Directory -Force ..\dgg-perf | Out-Null
Copy-Item target\release\app.exe ..\dgg-perf\
# ascii: a byte order mark would hide the word
Set-Content ..\dgg-perf\modes "portable" -Encoding ascii
Set-Location ..\dgg-perf

$env:DGG_STRESS = "20"
$env:DGG_STRESS_TEXT = "<8 to 10 animated emote names, separated by spaces>"
$env:CHATTERINO_LOG_TO_FILE = "$PWD\perf.log"
.\app.exe
```

A `Settings` folder appears in `dgg-perf` if portable mode is on. To test another machine, copy
the folder there. It needs the Microsoft Visual C++ 2015-2022 x64 runtime.

Use two or more emotes, as a single repeated emote becomes a combo. Maximise the window and lower
the zoom until the line in the status bar says at least 200 animated.

1. Let it run for 10 minutes at 20 messages a second. Note the process memory after 1 and 10 minutes.
2. Restart with `$env:DGG_STRESS = "200"` and `.\app.exe`, and run for 2 minutes.
3. During both, scroll up and down, select text and hover emotes.

## Pass (proposed; the owner decides)

- At least 200 animated at once.
- Average paint under 8 ms, and fewer than 1 % of paints over 16.7 ms.
- No visible stutter, and input responds at once.
- Memory levels off.

The times cover the message list's paint on the CPU, not the GPU or the rest of the window, so what
you see counts as well as the figures.

## Result

Passed on 2026-12-25 (run by the owner, `perf-check.ps1` without `-Fix`).

- Commit `ab631b4`, with the shared emote frames fix (`emote-share-fix.patch`). Format check,
  Clippy and tests passed. The script added temporary logging for the runs.
- Ryzen 7 5800X, 32 GB, RTX 3080, 2560x1440. A Parsec virtual display adapter is also installed.
  Scaling not recorded.
- Stutter or input lag reported: none.

| | 20 msg/s, 10 min | 200 msg/s, 2 min |
| --- | --- | --- |
| Most animated | 216 | 216 |
| Average paint | 0.7 ms | 5.6 ms |
| Paints over 16.7 ms | 0.00 % | 0.00 % |
| Slowest paint | 6.5 ms | 13.8 ms |
| UI stalls over 200 ms | 0 | 0 |
| Peak working set | 168 MB | 170 MB |

Working set in the first run was 158 MB after 1 minute and 168 MB after 10, staying between 158
and 168 MB in the one-minute readings.
