<p align="center">
  <img src="assets/readme/hero.png" width="100%" alt="NimbTray panel open under the MacBook notch. Thin scales show what is left of the Claude, ChatGPT and Gemini plans, with reset times and a pace mark on each scale.">
</p>

# NimbTray: a notch panel for macOS with AI limits, music and everyday tools

<p>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-132540" alt="License: GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/macOS-14%2B-132540?logo=apple&logoColor=white" alt="macOS 14 or newer">
  <img src="https://img.shields.io/badge/Rust-1.95%2B-132540?logo=rust&logoColor=white" alt="Rust 1.95 or newer">
  <img src="https://img.shields.io/badge/status-early_development-e79a5c" alt="Status: early development">
  <a href="https://buymeacoffee.com/remdee13"><img src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>
</p>

**NimbTray is a free, open-source panel that drops down from the top edge of your screen.** It shows how much of your Claude, ChatGPT and Gemini plan is left and when it resets, what Claude Code and Codex have used, next to music, volume, brightness, system readings, clipboard history, a file shelf, notes and a switch that keeps the computer awake. It is written in Rust without a web engine. In our tests the closed panel used 0% CPU and 18 MB of memory.

[Features](#what-works-today) · [AI limits](#claude-chatgpt-and-gemini-limits) · [Performance](#light-by-design) · [Install](#install-from-source) · [FAQ](#faq) · [Roadmap](docs/roadmap.md)

> [!NOTE]
> **Early development.** NimbTray runs from source on macOS. There is no download yet, and the Windows version has not been run on a real computer. Watch the repository to catch the first release.

## See it

<table>
  <tr>
    <td width="50%"><img src="assets/readme/home.png" alt="Home page: current track with playback buttons, volume and brightness sliders, the keep awake switch with its durations, and a short view of AI limits"><br><b>Home.</b> Music, volume, brightness, keep awake and your tightest AI limits.</td>
    <td width="50%"><img src="assets/readme/limits.png" alt="AI page: what is left of the Claude, ChatGPT and Gemini plans, with reset times, and the amount used today at API prices"><br><b>AI limits.</b> What is left of each plan and when it resets.</td>
  </tr>
  <tr>
    <td><img src="assets/readme/system.png" alt="System page: processor load by time and by core, memory, disk, network traffic and temperatures"><br><b>System.</b> Processor, memory, disk, network and temperatures.</td>
    <td><img src="assets/readme/clipboard.png" alt="Clipboard history page with search, text, links, images and files"><br><b>Clipboard.</b> Searchable history. Off until you turn it on.</td>
  </tr>
  <tr>
    <td><img src="assets/readme/shelf.png" alt="Shelf page holding a file, a folder, a link and a text"><br><b>Shelf.</b> Park files, links and text for later.</td>
    <td><img src="assets/readme/notes.png" alt="Notes page with a list of notes and an open note"><br><b>Notes.</b> Plain text files with autosave.</td>
  </tr>
</table>

Screenshots show the real interface with sample data. The background is drawn.

## What works today

| Module | macOS | What it does |
|---|---|---|
| AI plan limits | ✅ Claude, ChatGPT, Gemini | Percentage left, reset time, and a warning when the plan runs out early |
| AI usage | ✅ Claude Code, Codex | Amounts at API prices, current work, models, projects and 13 weeks of activity |
| Now playing | ✅ | Track, cover, play, pause and skip for any player the system knows |
| Volume and brightness | ✅ | Master volume, mute, built-in display brightness. On macOS the island can take the place of the system's own display |
| Battery, processor, memory, disk, network, temperatures | ✅ | Sampled only while the panel is open |
| Clipboard history | ✅ | Text, links, images and files, with search and pins |
| File shelf | ✅ Drag and drop is still being tested | Keep files, links and text at hand |
| Notes | ✅ | Tabs, autosave, plain files |
| Keep awake | ✅ | For a set time, until a chosen hour or until turned off. Stops on a low battery |
| Timer, pomodoro, stopwatch | ✅ | From 1 minute to 3 hours, with pause and a sound at the end |
| Notifications | ✅ | A small drop of glass for AI answers, AI limits, the timer, keep awake and the battery |
| Output switcher, per-app volume | Planned | |
| Window layouts, screenshots, launcher | Planned | |

Every module has a switch. A module that is off runs no threads, timers or helpers. System limits are listed in the [feature table](docs/features.md).

## Claude, ChatGPT and Gemini limits

NimbTray asks the command-line tool you have already signed in to, takes the percentages and reset times, and stops it.

| Plan | Read through | Shown |
|---|---|---|
| Claude | [Claude Code](https://code.claude.com/docs) | Every limit your plan reports: 5 hours, a week, and single models |
| ChatGPT | [Codex](https://learn.chatgpt.com/docs/app-server) | Codex limits of your ChatGPT plan |
| Gemini | [Antigravity CLI](https://antigravity.google/docs/cli/commands/usage/) | Limits of each model group |

- **No passwords, tokens or cookies.** NimbTray never opens credential files.
- **No tokens spent.** The tools answer without calling a model.
- **Pace mark.** A tall mark on the scale shows even use. The scale turns orange and says when, if the plan would run out before the reset.
- **Your choice.** Pick the services to show, and divisions, a line or circles for the limits.

### Claude Code and Codex usage

<img src="assets/readme/usage.png" width="100%" alt="Usage part of the AI page: bars for seven days, the amount of one day at API prices, and the projects being worked on right now with their time and model">

NimbTray counts tokens in the logs that Claude Code and Codex already keep on your computer, and shows today, 7 days or 30 days: what the work would cost at API prices, the share that came from the cache, what is running now, and the models and projects that used the most. A calendar covers 13 weeks.

- **Local only.** Nothing is sent anywhere. Conversation text is never shown, stored or logged.
- **Not a bill.** A plan costs the same whatever the amount says.
- **Only while you look.** Reading stops when you leave the page. Every byte is read once.

Details, limits of each source and the exact commands are in [AI plan limits](docs/ai-limits.md).

## Light by design

| Measured on a MacBook Air M2 | Panel closed | Panel open |
|---|---|---|
| CPU, share of one core | 0.0% | 0.6% |
| Memory, helpers included | 18.4 MB | 32.3 MB |

Development build, macOS 27.2, 40 seconds each, 26 December 2026. [All results, conditions and budgets](docs/performance.md).

- **Rust and [Slint](https://slint.dev), no Electron.** The interface is compiled and redraws only when something changes.
- **Events instead of polling.** The few exceptions are [listed with reasons](docs/performance.md#allowed-background-timers).
- **Budgets block a release.** More than 50 MB with the panel closed stops it.

## Make it yours

<img src="assets/readme/themes.png" width="100%" alt="Four themes side by side: Night glass, Day glass, Ink and Paper">

Pick a theme and one of three styles. **Island** sits at the camera cutout, **Hidden** shows nothing until you need it, and **Wide** spreads across the screen:

<img src="assets/readme/wide.png" width="100%" alt="Wide style: music, volume, brightness, system readings and AI limits in one sheet across the screen">

The interface speaks English and Russian.

## Install from source

You need a Mac, [Rust](https://rustup.rs) 1.95 or newer and the Xcode command line tools.

```sh
git clone https://github.com/RemDee13/NimbTray.git
cd NimbTray
cargo run --release -p nimb-app
```

Click the notch, or the top centre of the screen, and the panel opens. Click anywhere else to close it. Opening on hover is a setting.

## Platforms

| System | State |
|---|---|
| macOS 14 or newer | Runs from source. Tested on macOS 27.2 with Apple silicon |
| Windows 11 | Code is written and type-checked, not run yet. First release as a beta |
| Linux | Planned for version 0.5 |

## FAQ

### What is NimbTray?

A small desktop panel at the top edge of the screen, around the MacBook notch if there is one. It opens on click or hover and holds AI plan limits, AI usage, music, sound, system readings, clipboard history, files and notes.

### Is NimbTray free?

Yes. It is free and open source under GPL-3.0-or-later. There is no account, subscription or paid tier.

### How can I see my Claude Code, Codex or Gemini limits on a Mac?

Install the tool of your service, sign in to it once, and open the Limits page in NimbTray. It shows the percentage left and the time until the reset.

### Does it need my password or an API key?

No. The service's own tool uses its own sign-in, and NimbTray reads its answer. If the tool gives none, NimbTray takes the last percentages that the Claude app or Codex saved on your computer, and shows their age.

### How can I see how many tokens Claude Code and Codex used?

Open the same page and scroll down. NimbTray adds up the tokens from the local logs of both tools by hour, day, model and project, with amounts at API prices.

### Does it show ChatGPT message limits?

No. ChatGPT values are the Codex limits of your plan. We found no local source for the message limits of ordinary chats.

### Does it work on a Mac without a notch?

It is designed to: a small capsule takes the place of the notch. So far it has been tested on one MacBook with a notch.

### Does it collect data?

No. There is no telemetry, crash upload or cloud. Clipboard history is off by default and stays on your computer. [Read the privacy rules](docs/privacy.md).

### Is there a Windows version?

Not yet. The Windows code compiles, but nobody has run it on a real computer.

## Contribute

Ideas, bug reports and platform knowledge are welcome in [issues](https://github.com/RemDee13/NimbTray/issues). Start with [Contributing](CONTRIBUTING.md) and the [architecture](docs/architecture.md). Progress is in the [to-do list](docs/todo.md).

## Support the project

If NimbTray is useful to you, a coffee helps it move faster.

<a href="https://buymeacoffee.com/remdee13"><img src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black" height="40" alt="Buy me a coffee"></a>

## License

[GPL-3.0-or-later](LICENSE). Copyright 2026 RemDee13. The macOS media helper includes [mediaremote-adapter](crates/nimb-media/vendor/mediaremote-adapter/LICENSE) under BSD-3-Clause.

Claude, ChatGPT, Codex, Gemini and Antigravity are trademarks of their owners. NimbTray is not affiliated with them.
