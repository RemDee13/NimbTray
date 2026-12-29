<p align="center">
  <img src="assets/readme/hero.png" width="100%" alt="NimbTray open under the MacBook notch: music, volume, brightness, keep awake, a timer and what is left of the Claude, ChatGPT and Gemini plans. The pages for AI limits and the system are behind it.">
</p>

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="assets/readme/download.png" width="50%" alt="Download NimbTray for macOS 14 or newer, Windows 10 or 11"></a><a href="https://buymeacoffee.com/remdee13"><img src="assets/readme/coffee.png" width="50%" alt="Buy me a coffee"></a>
</p>

# NimbTray: a notch panel for macOS with AI limits, music and everyday tools

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="https://img.shields.io/github/v/release/RemDee13/NimbTray?color=ff9447&labelColor=1b1d21" alt="Newest release"></a>
  <a href="https://github.com/RemDee13/NimbTray/releases"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/badges/downloads.svg" alt="Downloads of the installers"></a>
  <img src="https://img.shields.io/badge/macOS-14%2B-1b1d21?logo=apple&logoColor=white" alt="macOS 14 or newer">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-1b1d21" alt="Windows 10 or 11">
  <img src="https://img.shields.io/badge/Rust-no_Electron-1b1d21?logo=rust&logoColor=white" alt="Written in Rust, no Electron">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-1b1d21" alt="License: GPL-3.0-or-later"></a>
</p>

**NimbTray is a free, open-source panel that drops down from the top edge of your screen.** It shows how much of your Claude, ChatGPT and Gemini plan is left and when it resets, what Claude Code and Codex have used, next to the notifications of all your apps, music, volume, brightness, system readings, clipboard history, a file shelf, notes and a switch that keeps the computer awake. A press of Option and Space opens a search for files, applications, sums and translations. It is written in Rust without a web engine. With the panel closed, version 0.1.0 used 25 MB of memory and about 0.05% of one processor core.

