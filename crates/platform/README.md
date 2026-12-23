# platform

Operating system services. SPDX-License-Identifier: MIT

- **Replaces:** `src/controllers/sound/*`, `src/singletons/Toasts.*` (WP-306). Later WPs add the
  rest of the plan's §4.3 row.
- **Owner:** WP-306.
- **Status:** written, not compiled, not called by the application yet.
- **Build:** Linux needs the ALSA headers (`libasound2-dev` or `alsa-lib-devel`).
