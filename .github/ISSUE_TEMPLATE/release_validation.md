---
name: Release validation
about: Record manual portal, hardware, shortcut, extension, and paste validation for a release.
title: 'Release validation: vX.Y.Z'
labels: 'testing'
assignees: ''
---

**Release / commit tested**

<!--
Release tag (for example `v0.1.0`) or commit SHA, and how Quickcast was built or
installed (for example local `./scripts/build-local.sh` or release `.flatpak` bundle).
-->

**Environment**

<!--
Fill in the local test environment. Results stay manual and local-only; do not
include restore tokens, credentials, or API keys.
-->

- **GNOME version**:
- **Session type** (Wayland / X11):
- **Hardware class** (CPU / GPU / webcam model / mic or audio interface / monitor layout & scaling):
- **Companion extension installed?** (`quickcast@tunaos.org` via `./scripts/install-extension.sh`: yes / no):

**Automated baseline**

See [docs/MANUAL_VALIDATION.md](https://github.com/tuna-os/quickcast/blob/main/docs/MANUAL_VALIDATION.md) for steps and
pass criteria for every ID below.

- [ ] `CI-01`..`CI-03`: `./scripts/build-local.sh` and `./scripts/test-local.sh` passed (or linked CI run is green)

**Manual validation checklist**

Mark `[x]` for passed, `[ ]` for not run, or note failures in the section below.

- [ ] `PORTAL-01`: Monitor capture
- [ ] `PORTAL-02`: Window capture
- [ ] `PORTAL-03`: Region capture (area selector + pointer toggle)
- [ ] `PORTAL-04`: Restore token reuse, forget video sources button, and cancellation
- [ ] `AUDIO-01`: Microphone + desktop audio capture and A/V sync
- [ ] `AUDIO-02`: Audio-unsupported profile guard (GIF)
- [ ] `WEBCAM-01`: V4L2 camera enumeration and bubble toggle
- [ ] `WEBCAM-02`: Bubble drag, corner preset, and size selection (monitor/region and window-only)
- [ ] `WEBCAM-03`: Bubble close and busy quit confirmation guard
- [ ] `PASTE-01`: Auto-copy, Wayland focus retry, Copy/Open buttons, and hide-on-close
- [ ] `PASTE-02`: Paste into native GNOME Files (Nautilus)
- [ ] `PASTE-03`: Paste into web browsers (list browsers tested below)
- [ ] `PASTE-04`: Paste into desktop / Flatpak / Electron chat apps (list apps tested below)
- [ ] `SHORTCUT-01`: Global shortcut (`./scripts/install-shortcut.py` / `Super+Shift+R`) toggle
- [ ] `EXT-01`: Companion extension install and activation (`gnome-extensions info quickcast@tunaos.org`)
- [ ] `EXT-02`: Bubble always-on-top, workspace pinning, and live `bubble-position` relay
- [ ] `EXT-03`: Panel indicator **Start / stop recording** menu
- [ ] `EDGE-01`: Multi-monitor and fractional scaling (optional / not-yet-tested)
- [ ] `EDGE-02`: X11 session fallback (optional / not-yet-tested)
- [ ] `EDGE-03`: Experimental profiles (`webm-vp9`, `webm-av1`, `va-h264`) (optional / not-yet-tested)

**Representative apps tested and observed results**

<!--
List specific paste targets (for example Nautilus, Firefox, Chromium, Element),
any failures, or rows intentionally left `not run` with the reason.
If attaching debug logs for a failure, sanitize any tokens or private paths:
`RUST_BACKTRACE=1 RUST_LOG=quickcast=debug GST_DEBUG=3 PIPEWIRE_DEBUG=3 flatpak run org.tunaos.Quickcast`
-->
