# Linux

Status: **a plan. Nobody has run NimbTray on Linux yet.** Until now its code is only compiled there. What is written here about the desktops comes from their sources and documents, and every line has to be seen in a trial before the [feature list](features.md) may say that it works.

## What a desktop allows

A program on X11 puts its windows where it wants. A program on Wayland cannot. There a panel needs the protocol [layer shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1), which KWin, Sway, Hyprland, niri, COSMIC, labwc and Wayfire have and GNOME does not. All of these can also show programs for X11, through XWayland.

Our window library offers neither a place nor a transparent background for a window on Wayland: `winit` ignores the position, and `softbuffer` draws without an alpha channel. On X11 it has both. So the first version is a program for X11 everywhere, and a window layer of our own for Wayland comes after it.

| | X11 | KDE Plasma 6, Wayland | Sway, Hyprland and others with layer shell | GNOME, Wayland |
|---|---|---|---|---|
| First, through X11 | directly | XWayland | XWayland, which has to be on | XWayland |
| Later | the same | layer shell | layer shell | stays with XWayland, this is the fallback |
| Capsule | top centre, below a bar of the desktop if there is one | the same | the same | below the top bar, because its middle has the clock |
| In front of other windows | yes, as a window of the type "dock" | yes, in the source of KWin 6 | to be tried | to be tried |
| In front of an application in full screen | no | with layer shell | with layer shell | no |
| Opens by a press or by hover | yes | yes | yes | yes |
| A press outside closes it | yes | when the panel loses the keyboard, or with layer shell | the same | when the panel loses the keyboard |
| Shortcuts | yes | the portal for global shortcuts. The user confirms them once | Hyprland: the portal. Sway: the user puts a command of NimbTray into the settings of Sway | the portal, from GNOME 48 on |
| Icon in the bar | needs a tray that knows StatusNotifierItem | yes | with a bar such as Waybar | only with the AppIndicator extension, which Ubuntu brings along |
| Transparent background | with a compositor. Without one the corners are square | yes | yes | yes |
| Sharp on a display with 125% or 150% | yes | to be tried, surely with layer shell | often blurred until layer shell | to be tried |

