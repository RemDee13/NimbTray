# Product idea

## What it is

NimbTray is a small panel that lives at the top edge of the screen. At rest it is a compact island, or nothing at all. On hover or a hotkey it drops down and gives quick access to AI plan limits, music, sound, system readings, clipboard, files, notes, windows and search.

## Problem

These everyday tools usually come as separate background apps, each with its own icon, memory footprint and update mechanism. Many are tied to one operating system, and some are built on a web runtime that is heavy for a tray utility.

## Audience

- People who work with Claude, ChatGPT or Gemini and want to see what is left of their plan.
- Laptop users who want quick controls without opening system settings.
- People who switch between macOS, Windows and Linux and want one habit everywhere.
- People who care about battery life and background load.

## Principles

1. **Nothing runs unless it is needed.** A disabled module starts no threads, timers or helpers.
2. **Events, not polling.** Any exception is listed in [performance.md](performance.md) with a reason.
3. **Local first.** No account, telemetry or cloud of our own. The few cases of network access are listed. See [privacy.md](privacy.md).
4. **Honest about platforms.** If an OS does not allow a feature, the UI says so and hides the control.
5. **Original work.** Our own code, icon, copy and visual style. See [Contributing](../CONTRIBUTING.md#original-work-only).

## v1 scope

Four module groups, described in the [functional specification](functional-spec.md), with platform limits in [features.md](features.md):

- **Core:** shell, AI plan limits, keep awake, media, volume, brightness, timer, battery, settings.
- **System and sound:** monitor, internet speed test, per-app volume, output switcher.
- **Clipboard, shelf, notes.**
- **Windows, capture, search:** window layouts, screenshots, launcher.

Interface languages: English and Russian first, twelve more since version 0.2.0.

## Out of scope for v1

Fan control, screen recording, video editing, app uninstaller and cleaner, package manager UI, mouse and keyboard remapping, dock previews, lyrics, plugins, sync, mobile versions.
