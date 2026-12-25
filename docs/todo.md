# TODO

## Next, in this order

1. **Opening from the island.** The panel grows out of the camera cutout, and the island answers the pointer with a small movement. On Windows a small capsule at the top centre does the same. Opening by a press and closing by a press outside are done on macOS.
2. **Keep awake:** switch, durations, time left, mark on the island, battery stop.
3. **Readings:** disk, network and temperatures.
4. **CI** for macOS and Windows, then a test build for the external Windows tester.
5. **Version 0.1:** app icon, `THIRD-PARTY.md`, package, first release.

## M0 spike

- [x] Rust toolchain and workspace
- [x] macOS top-edge panel with our own host
- [x] Focus stays with the user's app at launch and when the panel opens
- [x] `cargo xtask budget` and first numbers in [performance.md](performance.md)
- [x] Media adapter on macOS 27
- [ ] Hover with a real pointer, Spaces, full-screen apps, several displays
- [ ] Panel on Windows, tried by an external tester. Type-checked only so far
- [ ] Check that a self-signed certificate keeps macOS permissions across updates

## 0.1 Core, in this order

- [x] AI limits: crate, data model, helper runner with timeouts ([specification](ai-limits.md))
- [x] AI limits: ChatGPT plan through Codex, Gemini through Antigravity
- [x] AI limits: Claude, compared with a signed-in command-line tool
- [x] AI limits: room for a third limit, left or used, choice of services, three gauges
- [x] AI limits: check that NimbTray itself may read the Claude app's file
- [x] AI limits: page, states, pace mark, short view on the home page, settings
- [x] AI usage: amounts, current work, bars, models, projects, activity, from local logs
- [x] A press on the island opens the panel, a press outside closes it
- [x] New look for the panel and the settings: light instead of colours and cards
- [ ] AI limits: value on the resting island, alert
- [ ] AI limits: file activity trace, proof that no credential file is opened
- [ ] AI limits: own JSON file, after the three services work
- [ ] Keep awake: switch, durations, time left, battery stop. The system layer is ready
- [ ] Show disk, network and temperatures, which are already collected
- [x] Settings window: theme, panel style, language, opening, modules
- [x] Music, volume, brightness, battery, processor and memory with live data
- [x] English and Russian
- [x] Connect clipboard history, shelf and notes
- [x] One-press permission button, Permissions page
- [ ] Clipboard: try the permission question with a packaged app, drag and drop with a real pointer
- [ ] Clipboard: settings for excluded apps
- [ ] Timer, output switcher
- [ ] Global hotkey, launch at login
- [ ] Accessibility of our macOS host

## 0.2 decisions needed

- [ ] Speed test provider for Windows and Linux
- [ ] Speed test: detect metered and low-data connections

## Before 0.1

- [ ] CI: format, clippy, tests, `cargo-deny`, builds for three systems
- [x] Layout matrix: sizes, styles, languages, long texts, modules off
- [ ] App icon
- [ ] `THIRD-PARTY.md`
- [ ] Issue templates
- [ ] Scan the Windows build with Microsoft Defender
- [ ] Read the terms of Claude, ChatGPT and Gemini again
- [x] README: real screenshots, measured numbers, steps to run from source
- [ ] README: install steps for the first release

## Done

- [x] Scope, stack, licence and platform order agreed
- [x] Planning documents
- [x] Functional specification, sources of AI limits tried by hand
- [x] GPL-3.0-or-later