KDE has stopped to keep [room beside panels for X11](https://bugs.kde.org/show_bug.cgi?id=515625). NimbTray never asks for room, so this does not matter.

## Modules

**Works by its code,** not run yet:

- Notes, calculator with units and currencies, world time, phone codes, holidays and own days
- Stopwatch, settings, both languages, themes, start at login, the log
- Banners of our own, without a sound
- AI plan limits, and the sums of the AI usage
- Search: pages and buttons of NimbTray, sums, Wikipedia, names of files
- Shelf: dropping files in, opening them

**Needs work.** All of it says "not supported" today:

| Module | How | Stage |
|---|---|---|
| Timer | Counts, but never rings. Needs an alarm that also counts while the computer sleeps, `timerfd` | 1 |
| Applications in the search | `.desktop` files, names in the language of the user | 1 |
| Show a file in its folder | D-Bus, `org.freedesktop.FileManager1` | 1 |
| Icon in the bar | StatusNotifierItem | 2 |
| Keep awake, also with the lid closed | an inhibitor of logind, which needs no administrator | 2 |
| Battery | UPower | 2 |
| Brightness of the built-in display | logind and `/sys/class/backlight` | 2 |
| Processor, memory, disks, network, temperatures | `/proc`, `/sys`, hwmon | 2 |
| Programs with their load, ease, limit | `/proc`, `SIGSTOP` and `SIGCONT` as on macOS, lower priority. The priority cannot be raised again without an administrator, so "ease" may need control groups | 2 |
| Music | MPRIS over D-Bus | 2 |
| Dark appearance, choosing files | desktop portal | 2 |
| Live state of the AI tools | `inotify` | 2 |
| Quiet while the screen is locked | logind | 2 |
| Shortcuts | X11: key grabs. Wayland: portal, or a command for the settings of the desktop | 3 |
| Clipboard history | X11: an event of XFixes. KDE, Sway, Hyprland: [data control](https://wayland.app/protocols/ext-data-control-v1) | 3 |
| Typing and pasting into other programs, radial menu, emoji, GIFs, stickers | X11: XTest. Wayland: see below | 3 |
| Volume, outputs, microphone, single programs, sounds of NimbTray | PipeWire | 4 |
| Icons of files and pictures of covers | theme folders and our own decoder | 2 and 4 |
| Downloaded languages for translations | the engine is not bound to a system. Needs only to be let in and tried | 4 |
| Dragging things out of the shelf | X11: the drag and drop protocol. Wayland: with our own window layer | 5 |
| Search by a description of a picture | our model, with pictures read by our own decoder | later |
| Cleaning mode, presenter mode, window layouts | X11 only | later |
| Speed test | provider not chosen, as on Windows | later |
| External displays | DDC/CI over i2c. The user needs the rights for it | later |
| Calendar events | no service that every desktop has | later |

**Not possible:**

| What | Where | Why | The nearest thing |
|---|---|---|---|
| Clipboard history in the background | GNOME on Wayland | The system shows the clipboard only to the window with the keyboard | To be tried: GNOME hands copies on to X11, so XWayland may see them. Otherwise a button that takes the current copy |
| Pressing keys in other programs | Wayland | No program may send keys to another one. The portal for remote control can do it after a question | The text goes into the clipboard, and the user pastes it |
| Seeing keys and clicks, cleaning mode | Wayland | The same | None |
| Moving windows of other programs | Wayland | The same | The shortcuts of the desktop |
| Notifications of other applications in the island | KDE and GNOME | One program is the notification service, and there it is the desktop | On Sway and Hyprland NimbTray could be that service |
| Four fingers on the touchpad | everywhere | Needs the rights to read input devices | A shortcut |
| Text of a picture | everywhere | The system has no reader | A library such as Tesseract, as a decision of its own |

## Libraries

The Linux build already contains the first three, because our window library uses them. Using them ourselves adds no download and almost nothing to the program.

| Library | Licence | For | Instead of | New crates | Advice |
|---|---|---|---|---|---|
| `x11rb` 0.13 | MIT or Apache-2.0 | Type of the window, place below a bar, presses outside, later keys and clipboard | Our own protocol code | none | yes, stage 1 |
| `libc` 0.2 | MIT or Apache-2.0 | The alarm | A thread that wakes up again and again | none | yes, stage 1 |
| `zbus` 5 | MIT | Battery, lid, brightness, music, portals, the folder of a file | Starting `busctl` for each question, or the C library of D-Bus | none | yes, stage 1 |
| `ksni` 0.3, as a switch of Slint | Unlicense | Icon in the bar | About 600 lines of our own | 5 small ones: `ksni`, `arc-swap`, `crossbeam-queue`, `pastey`, `task-local` | yes, stage 2. The licence is a new one for our list and fits the GPL |
| `smithay-client-toolkit` 0.20 and `wayland-protocols-wlr` | MIT | Our own windows on Wayland | Ready crates for Slint and layer shell. The best known one calls itself not ready and draws with the graphics card | none, other parts of them | yes, stage 5 |
| PipeWire | to be chosen | Volume | | | Decided before stage 4, with numbers. `pipewire-rs` needs the C headers for a build |

No GTK and no Qt: each of them would be larger than NimbTray.

## How it is tried without a Linux computer

A workflow "Linux trial" that is started by hand, in the way of `windows-trial.yml`, on `ubuntu-26.04` of GitHub, which is free for public repositories. One job builds the program. Then one job for each desktop starts it, presses and types as a person would, fails if something did not go as it should, and keeps pictures of the screen for 7 days:

| Job | Desktop | Pictures by |
|---|---|---|
| X11 | Xvfb with Openbox and a compositor | the X server |
| KDE | `kwin_wayland --virtual --xwayland` | the screenshot interface of KWin, whose question can be switched off for tests |
| Sway | Sway without a display | `grim` |
| GNOME | `gnome-shell --headless --virtual-monitor` | the screenshot interface of GNOME in its mode for tests |

Only the first one has to pass for stage 1. The others show early what XWayland is worth.

**It cannot show** a real display with its scale, a graphics card, a laptop with battery, lid and brightness, sound that somebody hears, sleep, other keyboards and input methods, the whole session of a desktop with its settings, and whether it feels right.

**A person with a real desktop is needed** after stage 2 for KDE and GNOME on Wayland, on a laptop if possible, and before every sentence in the README that says "works on Linux". A list such as [testing on Windows](windows-testing.md) will be written for that.

## Stages

Each one is useful alone and ends with a report and pictures.

1. **First start, X11.** The capsule stands at the top, the panel opens and closes, the settings open. Notes, calculator, world time, holidays, timer with its ring, search of applications and files. The trial workflow. Pictures from KDE, Sway and GNOME through XWayland for information.
2. **The computer.** Icon, keep awake, battery, brightness, readings, programs, music, dark appearance, choosing files.
3. **Keys and clipboard.** Shortcuts, clipboard history, radial menu, emoji, pasting, each as far as the desktop allows it.
4. **Sound** and translations.
5. **Our own windows on Wayland** with layer shell, for KDE and the others that have it: sharp at every scale, in front of full screen, several displays. This is about as much code as the window layer for macOS. If a person finds nothing wrong with XWayland on KDE and Sway, it can move behind the packages.
6. **Packages.** AppImage that updates itself, and `.deb`. `curl` is not part of every distribution: the `.deb` asks for it, and the AppImage says so where it is missing.

Version 0.5 needs stages 1 to 4 and 6, and the exit criteria of the [roadmap](roadmap.md): KDE on Wayland, one compositor of the wlroots family and X11 pass, and the fallback for GNOME is described here.
