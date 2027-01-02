# Roadmap

A milestone is done when its exit criteria pass, not on a date.

| Milestone | Contents | Exit criteria |
|---|---|---|
| **M0 Spike** | Top-edge window with a Slint panel on macOS and Windows, budget tool | Budgets measured on macOS. Hosting option A or B and renderer chosen. No focus stealing |
| **0.1 Core** | Three shell styles, [AI plan limits](ai-limits.md), keep awake, media, volume, brightness, timer, battery, settings, EN and RU, CI, packages and [updates](updates.md) | macOS stable. Windows tested by hand on a real computer. Layout matrix passes. Limits match the services' own tools |
| **0.2 System and sound** | Full readings page, internet speed test, output switcher, per-app volume, microphone mute | Closed-panel budgets unchanged |
| **0.3 Clipboard, shelf, notes** | History, shelf, notes, plain-text paste | Concealed entries verified as not stored |
| **0.4 Windows, capture** | Layouts, screenshots | Mixed-DPI, multi-display checks pass |
| **Linux** | All modules where the desktop allows them, AppImage and deb | KDE Wayland, one wlroots compositor and X11 pass. GNOME fallback documented |
| **1.0** | Hardening, accessibility pass, docs | No release blockers on any OS |

Linux has no number, because its package comes when the criteria pass. Versions since 0.5.0 contain its code and have packages for macOS and Windows. CI checks all three systems, so Linux does not rot while it waits.

## Later ideas

More AI services, screenshot annotation, text recognition on Windows, screen recording, calendar events on Windows and Linux, plugin interface, Apple notarization. Per module, see the [functional specification](functional-spec.md).

## If M0 misses the budgets

1. Try hosting option B with buffers freed when closed.
2. Try the FemtoVG renderer if animation is the problem and memory is not.
3. Move the resting island to a native view and create the Slint panel on demand.
4. Reconsider fully native UI.
