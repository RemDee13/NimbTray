<p align="center">
  <img src="assets/readme/hero.png" width="100%" alt="NimbTray under the MacBook notch. In front the home page with music, volume, brightness, quick buttons, keep awake and a timer. Behind it the pages for AI limits, search, calendar and calculator.">
</p>

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="assets/readme/download.png" width="50%" alt="Download NimbTray for macOS 14 or newer, Windows 10 or 11"></a><a href="https://buymeacoffee.com/remdee13"><img src="assets/readme/coffee.png" width="50%" alt="Buy me a coffee"></a>
</p>

# NimbTray: 20+ everyday tools in one notch panel for macOS and Windows

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="https://img.shields.io/github/v/release/RemDee13/NimbTray?color=ff9447&labelColor=1b1d21" alt="Newest release"></a>
  <a href="https://github.com/RemDee13/NimbTray/releases"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/badges/downloads.svg" alt="Downloads of the installers"></a>
  <img src="https://img.shields.io/badge/macOS-14%2B-1b1d21?logo=apple&logoColor=white" alt="macOS 14 or newer">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-1b1d21" alt="Windows 10 or 11">
  <img src="https://img.shields.io/badge/Rust-no_Electron-1b1d21?logo=rust&logoColor=white" alt="Written in Rust, no Electron">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-1b1d21" alt="License: GPL-3.0-or-later"></a>
</p>

**Click the notch. Your music, your AI limits, today's calls and the link you copied an hour ago are there. Click anywhere else, and they are gone.**

NimbTray is a free, open-source panel that drops down from the top edge of your screen. It puts the small things you reach for all day in one place: a search that understands what is on your pictures, translation that works offline, a volume for every app, a clipboard with a memory, timers, notes, and what is left of your Claude, ChatGPT and Gemini plans. On a MacBook it lives behind the notch. On any other screen it is a small capsule at the top centre.

No account. No subscription. No telemetry. About 25 MB of memory while it waits for you, with its factory settings.

<p align="center">
  <img src="assets/readme/inside.svg" width="100%" alt="24 tools in one panel: search, translation, AI limits, AI usage, notifications, live island, music, volume per app, system load, ease load, speed test, keep awake, clipboard, file shelf, notes, text from screen, calendar, calculator, world time, timer and pomodoro, radial menu, emoji and GIFs, presenter mode, cleaning mode">
</p>

