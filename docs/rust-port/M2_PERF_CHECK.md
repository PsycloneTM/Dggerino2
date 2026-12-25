# M2 performance check (WP-204)

The bar follows WP-004's gate: a 500-message backlog and at least 200 animated emotes, smooth on a
mid-range laptop.

## Run

Use a release build. In PowerShell, from the repository root:

```powershell
$env:DGG_STRESS = "20"
$env:DGG_STRESS_TEXT = "<8 to 10 animated emote names, separated by spaces>"
$env:CHATTERINO_LOG_TO_FILE = "perf.log"
cargo run --release --locked -p app
```

Use two or more emotes, as a single repeated emote becomes a combo. Maximise the window and lower
the zoom until the line in the status bar says at least 200 animated.

1. Let it run for 10 minutes at 20 messages a second. Note the process memory after 1 and 10 minutes.
2. Restart with `DGG_STRESS=200` and run for 2 minutes.
3. During both, scroll up and down, select text and hover emotes.

## Pass (proposed; the owner decides)

- At least 200 animated at once.
- Average paint under 8 ms, and fewer than 1 % of paints over 16.7 ms.
- No visible stutter, and input responds at once.
- Memory levels off.

The times cover the message list's paint on the CPU, not the GPU or the rest of the window, so what
you see counts as well as the figures.

## Result

Not run yet. Record the date, commit, machine, scaling and the `perf` lines of `perf.log`.
