<p align="center">
  <a href="https://github.com/RemDee13/NimbTray"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/npm.png" width="100%" alt="npx nimbtray: the panel open under the MacBook notch, with music, volume, brightness, keep awake, a timer and what is left of the Claude, ChatGPT and Gemini plans"></a>
</p>

<p align="center">
  <a href="https://github.com/RemDee13/NimbTray/releases/latest"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/download.png" width="50%" alt="Download NimbTray for macOS 14 or newer, Windows 10 or 11"></a><a href="https://buymeacoffee.com/remdee13"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/coffee.png" width="50%" alt="Buy me a coffee"></a>
</p>

# NimbTray

**A free panel that drops down from the top edge of your screen.** What is left of your Claude, ChatGPT and Gemini plans, a search for everything on your computer, translations, music, volume, timers, clipboard history, notes and the state of your computer, one click away. Written in Rust, without Electron, and open source.

## Try it

```sh
npx nimbtray
```

The terminal is free again at once, and NimbTray keeps running. Click the notch, or the top centre of the screen, and the panel opens. Click anywhere else and it closes.

## Keep it

```sh
npm install --global nimbtray
nimbtray
```

| To | Do this |
|---|---|
| Start it | `nimbtray` |
| Start it with the computer | Settings → General → **Start with the system** |
| Update it | `npm install --global nimbtray@latest` |
| Quit it | The icon in the menu bar or the notification area → **Quit** |
| Remove it | Quit it, then `npm uninstall --global nimbtray` |

## What it does

<table>
  <tr>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/search.png" alt="Search window: the word pineapple has found a picture and a video with the minute in which it can be seen"><br><b>Search.</b> Files, applications, sums, and what is on your pictures and videos.</td>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/translation.png" alt="Search window: translate hello to Greek, with the answer in large letters and buttons to listen to it and to copy it"><br><b>Translation.</b> In the same window, on your computer.</td>
  </tr>
  <tr>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/limits.png" alt="AI page: what is left of the Claude, ChatGPT and Gemini plans, with reset times"><br><b>AI limits.</b> What is left of each plan and when it resets.</td>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/usage.png" alt="AI page, usage: bars for seven days and the amount of one day at API prices"><br><b>AI usage.</b> What Claude Code and Codex have used, at API prices.</td>
  </tr>
  <tr>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/system.png" alt="System page: processor, memory, disk, network traffic and temperatures"><br><b>System.</b> Processor, memory, disk, network and temperatures.</td>
    <td width="50%"><img src="https://raw.githubusercontent.com/RemDee13/NimbTray/main/assets/readme/clipboard.png" alt="Clipboard history with search, text, links, images and files"><br><b>Clipboard.</b> Searchable history. Off until you turn it on.</td>
  </tr>
</table>

There is also a volume for every single program, a timer with pomodoro, a switch that keeps the computer awake, a shelf for files and a page for notes. On a Mac the notifications of all apps can come out of the notch, and a radial menu opens around the pointer. [Everything it does](https://github.com/RemDee13/NimbTray#features).

The pictures show the real interface on macOS with sample data.

## Works on

| System | State |
|---|---|
| macOS 14 or newer, Apple silicon | Tested on macOS 27.2 |
| macOS 14 or newer, Intel | Built, not tried on a real computer yet |
| Windows 10 22H2 or 11, 64-bit | Tested on Windows 11. Not tried on Windows 10 yet |

Node.js 18 or newer is needed for the command only. The program itself does not use it.

## What gets installed

- **No install script,** and nothing is downloaded later unless you press for it, such as a language for translations. npm fetches this small package and the one with the program for your system.
- **No Node.js in the background.** The command starts the program and ends.
- **Built in the open.** GitHub builds and publishes every version, and npm shows the commit it came from.
- **No account, telemetry or cloud.** Once a day NimbTray asks GitHub for a new version, and you can turn that off. [Privacy](https://github.com/RemDee13/NimbTray/blob/main/docs/privacy.md).

## Links

[GitHub](https://github.com/RemDee13/NimbTray) · [What is new](https://github.com/RemDee13/NimbTray/blob/main/CHANGELOG.md) · [Questions](https://github.com/RemDee13/NimbTray#faq) · [Report a problem](https://github.com/RemDee13/NimbTray/issues) · [GPL-3.0-or-later](https://github.com/RemDee13/NimbTray/blob/main/LICENSE)

Claude, ChatGPT, Codex and Gemini are trademarks of their owners. NimbTray is not affiliated with them.