[Install in a minute](#install-in-a-minute) · [All tools, macOS and Windows](#every-tool-on-macos-and-windows) · [Performance](#so-light-you-forget-it-runs) · [Privacy](#what-you-do-stays-on-your-computer) · [FAQ](#questions-and-answers) · [Roadmap](docs/roadmap.md)

## Find anything with two keys

<table>
  <tr>
    <td width="50%"><img src="assets/readme/search.png" alt="Search window: the word pineapple has found a picture and a video with the minute in which it can be seen"></td>
    <td width="50%"><img src="assets/readme/translation.png" alt="Search window: translate hello to Greek, with the answer in large letters and buttons to listen to it and to copy it"></td>
  </tr>
</table>

Press **Option and Space** on a Mac, or **Ctrl, Alt and Space** on Windows, and type what you are after.

- **Photos and videos by what is in them.** "pineapple" finds the picture, and the video at the moment it appears. With one download of 119 MB, whole descriptions work too: "a person in a red coat by the sea".
- **Answers in the same line.** `120 usd in eur`, `15% of 4200 + 380`, the time in Tokyo, a quick fact from Wikipedia.
- **Translation without the internet.** "translate hello to Greek", and the answer is there to hear, copy or insert. macOS 26 knows 27 languages by itself, and 57 more packs can be downloaded for older versions and for Windows.
- **Files, text in documents, apps and settings.** One list, and you choose its order.

The search happens on your computer. Your pictures and documents are never sent anywhere.

## Know when your AI plan runs out, before it does

<table>
  <tr>
    <td width="50%"><img src="assets/readme/limits.png" alt="AI page: what is left of the Claude, ChatGPT and Gemini plans, with reset times, and the amount used today at API prices"></td>
    <td width="50%"><img src="assets/readme/usage.png" alt="AI page, usage: bars for seven days, the amount of one day at API prices, and the projects being worked on right now"></td>
  </tr>
</table>

Claude, ChatGPT and Gemini side by side: the percentage left, the time of the reset, and a scale that turns orange when you use the plan faster than it refills. While Claude Code or Codex works, the island counts the time, and it tells you when the answer is ready.

| Plan | Read through | Shown |
|---|---|---|
| Claude | [Claude Code](https://code.claude.com/docs) | Every limit your plan reports: 5 hours, a week, and single models |
| ChatGPT | [Codex](https://learn.chatgpt.com/docs/app-server) | Codex limits of your ChatGPT plan |
| Gemini | [Antigravity CLI](https://antigravity.google/docs/cli/commands/usage/) | Limits of each model group |

- **No passwords, tokens or cookies.** NimbTray asks the command-line tool you have already signed in to. It never opens credential files.
- **It costs nothing to look.** The tools answer without calling a model.
- **What the work was worth.** Tokens of Claude Code and Codex at API prices, by day, model and project, with 13 weeks of activity. The numbers come from logs that are already on your computer.

Every source and its limits are described in [AI plan limits](docs/ai-limits.md).

## Keep up without leaving your work

<table>
  <tr>
    <td width="50%"><img src="assets/readme/messages.png" alt="The latest notifications below the notch: a message from Anna, an answer of Claude and a mail, with what is left of three AI plans in one line above them"></td>
    <td width="50%"><img src="assets/readme/banner.png" alt="A message and a call as small drops of dark glass, with the icon of the app, a name and a text. The call has the buttons Decline and Answer"></td>
  </tr>
</table>

- **Notifications come out of the notch.** On a Mac those of all your apps arrive as a small drop of glass instead of a banner in the corner. Point at the notch to see the latest ones, press one to open it. Sound, length and quiet hours are yours to set, also for a single app.
- **The island shows what is going on:** the track, the timer, AI at work, keep awake. At rest it shows the time, the battery, or nothing at all.

## Tell your computer who is in charge

<table>
  <tr>
    <td width="50%"><img src="assets/readme/sound.png" alt="Sound page: a slider for every program that plays, the microphone with its level, and the devices"><br><b>A volume for every app.</b> Quiet music, loud call, each on the device you want. Up to 200% on a Mac.</td>
    <td width="50%"><img src="assets/readme/system.png" alt="System page: processor load by time and by core, memory, disk, network traffic and temperatures"><br><b>Everything about the load.</b> And one button that holds the background back when the computer gets slow.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/home.png" alt="Home page: current track with playback buttons, volume and brightness, quick buttons, keep awake, a running timer and a short view of AI limits"><br><b>Awake means awake.</b> For an hour, until six, or while AI works. On a MacBook also with the lid closed.</td>
    <td width="50%"><img src="assets/readme/speed.png" alt="Speed test: download, upload and latency, and what the connection is enough for"><br><b>A speed test that answers the question.</b> Not only numbers, also what the connection is enough for.</td>
  </tr>
</table>

## Small things, always at hand

<table>
  <tr>
    <td width="50%"><img src="assets/readme/clipboard.png" alt="Clipboard history page with search, text, links, images and files"><br><b>Clipboard history.</b> Text, links, pictures and files, with a search and pins. Off until you turn it on.</td>
    <td width="50%"><img src="assets/readme/shelf.png" alt="Shelf page holding a file, a folder, a link and a text"><br><b>File shelf.</b> Drop it at the top of the screen now, take it where you need it later.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/calendar.png" alt="Calendar page: a month with marks on the days, the events of one day, and a field for a new event in one line"><br><b>Calendar.</b> Today's events, a new one from a typed line, and a reminder with a button that joins the call.</td>
    <td width="50%"><img src="assets/readme/calculator.png" alt="Calculator page: 100 thousand baht in dollars with the answer in large digits, and favourite currencies below"><br><b>Calculator.</b> "100 thousand baht in dollars". 166 currencies and 13 kinds of units, typed as you would say it.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/world.png" alt="World time page: a dotted map with two places, and a clock for each with its working hours"><br><b>World time.</b> Who is awake now, and when both of you are. By city, country or phone code.</td>
    <td width="50%"><img src="assets/readme/timer.png" alt="Timer page with 18 minutes and 24 seconds left"><br><b>Timer, pomodoro and stopwatch.</b> They keep counting in the island when the panel is closed.</td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/readme/notes.png" alt="Notes page with a list of notes and an open note"><br><b>Notes.</b> Open, write, close. They save themselves, as plain text files that belong to you.</td>
    <td width="50%"><img src="assets/readme/wheel.png" alt="Radial menu around the pointer with emoji, a new note, keep awake, a timer, quick texts and the panel"><br><b>Radial menu.</b> Your apps, texts, links and emoji around the pointer. A tap with four fingers or a shortcut.</td>
  </tr>
</table>

There is more: **text from screen** copies the words out of any picture, video or window. **Presenter mode** shows your keys and clicks to the people who watch, and a held key turns the pointer into a dot of light or a spotlight. **Cleaning mode** lets you wipe the keyboard without writing a novel.

The pictures show the real interface with sample data. The background is drawn, and the picture at the top shows five pages at once.

## So light you forget it runs

| Measured on a MacBook Air M2 | Panel closed | Panel open |
|---|---|---|
| CPU, share of one core | 0.13% | 0.6% |
| Memory, helpers included | 24 MB | 32 MB |

macOS 27.2, while other programs kept the computer busy. Closed: version 0.4.0 with its factory settings, two minutes after the start, counted for four minutes on 30 December 2026. Open: a development build of 26 December. Every tool you add takes its share: with nearly all of them on, the closed panel used 54 MB. [All results, conditions and budgets](docs/performance.md).

- **Rust and [Slint](https://slint.dev), no Electron and no web engine.** The interface is compiled and redraws only when something changes.
- **It waits for events instead of asking around.** The few exceptions are [listed with reasons](docs/performance.md#allowed-background-timers).
- **What you switch off is off.** A tool without its switch runs no threads, timers or helpers.
- **A budget blocks a release.** More than 50 MB with the panel closed stops it.

## What you do stays on your computer

- **No account, analytics, telemetry or cloud.** There is nothing to sign up for.
- **Search, translation and text recognition run locally.** Nothing you type, copy or photograph is sent to make them work. A question to Wikipedia goes out only when you press Return on it.
- **Clipboard history is off at first,** and what password managers mark as secret is never stored.
- **The code is open,** so you do not have to take our word for it.

Once a day NimbTray asks GitHub for a new version, and one switch turns that off. Every other case in which it uses the network is in the [privacy rules](docs/privacy.md).

## Make it yours

<img src="assets/readme/themes.png" width="100%" alt="Four themes side by side: Night glass, Day glass, Ink and Paper">

<table>
  <tr>
    <td width="50%"><img src="assets/readme/settings.png" alt="Settings window, page Appearance: themes, accent colour, panel style, and sliders for the size of the panel and the transparency of the glass"><br><b>Every tool has its own page of settings,</b> and a search finds the right one.</td>
    <td width="50%"><img src="assets/readme/bar.png" alt="The icon in the menu bar with readings beside it: processor, memory, temperature, battery and network, as signs with numbers and in two lines"><br><b>Readings in the menu bar of a Mac.</b> As many as you like, or only the icon.</td>
  </tr>
</table>

Four themes, any accent colour, and sliders for the size of the panel and the transparency of the glass. The panel changes while you pull them. Choose which tools you see, in which order, and on which of your displays.

There are three styles. **Island** sits at the camera cutout, **Hidden** shows nothing until you need it, and **Wide** spreads across the screen:

<img src="assets/readme/wide.png" width="100%" alt="Wide style: music, volume, brightness, system readings and AI limits in one sheet across the screen">

The interface speaks 14 languages: English, German, Spanish, French, Italian, Polish, Portuguese, Turkish, Ukrainian, Russian, Thai, Chinese, Japanese and Korean. Most translations have not been read by a native speaker yet, and [corrections](https://github.com/RemDee13/NimbTray/issues) are welcome.

## Install in a minute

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

Now click the notch, or the top centre of the screen. That is all there is to learn.

NimbTray installs a new version after one press, or by itself if you turn that on. On Windows, version 0.4.2 and older only tell you about it, and you download it. [What an update sends](docs/updates.md#what-goes-out).

## Every tool, on macOS and Windows

| Tool | What it does | macOS | Windows |
|---|---|---|---|
| **Live island** | AI at work, music, a timer, keep awake. At rest the time, the battery or other values of your choice, or nothing. Several displays, your order | Yes | Yes |
| **Search** | Files, text in documents, apps, sums, money, the time in cities, every setting, questions to Wikipedia. Preview with the space bar on a Mac | Yes | Yes |
| **Pictures and videos by a description** | "a person in a red coat by the sea", with the second of the video | Yes | New |
| **Text and things on pictures** | One word finds what is written or seen there | Yes | Text, new |
| **Translation** | 27 languages by macOS 26 itself, 57 to download. Works offline | Yes | New |
| **AI plan limits** | Claude, ChatGPT and Gemini: percentage left, reset, and a warning when the plan runs out early | Yes | New |
| **AI usage** | Claude Code and Codex: amounts at API prices, current work, models, projects, 13 weeks | Yes | New |
| **Notifications** | Those of all apps on a Mac. AI answers, AI limits, the timer, keep awake and the battery everywhere | All apps | Its own |
| **Now playing** | Track, cover, play, pause, skip and the place in the track, for any player the system knows | Yes | Yes |
| **Volume and brightness** | Sliders and the choice of the output. On a Mac the island can take the place of the display of the system | Yes | Yes |
| **Volume per app** | A level and a device for every program, and a microphone that keeps its level | Up to 200%, macOS 14.4 | Up to 100%, new |
| **Quick buttons** | Microphone, output, timer, keep awake, screen off, light of the keys, dark appearance, Night Shift, lock, screenshot, your own programs | Yes | Some |
| **System** | Battery, processor, memory, disks, network and temperatures, read only while you look | Yes | No temperatures |
| **Ease load** | Which programs load the computer, one button that holds the background back, and force quit | Yes | New |
| **Speed test** | Download, upload, latency, and what they are enough for | Yes | No |
| **Menu bar readings** | Processor, memory, temperature, battery, network, disk, AI limits, timer | Yes | No |
| **Keep awake** | For a time, until an hour, while AI works or an app is open. Pauses on a low battery | Lid closed too | Lid open |
| **Clipboard history** | Text, links, images and files, with search and pins | Yes | Yes |
| **File shelf** | Files, links and text, dropped in or pasted | Yes | Yes |
| **Notes** | Tabs, autosave, plain files | Yes | Yes |
| **Text from screen** | Draw a rectangle, and its text is on the clipboard | Yes | No |
| **Calendar** | Holidays of 245 countries and territories, days of your own, and the events of all your calendars on a Mac | Yes | No events |
| **Calculator and converter** | "15% of 4200 + 380", "6 feet 2 inches in cm", 166 currencies, 13 kinds of units | Yes | Yes |
| **World time** | A map of time zones, two clocks, about 5,800 cities and every country calling code | Yes | New |
| **Timer, pomodoro, stopwatch** | From 1 minute to 3 hours, with pause and a sound at the end | Yes | Yes |
| **Radial menu** | Emoji, quick texts, apps, web pages, shortcuts and functions around the pointer | Four fingers or keys | Keys, new |
| **Emoji, GIFs, stickers** | A window of its own, GIFs and photos with your own free key | Yes | Emoji of the system |
| **Window layouts** | The window in front goes to a half, a third, a quarter, the middle or a place of your own, with keys, from the panel or from the radial menu | New | New |
| **Presenter mode** | Your keys and clicks on the display, with a dot or a spotlight while you hold a key | Yes | New |
| **Cleaning mode** | Keyboard and trackpad do nothing, displays go dark. Five presses of the space bar end it | New | New |
| **Shortcuts** | Your own keys for the panel and most tools | Yes | Yes |

**New** means that it is written and in the installer, but hardly anybody has used it there yet. If something is off, [tell us](https://github.com/RemDee13/NimbTray/issues). Limits of each system are in the [feature list](docs/features.md). **Planned:** screenshots with a crop, and a package for [Linux](docs/linux.md).

## Platforms

| System | State |
|---|---|
| macOS 14 or newer | Tested on macOS 27.2 with Apple silicon. Built for Intel too, not tried there yet |
| Windows 10 22H2 or 11 | Tested by hand on Windows 11, and by an automatic run that opens every page. Built for Windows 10 too, not tried there yet |
| Linux | Runs in automatic trials on five desktops. There is no package yet |

## Questions and answers

### What is NimbTray?

A free desktop panel for macOS and Windows at the top edge of the screen, around the MacBook notch if there is one. It opens with a click and holds more than 20 tools: search, translation, AI plan limits, music, a volume for every app, notifications, clipboard history, files, notes, calendar, calculator, timers and the state of the computer.

### Is NimbTray free?

Yes. It is free and open source under GPL-3.0-or-later. There is no account, subscription or paid tier.

### How can I see my Claude Code, Codex or Gemini limits on a Mac?

Install the tool of your service, sign in to it once, and open the Limits page in NimbTray. It shows the percentage left and the time until the reset.

### Does it need my password or an API key?

No. The service's own tool uses its own sign-in, and NimbTray reads its answer. If the tool gives none, NimbTray takes the last percentages that the Claude app or Codex saved on your computer, and shows their age.

### How can I see how many tokens Claude Code and Codex used?

Open the same page and scroll down. NimbTray adds up the tokens from the local logs of both tools by hour, day, model and project, with amounts at API prices. It is not a bill: a plan costs the same whatever the amount says. Conversation text is never shown, stored or logged.

### Does it show ChatGPT message limits?

No. ChatGPT values are the Codex limits of your plan. We found no local source for the message limits of ordinary chats.

### Does it work on a Mac without a notch?

It is designed to: a small capsule takes the place of the notch. So far it has been tested on one MacBook with a notch.

### Can I see my Mac notifications in the notch?

Yes. NimbTray takes the banners of macOS off the screen and shows them in the notch, whatever app they come from. Notification Center still keeps them all. It needs the Accessibility permission. The texts are kept in memory only, for a day unless you choose otherwise, and never leave your computer. An app whose banners are off in the system settings stays silent here too. It is one switch if you prefer the banners of macOS.

### Can it translate without an account or the internet?

Yes. Type "translate hello to Greek" into the search window. macOS 26 and newer translates between 27 languages by itself. 57 languages can be downloaded once, 26 to 90 MB each, also on older versions of macOS and on Windows, and then work offline. They are the models of [Firefox Translations](https://github.com/mozilla/firefox-translations-models).

### Can it find what is on my pictures and in my videos?

Yes. After you have pressed Start, NimbTray looks at the pictures and videos in the folders you choose. Then "pineapple" finds the picture, and the video with the second. It happens on your computer while you are away, and nothing is sent. For whole descriptions such as "a road along the ocean", in English or Russian, a model of 119 MB can be downloaded once. It is made from [SigLIP 2](https://huggingface.co/google/siglip2-base-patch32-256). On Windows the search for things needs that model, and it is new there.

### Can I set a different volume for each app on a Mac?

Yes, on macOS 14.4 or newer. Open the Sound page: every program that plays has a slider up to 200% and its own output device. macOS asks once for the permission to record system audio, because that is how the sound of one program can be changed. Nothing is recorded.

### Can it keep a MacBook awake with the lid closed?

Yes. Turn on Keep awake and allow the closed lid once. macOS asks for your password that one time, because the switch belongs to the system. It works on battery too, and a low battery pauses it until there is power.

### Does it collect data?

No. There is no telemetry, crash upload or cloud. Once a day NimbTray asks GitHub for a new version, and you can turn that off. Clipboard history is off by default and stays on your computer. [Read the privacy rules](docs/privacy.md).

### Is there a Windows version?

Yes, for Windows 10 22H2 and Windows 11, with an installer that needs no administrator rights. The [table above](#every-tool-on-macos-and-windows) shows which tools it has.

## Build it, change it

You need a Mac, [Rust](https://rustup.rs) 1.95 or newer and the Xcode command line tools.

```sh
git clone https://github.com/RemDee13/NimbTray.git
cd NimbTray
cargo run --release -p nimb-app
```

Ideas, bug reports and platform knowledge are welcome in [issues](https://github.com/RemDee13/NimbTray/issues). Start with [Contributing](CONTRIBUTING.md) and the [architecture](docs/architecture.md). Progress is in the [to-do list](docs/todo.md).

## Give the top of your screen a job

It takes a minute to install and one click to open. If it stays, a star helps others find it, and a coffee helps it move faster.

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="assets/readme/download.png" width="50%" alt="Download NimbTray for macOS 14 or newer, Windows 10 or 11"></a><a href="https://buymeacoffee.com/remdee13"><img src="assets/readme/coffee.png" width="50%" alt="Buy me a coffee"></a>
</p>

## License

[GPL-3.0-or-later](LICENSE). Copyright 2026 RemDee13. The macOS media helper includes [mediaremote-adapter](crates/nimb-media/vendor/mediaremote-adapter/LICENSE) under BSD-3-Clause.

Claude, ChatGPT, Codex, Gemini and Antigravity are trademarks of their owners. NimbTray is not affiliated with them.
