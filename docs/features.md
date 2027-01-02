# Features and platform feasibility

Status: **first version released**. Music, master volume, built-in display brightness, battery, processor, memory, disk, network, temperatures, AI limits of Claude, ChatGPT and Gemini, usage of Claude Code and Codex, timer, clipboard history, shelf, notes, keep awake, notifications, the output switcher and the radial menu work on macOS, checked on one M2 MacBook Air. What still needs a person to try it is in the [list of open work](todo.md). The rest of the table is design. NimbTray was also tested by hand on a Windows 11 computer. "Not tried" in the column for Windows marks a function without a report of its own. Behaviour of each module is in the [functional specification](functional-spec.md).

Legend: ✅ public API, expected to work · ⚠️ works with limits, a private API or only on some hardware · ❌ not planned, the OS offers no reasonable way

## Core (0.1)

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| Shell: island, hidden, wide | ✅ AppKit window | ✅ Win32 window | ⚠️ layer-shell; GNOME Wayland needs a fallback | none |
| Open by hover, click, hotkey | ✅ | ✅ | ⚠️ click and hotkey work in the trial. Without a service for keys, as on Hyprland, the user gives a command to the keys | none. GNOME on Wayland asks once for each change |
| Now playing and transport | ⚠️ private MediaRemote through a helper | ✅ System Media Transport Controls | ✅ MPRIS, works in the trial. No covers from the internet | none |
| Applications that play sound without a track | ✅ Core Audio, 14.2+ | ✅ audio sessions, not done yet | ✅ PipeWire and PulseAudio, works in the trial | none |
| Radial menu with a shortcut | ✅ | ✅ opens in the trial on a Windows machine, not used by a person yet | ✅ works in the trial | Accessibility on macOS, and remote control on KDE and GNOME with Wayland, only to type and to press keys |
| Radial menu with four fingers | ✅ gesture events | ❌ no public API that sees the touchpad from outside | ❌ | Accessibility on macOS |
| Emoji in a window of our own | ✅ | ❌ not done yet, the window of the system opens, also with a shortcut | ✅ works in the trial, with Pango and a font for emoji of the system | the same. Without it a press copies |
| GIFs from Giphy and pictures from Pexels, with a key of the user | ✅ | ❌ not done yet | ⚠️ written, not tried yet | the same |
| Stickers of the user in sets | ✅ | ❌ not done yet | ✅ works in the trial | the same |
| Stickers that macOS keeps | ❌ no public API | ❌ | ❌ | |
| Icon with a menu in the bar | ✅ | ✅ | ⚠️ works in the trial, where the desktop shows icons of programs | none |
| Readings beside that icon | ✅ status item of AppKit, time left from IOKit | ❌ not done yet, the notification area has only small icons | ❌ not done yet | none |
| Master volume and mute | ✅ Core Audio | ✅ WASAPI | ✅ PipeWire and PulseAudio, works in the trial | none |
| Only the island shows the volume and the brightness | ✅ event tap | ❌ not done yet | ❌ not done yet | Accessibility on macOS |
| Built-in display brightness | ⚠️ private DisplayServices | ⚠️ WMI, laptops only | ✅ logind | none |
| External display brightness | ⚠️ DDC/CI through a private API | ⚠️ DDC/CI, if the monitor supports it | ⚠️ DDC/CI over i2c | i2c access on Linux |
| Timer and stopwatch | ✅ | ✅ | ✅ | none |
| Own notifications | ✅ | ✅ not tried | ⚠️ not tried | none |
| Notifications of all applications in the island | ✅ Accessibility API, reads and moves the banner of the system | Later, `UserNotificationListener` needs a package identity | Later, the notification service of D-Bus | Accessibility on macOS |
| An own sound for them | ✅ the volume of the alerts through `osascript` | ❌ | ❌ | none |
| Turn the display off with a button | ✅ `pmset displaysleepnow`, not tried by a person | ❌ not done yet | ❌ not done yet | none |
| Choice and level of the microphone | ✅ Core Audio, where the microphone has a level | ✅ WASAPI and the undocumented policy interface, not tried | ⚠️ PipeWire and PulseAudio, not tried. Off and on works in the trial | none |
| More volume for the microphone than it gives | ❌ needs a driver | ❌ only where its driver offers it, not done yet | ✅ PipeWire, not done yet | |
| See that a Focus mode is on | ⚠️ the item in the menu bar, without the name of the mode | ❌ | ❌ | Accessibility on macOS |
| Take away the plate of macOS for a Focus mode | ❌ it is no window of its own | ❌ | ❌ | |
| Light of the keys | ⚠️ private `KeyboardBrightnessClient` in CoreBrightness, read on a real Mac, not changed yet | ❌ not done yet | ❌ not done yet | none |
| Dark appearance with a button | ⚠️ private `SLSSetAppearanceThemeLegacy` in SkyLight, the state was read, not changed yet | ❌ not done yet | ❌ not done yet | none |
| Night Shift with a button | ⚠️ private `CBBlueLightClient` in CoreBrightness, read on a real Mac, not changed yet | ❌ not done yet | ❌ not done yet | none |
| Screenshot with a button | ✅ presses the keys of the system, not tried by a person | ❌ not done yet | ❌ not done yet | Accessibility on macOS |
| Cleaning mode: no key, click or gesture reaches a program, and the displays are black | ✅ event tap, except for the power button | ✅ low-level hooks, except for Ctrl+Alt+Del, not tried | Later | Accessibility on macOS |
| Presenter mode: keys, clicks and a pointer for the audience | ✅ event tap that only listens | ✅ low-level hooks, works in the trial on a Windows machine. Not for programs that run as administrator | Later | Accessibility on macOS |
| Lock with a button | ✅ the entry in the menu with the apple, not tried by a person | ❌ not done yet | ❌ not done yet | Accessibility on macOS |
| Do Not Disturb with a button | ⚠️ only with keys that the user has chosen for it in macOS, not tried by a person | ❌ | ❌ | Accessibility on macOS |
| Battery | ✅ IOKit | ✅ power status API | ✅ UPower | none |
| Start with the system | ✅ SMAppService | ✅ Run key, not tried by a person | ✅ autostart folder, not tried | none, but macOS may show a message and has a switch of its own |
| Keep awake | ✅ IOKit power assertion | ✅ not tried | ✅ | none |
| Keep awake with the lid closed | ✅ `pmset disablesleep`, tried with a real lid | Later, through the lid action of the power plan | Later, through a logind inhibitor | an administrator once |
| [AI usage](ai-limits.md#usage) of Claude Code and Codex: amounts, current work, models, projects, activity | ✅ | ✅ not tried | ✅ not tried | none |
| [AI plan limits](ai-limits.md): Claude, ChatGPT, Gemini | ⚠️ needs each service's own tool, signed in | ⚠️ same, not tried | ⚠️ same, not tried | none expected |

## System and sound (0.2)

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| CPU, memory, disk, network | ✅ | ✅ not tried | ✅ works in the trial | none |
| Temperatures | ⚠️ private sensors, best effort | ❌ no driver-free API that covers most PCs | ✅ hwmon | none |
| Internet speed test | ✅ built-in `networkQuality`, the kind of the network from the Network library | ⚠️ provider not chosen | ⚠️ provider not chosen | none |
| Programs with their load and memory | ✅ `proc_pid_rusage`, `proc_pidinfo`, own processes only | ✅ not tried | ✅ `/proc`, works in the trial | none |
| Ease a program | ⚠️ `setpriority` with the background class, described by Apple only for `taskpolicy` | ✅ EcoQoS, not tried | ⚠️ fewer cores and a disk that waits, works in the trial | none |
| A percentage for a program | ✅ `SIGSTOP` and `SIGCONT`, not for programs from a terminal | ❌ not done yet, a job object could do it | ✅ the same, works in the trial | none |
| Auto relief | ✅ | ✅ not tried | ✅ works in the trial, not on GNOME with Wayland, which does not tell who is in front | none |
| Volume of single programs | ⚠️ Core Audio process taps, 14.4+ | ✅ audio sessions, up to 100%, not tried | ✅ PipeWire and PulseAudio, up to 150%. Quieter and silent work in the trial | System Audio Recording on macOS |
| Device of single programs | ⚠️ the same, not on devices with a microphone of their own | ⚠️ undocumented `IAudioPolicyConfigFactory`, not tried. Without it a button opens the mixer of Windows | ✅ PipeWire and PulseAudio, works in the trial | the same |
| Output switcher | ✅ | ⚠️ undocumented policy interface, not tried | ✅ PipeWire and PulseAudio, works in the trial | none |

macOS has no setting for the volume of a program. The module takes the sound of the program, mutes the original and plays it at a new level. It therefore costs processor time while such a program plays, and starts only for programs whose level or device is not the usual one. Sound that a process of the system plays for a program, as for Safari, is found with the private function `responsibility_get_pid_responsible_for_pid`. Without it such a sound belongs to no program, and everything else works.

## Clipboard, shelf, notes (0.3)

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| Clipboard history: text, images, files | ⚠️ no change event, needs a slow poll | ✅ clipboard listener | ⚠️ text works in the trial, pictures and files only in the tests | possible paste prompt on macOS |
| Paste as plain text | ✅ | ✅ | ⚠️ not tried by itself, pasting works in the trial | Accessibility on macOS, remote control on KDE and GNOME with Wayland |
| Text of a picture | ✅ Vision | ❌ not yet, the system has a reader | ❌ | none |
| Text of a part of the screen | ✅ the cross of the system, then Vision | ❌ not yet | ❌ | Accessibility on macOS, to press the keys of the system |
| Shelf: drop files in | ✅ | ✅ | ✅ | none |
| Shelf: drag files out | ✅ native drag source | ✅ native drag source | ⚠️ | none |
| Notes with autosave | ✅ | ✅ | ✅ | none |
| Calculator with units and currencies | ✅ | ✅ not run there yet | ✅ | none |
| Calendar: events of all accounts, writing them, reminder with "Join" | ✅ EventKit | ❌ not done yet, needs a package identity | ❌ not done yet, no common service | Calendars on macOS |
| Holidays of any country, own days | ✅ public files of Google | ✅ not tried | ✅ not tried | none |

## World time

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| Time in two places, map of the zones, search | ✅ | ✅ with the zones of its own library, opens in the trial on a Windows machine, not used by a person yet | ✅ same files as on macOS, not run | none |
| Country of a phone number | ✅ | ✅ not tried | ✅ not run | none |

## Search

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| Window: sums, time, pages and buttons of NimbTray | ✅ | ✅ sums and pages work in the trial on a Windows machine | ✅ not run | none |
| Applications | ✅ | ✅ works in the trial on a Windows machine | ❌ not done yet | none |
| Questions to Wikipedia and Wikidata | ✅ | ✅ not run there yet | ✅ not run | none |
| Translation | ✅ by macOS 26 and newer, and in 57 languages that can be downloaded | ✅ in 57 languages that can be downloaded, not run there yet | ✅ in 57 languages that can be downloaded, one of them works in the trial | none, Accessibility on macOS to insert it |
| Files by their name | ✅ | ✅ works in the trial on a Windows machine | ✅ not run | the folders on macOS |
| Text in documents | ✅ index of the system | ✅ index of the system, not run there yet | ❌ | Full Disk Access on macOS |
| Text on pictures | ✅ Vision | ✅ OCR of the system, not run there yet | ❌ | the folders on macOS |
| Things on pictures, things and text in videos | ✅ Vision and AVFoundation | ❌ things need a model | ❌ | the folders on macOS |
| Preview of a document or a video | ✅ Quick Look and AVFoundation | ❌ not yet | ❌ | none |

## Windows, capture (0.4)

| Feature | macOS | Windows | Linux (no package yet) | Permission |
|---|---|---|---|---|
| [Window layouts](functional-spec.md#window-layouts) | ✅ Accessibility API | ✅ Win32, not run there yet | ⚠️ X11 only, ❌ on Wayland | Accessibility on macOS |
| Screenshot: area, window, screen | ✅ ScreenCaptureKit | ✅ Windows Graphics Capture | ⚠️ desktop portal | Screen Recording on macOS |

v1 screenshots save to a file or the clipboard, with a simple crop. An annotation editor comes later.

## Module contract

Every module can be switched off in settings. A disabled module holds no OS subscriptions, threads, timers or child processes. Default set: Core only. The rest is offered on first launch.