[See it](#see-it) · [Features](#features) · [AI limits](#claude-chatgpt-and-gemini-limits) · [Performance](#light-by-design) · [Install](#install) · [FAQ](#faq) · [Roadmap](docs/roadmap.md)

## See it

<table>
  <tr>
    <td width="50%"><img src="assets/readme/home.png" alt="Home page: current track with playback buttons, volume and brightness, keep awake, a running timer and a short view of AI limits"><br><b>Home.</b> Music, volume, brightness, keep awake, the timer and your tightest AI limits.</td>
    <td width="50%"><img src="assets/readme/limits.png" alt="AI page: what is left of the Claude, ChatGPT and Gemini plans, with reset times, and the amount used today at API prices"><br><b>AI limits.</b> What is left of each plan and when it resets.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/messages.png" alt="The latest notifications below the notch: a message from Anna, an answer of Claude and a mail, with what is left of three AI plans in one line above them"><br><b>Notifications.</b> Point at the notch and see the latest ones. A press opens the place they came from.</td>
    <td width="50%"><img src="assets/readme/banner.png" alt="A message and a call as small drops of dark glass, with the icon of the app, a name and a text. The call has the buttons Decline and Answer"><br><b>Banners.</b> They come out of the notch instead of the corner of the screen.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/search.png" alt="Search window: the word pineapple has found a picture and a video with the minute in which it can be seen"><br><b>Search.</b> Option and Space: files, applications, sums, and what is on your pictures and videos.</td>
    <td width="50%"><img src="assets/readme/translation.png" alt="Search window: translate hello to Greek, with the answer in large letters and buttons to listen to it and to copy it"><br><b>Translation.</b> In the same window, on your computer, without an account.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/usage.png" alt="AI page, usage: bars for seven days, the amount of one day at API prices, and the projects being worked on right now"><br><b>AI usage.</b> What Claude Code and Codex have used, and what they work on now.</td>
    <td width="50%"><img src="assets/readme/system.png" alt="System page: processor load by time and by core, memory, disk, network traffic and temperatures"><br><b>System.</b> Processor, memory, disk, network and temperatures.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/timer.png" alt="Timer page with 18 minutes and 24 seconds left"><br><b>Timer.</b> Countdown, pomodoro and stopwatch.</td>
    <td width="50%"><img src="assets/readme/clipboard.png" alt="Clipboard history page with search, text, links, images and files"><br><b>Clipboard.</b> Searchable history. Off until you turn it on.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/shelf.png" alt="Shelf page holding a file, a folder, a link and a text"><br><b>Shelf.</b> Park files, links and text for later.</td>
    <td width="50%"><img src="assets/readme/notes.png" alt="Notes page with a list of notes and an open note"><br><b>Notes.</b> Plain text files with autosave.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/calendar.png" alt="Calendar page: a month with marks on the days, the events of one day, and a field for a new event in one line"><br><b>Calendar.</b> Events of your macOS calendars, holidays, and a new event from one typed line.</td>
    <td width="50%"><img src="assets/readme/calculator.png" alt="Calculator page: 100 thousand baht in dollars with the answer in large digits, and favourite currencies below"><br><b>Calculator.</b> Sums, units and currencies, typed as you would say them.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/world.png" alt="World time page: a dotted map with two places, and a clock for each with its working hours"><br><b>World time.</b> Two clocks to plan a call, a map of zones and a search by phone code.</td>
    <td width="50%"><img src="assets/readme/bar.png" alt="The icon in the menu bar with readings beside it: processor, memory, temperature, battery and network, as signs with numbers and in two lines"><br><b>Menu bar.</b> Readings beside the icon on a Mac, as many as you like. Off at first.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/sound.png" alt="Sound page: a slider for every program that plays, the microphone with its level, and the devices"><br><b>Sound.</b> A volume and a device for every program, and the level of the microphone.</td>
    <td width="50%"><img src="assets/readme/speed.png" alt="Speed test: download, upload and latency, and what the connection is enough for"><br><b>Speed test.</b> How fast the internet is, and what it is enough for. On a Mac.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/wheel.png" alt="Radial menu around the pointer with emoji, a new note, keep awake, a timer, quick texts and the panel"><br><b>Radial menu.</b> Four fingers on the trackpad of a Mac, or a shortcut.</td>
    <td width="50%"><img src="assets/readme/settings.png" alt="Settings window, page Appearance: themes, accent colour, panel style, and sliders for the size of the panel and the transparency of the glass"><br><b>Settings.</b> One page for each function, with a search.</td>
  </tr>
</table>

The pictures show the real interface with sample data. The background is drawn, and the picture at the top shows three pages at once.

## Features

| Module | What it does |
|---|---|
| **Live island** | What is going on now, in the notch: AI at work, music, a timer, keep awake. At rest the time, the battery or other values of your choice, or nothing at all. The order is yours, and with several displays so is the choice of those that have one |
| **Search** | A window of its own with Option and Space: files by name, text in documents, applications, sums, money, the time in cities, every setting of NimbTray, and quick questions to Wikipedia. Also what is on pictures and in videos, by a word or by a description such as "a person in a red coat by the sea", with the second of the video. It is found on your computer and never sent. Written for Windows too, not tried there yet |
| **Translation** | "translate hello to Greek" in the search window. macOS 26 does it by itself in 27 languages, and 57 can be downloaded, also for older versions of macOS and for Windows. The text never leaves your computer |
| **Radial menu** | Around the pointer: emoji, quick texts, apps, web pages, shortcuts and functions of NimbTray, all of your choice |
| **Quick buttons** | One row on Home: microphone, sound output, timer, keep awake, screen off, light of the keys, dark appearance, Night Shift, lock, screenshot, and your own programs. Right-click for the details |
| **AI plan limits** | Claude, ChatGPT and Gemini: percentage left, reset time, and a warning when the plan runs out early |
| **AI usage** | Claude Code and Codex: amounts at API prices, current work, models, projects and 13 weeks of activity |
| **Now playing** | Track, cover, play, pause, skip and a line for the place in the track, for any player the system knows. Also under the notch, on hover |
| **Volume and brightness** | Sliders in the panel, and a choice of the sound output. On macOS the island can take the place of the system's own display |
| **Sound of single apps** | A volume for every program, up to 200% on macOS 14.4 or newer, a device of its own, and a switch that holds the level of the microphone |
| **System** | Battery, processor, memory, disk, network and temperatures, sampled only while the panel is open |
| **Speed test and greedy apps** | On a Mac the speed of the internet and what it is enough for. Which programs load the computer, one button that holds the background back, and force quit |
| **Menu bar readings** | On macOS beside the icon: processor, memory, temperature, battery, network, disk, AI limits, timer. Off at first |
| **Calendar** | On macOS the events of all your calendars, to read, create and change. Holidays of 245 countries and territories, days of your own, and a reminder that joins the call |
| **Calculator and converter** | "100 thousand baht in dollars", "15% of 4200 + 380", "6 feet 2 inches in cm". 166 currencies and 13 kinds of units |
| **World time** | A map of time zones, two clocks, about 5,800 cities and every country calling code. Written for Windows too, not tried there yet |
| **Text from screen** | On macOS: draw a rectangle over any picture, video or window, and its text is on the clipboard. Read on your computer, never sent |
| **Timer, pomodoro, stopwatch** | From 1 minute to 3 hours, with pause and a sound at the end |
| **Keep awake** | For a set time, until a chosen hour or until turned off, and by itself while AI works or a chosen app is open. On a Mac also with the lid closed. Pauses on a low battery until there is power |
| **Cleaning mode** | The keyboard and the trackpad do nothing and the displays go dark while you wipe them. Five presses of the space bar end it |
| **Presenter mode** | Shows your keys and clicks to an audience, on the display that you choose, with a dot or a spotlight while you hold a key |
| **Notifications** | On macOS those of all apps, in the notch instead of the corner: a small drop of glass when one comes, and a list on hover. Looks, length of the text, sound and quiet hours are yours to choose, also for a single app. AI answers, AI limits, the timer, keep awake and the battery come the same way |
| **Clipboard history** | Text, links, images and files, with search and pins |
| **File shelf** | Files, links and text at hand, dropped in or pasted with ⌘V or Ctrl+V |
| **Notes** | Tabs, autosave, plain files |
| **Shortcuts** | Your own keys for the panel, keep awake, the timer, the clipboard and a new note |

This is the state on macOS. **Planned:** window layouts and screenshots.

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

NimbTray counts tokens in the logs that Claude Code and Codex already keep on your computer, and shows today, 7 days or 30 days: what the work would cost at API prices, the share that came from the cache, what is running now, and the models and projects that used the most. A calendar covers 13 weeks.

- **Local only.** Nothing is sent anywhere. Conversation text is never shown, stored or logged.
- **Not a bill.** A plan costs the same whatever the amount says.
- **Only while you look.** Reading stops when you leave the page. Every byte is read once.

Details, limits of each source and the exact commands are in [AI plan limits](docs/ai-limits.md).

## Light by design

| Measured on a MacBook Air M2 | Panel closed | Panel open |
|---|---|---|
| CPU, share of one core | about 0.05% | 0.6% |
| Memory, helpers included | 25 MB | 32 MB |

macOS 27.2, 26 December 2026. Closed: version 0.1.0, installed from its disk image, while other programs kept the computer busy. Open: a development build of the same day. [All results, conditions and budgets](docs/performance.md).

- **Rust and [Slint](https://slint.dev), no Electron.** The interface is compiled and redraws only when something changes.
- **Events instead of polling.** The few exceptions are [listed with reasons](docs/performance.md#allowed-background-timers).
- **Budgets block a release.** More than 50 MB with the panel closed stops it.

## Make it yours

<img src="assets/readme/themes.png" width="100%" alt="Four themes side by side: Night glass, Day glass, Ink and Paper">

Pick a theme, or two that change with the system, and a colour of your own. Sliders set the size of the panel and the transparency of the glass, and the panel shows the result while you pull them. There are three styles. **Island** sits at the camera cutout, **Hidden** shows nothing until you need it, and **Wide** spreads across the screen:

<img src="assets/readme/wide.png" width="100%" alt="Wide style: music, volume, brightness, system readings and AI limits in one sheet across the screen">

The interface speaks 14 languages: English, German, Spanish, French, Italian, Polish, Portuguese, Turkish, Ukrainian, Russian, Thai, Chinese, Japanese and Korean. Most translations have not been read by a native speaker yet, and [corrections](https://github.com/RemDee13/NimbTray/issues) are welcome.

## Install

| System | How |
|---|---|
| **macOS 14 or newer** | Download the [disk image](https://github.com/RemDee13/NimbTray/releases/latest), open it and drag NimbTray to Applications |
| **macOS, Homebrew** | `brew install --cask remdee13/tap/nimbtray` |
| **macOS and Windows, npm** | `npx nimbtray`, or `npm install --global nimbtray` and then `nimbtray` |
| **Windows 10 22H2 or 11,** 64-bit | Download the [installer](https://github.com/RemDee13/NimbTray/releases/latest). It needs no administrator rights |

**The first start** needs one more step, because NimbTray is not registered with Apple or Microsoft:

- **macOS:** open NimbTray, close the message, then choose **System Settings → Privacy & Security → Open Anyway**.
- **Windows:** in the SmartScreen window choose **More info**, then **Run anyway**.

With npm, macOS does not ask.

Click the notch, or the top centre of the screen, and the panel opens. Click anywhere else to close it. Opening on hover is a setting.

NimbTray looks for a new version once a day and installs it after a press, or by itself if you turn that on. These switches are in the settings under General, next to the one that starts NimbTray with the system. [What it sends](docs/updates.md#what-goes-out).

### From source

You need a Mac, [Rust](https://rustup.rs) 1.95 or newer and the Xcode command line tools.

```sh
git clone https://github.com/RemDee13/NimbTray.git
cd NimbTray
cargo run --release -p nimb-app
```

## Platforms

| System | State |
|---|---|
| macOS 14 or newer | Tested on macOS 27.2 with Apple silicon. Built for Intel too, not tried there yet |
| Windows 10 22H2 or 11 | Tested on Windows 11. Built for Windows 10 too, not tried there yet |
| Linux | Planned for version 0.5 |

## FAQ

### What is NimbTray?

A small desktop panel at the top edge of the screen, around the MacBook notch if there is one. It opens on click or hover and holds AI plan limits, AI usage, music, sound, system readings, clipboard history, files and notes. A search window with Option and Space belongs to it.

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

### Can I see my Mac notifications in the notch?

Yes. NimbTray takes the banners of macOS off the screen and shows them in the notch, whatever app they come from. Notification Center still keeps them all. It needs the Accessibility permission. The texts are kept in memory only, for a day unless you choose otherwise, and never leave your computer. An app whose banners are off in the system settings stays silent here too. It is one switch if you prefer the banners of macOS.

### Can it translate without an account or the internet?

Yes. Type "translate hello to Greek" into the search window. macOS 26 and newer translates between 27 languages by itself. 57 languages can be downloaded once, 26 to 90 MB each, also on older versions of macOS and on Windows, and then work offline. They are the models of [Firefox Translations](https://github.com/mozilla/firefox-translations-models).

### Can it find what is on my pictures?

On a Mac, yes. After you have pressed Start, NimbTray looks at the pictures and videos in the folders you choose, and then "pineapple" finds the picture, and the video with the minute. It happens on your computer while you are away, and nothing is sent. For whole descriptions such as "a road along the ocean", in English or Russian, a model of 119 MB can be downloaded once. It is made from [SigLIP 2](https://huggingface.co/google/siglip2-base-patch32-256).

### Can it keep a MacBook awake with the lid closed?

Yes. Turn on Keep awake and allow the closed lid once. macOS asks for your password that one time, because the switch belongs to the system. It works on battery too, and a low battery pauses it until there is power.

### Does it collect data?

No. There is no telemetry, crash upload or cloud. Once a day NimbTray asks GitHub for a new version, and you can turn that off. Clipboard history is off by default and stays on your computer. [Read the privacy rules](docs/privacy.md).

### Is there a Windows version?

Yes, for Windows 10 22H2 and Windows 11. It was tested by hand on a Windows 11 computer. Some functions are only on macOS so far, and the [list of features](docs/features.md) shows which.

## Contribute

Ideas, bug reports and platform knowledge are welcome in [issues](https://github.com/RemDee13/NimbTray/issues). Start with [Contributing](CONTRIBUTING.md) and the [architecture](docs/architecture.md). Progress is in the [to-do list](docs/todo.md).

## Support the project

If NimbTray is useful to you, a coffee helps it move faster.

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="assets/readme/download.png" width="50%" alt="Download NimbTray for macOS 14 or newer, Windows 10 or 11"></a><a href="https://buymeacoffee.com/remdee13"><img src="assets/readme/coffee.png" width="50%" alt="Buy me a coffee"></a>
</p>

## License

[GPL-3.0-or-later](LICENSE). Copyright 2026 RemDee13. The macOS media helper includes [mediaremote-adapter](crates/nimb-media/vendor/mediaremote-adapter/LICENSE) under BSD-3-Clause.

Claude, ChatGPT, Codex, Gemini and Antigravity are trademarks of their owners. NimbTray is not affiliated with them.
