# ADR-014: UI toolkit is GPUI

**Status:** DECIDED (project owner). Supersedes ADR-001 (egui) and ADR-002 (cosmic-text).

- `app-ui` uses `gpui` and `gpui_platform` `=0.3.0`; text shaping is GPUI's own.
- MSRV rises from 1.88 to 1.100.
- The WP-004 gates still apply and are all open for GPUI, including accessibility and colour-picker widgets.
