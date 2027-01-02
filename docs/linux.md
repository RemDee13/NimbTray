# Linux

Status: **stages 1 to 4 run in a trial without a display, nobody has used it on a real desktop yet.** The [packages](#packages) are written and were not started anywhere yet. What the [trial](#what-the-trial-has-shown) has not shown comes from the sources and documents of the desktops, and every line has to be seen before the [feature list](features.md) may say that it works.

## What a desktop allows

A program on X11 puts its windows where it wants. A program on Wayland cannot. There a panel needs the protocol [layer shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1), which KWin, Sway, Hyprland, niri, COSMIC, labwc and Wayfire have and GNOME does not. All of these can also show programs for X11, through XWayland.

Our window library offers neither a place nor a transparent background for a window on Wayland: `winit` ignores the position, and `softbuffer` draws without an alpha channel. On X11 it has both. So the first version is a program for X11 everywhere, and a window layer of our own for Wayland comes after it.

| | X11 | KDE Plasma 6, Wayland | Sway, Hyprland and others with layer shell | GNOME, Wayland |
|---|---|---|---|---|
| First, through X11 | directly | XWayland | XWayland, which has to be on | XWayland |
| Later | the same | layer shell | layer shell | stays with XWayland, this is the fallback |
| Capsule | top centre, below a bar of the desktop if there is one | the same | the same | below the top bar, because its middle has the clock |
| In front of other windows | yes, as a window of the type "dock" | yes | yes | yes |
| In front of an application in full screen | no | with layer shell | with layer shell | no |
| Opens by a press or by hover | yes | yes | yes | yes |
| A press outside closes it | yes | when the panel loses the keyboard, or with layer shell | only a press on a window of X11, until layer shell | when the panel loses the keyboard |
| Shortcuts | yes | yes, with the service of KDE for them | Sway: yes. The others: a command for the settings of the desktop | from GNOME 48 on. The user confirms them once |
| Icon in the bar | needs a tray that knows StatusNotifierItem | yes | with a bar such as Waybar | only with the AppIndicator extension, which Ubuntu brings along |
| Transparent background | with a compositor. Without one the corners are square | yes | yes | yes |
| Sharp on a display with 125% or 150% | yes | to be tried, surely with layer shell | often blurred until layer shell | to be tried |

KDE has stopped to keep [room beside panels for X11](https://bugs.kde.org/show_bug.cgi?id=515625). NimbTray never asks for room, so this does not matter.

## What the trial has shown

On 2027-01-01 a debug build ran on Ubuntu 26.04 in the [Linux trial](../.github/workflows/linux-trial.yml), on five desktops without a real display: **Openbox and i3 on X11, KWin 6.6, GNOME 50 and Sway 1.11 on Wayland through XWayland**. A program pressed and typed as a person would, and this went as it should on all five:

- The capsule stands at the upper edge in the middle, and on GNOME below the top bar. It never takes the keyboard.
- A press opens the panel right below it, also the second time. Escape and a press elsewhere close it, and the other window gets the keyboard back.
- A note is written and kept. The calculator counts.
- The timer rings 0.2 s after its end at most, and its banner takes no keyboard.
- The search finds an application by its `.desktop` file and starts it, finds a file by its name, and asks the file manager to show it. Without a file manager the folder opens.
- The settings open and stay open.
- Nobody uses it: 0.00 to 0.01 s of the processor in 20 s.

On 2027-01-02 the same five desktops had stage 2:

- **Icon.** It comes when a bar starts after NimbTray, goes with it and comes back with the next one. A press opens the panel, the menu opens the settings. The bar was a small program of the trial, not that of the desktop.
- **Music.** Title, artist, cover and time of a player, also in the capsule. Pause, play and next reach it.
- **Light and dark.** The settings change their colours with the desktop.
- **Choosing a file.** The window of the portal opens, and the chosen program becomes a quick button. All five had the window of GTK.
- **Keep awake.** logind holds the computer as long as it is on, lets it go afterwards, and also when NimbTray was killed. It comes by itself when an AI tool works. A virtual lid was closed on all but GNOME: with "Keep awake" nothing happened, without it logind reacted. The session manager of GNOME, which NimbTray asks as well, was not there.
- **Battery.** A virtual one of the kernel, with UPower and without it. The warning at 15% waited until the locked screen was open again.
- **Programs.** A program that takes a whole core is at the top of the list. With a limit of 5% it got 1.99 to 2.01 s of four cores in 10 s, which is 5%. Without the limit it was as fast as before. "Ease" moved it to one core of four and back.
- A panel that is open from the start closes by a press elsewhere.

Only on Openbox: the capsule goes below a bar that comes later and back again, and all pages and settings were looked at in Russian.

**Keys and the clipboard** came with stage 3, on the same day and the same five desktops:

- **Shortcuts** open the clipboard history, the radial menu and the emoji while another program has the keyboard. GNOME asked in its own window, once for each change, and showed our names for them.
- **The command** `nimbtray --act wheel` opens the radial menu and closes it again. A wrong name says which ones there are.
- **Pasting.** An entry of the history, a saved text with Russian letters, accents and an emoji, an emoji from the window and a moving sticker went into a text field of another program, and nothing else did. Afterwards the clipboard had what it had before. GNOME asked for remote control at the first of them and not again.
- **The place.** The radial menu opened exactly around the pointer.
- **Ctrl+V** puts a copied text on the shelf.
- **Keep awake while an application is open** begins with the application and ends with it.

Only on X11, where the trial can change the keyboard: with a Russian layout the shortcuts, a saved text and Ctrl+V in the panel work as before.

**Sound and translations** came with stage 4, on the same day and the same five desktops. The sound had no card, so nobody heard it, and `pactl` told what had become of it:

- **Volume.** It comes to an open panel as soon as a server of the sound starts, and so does the microphone. The slider changes it, a change elsewhere moves the slider, and after a restart of the server both still work.
- **Outputs.** Another one is picked in the panel. A program that plays goes along, also when the output was changed elsewhere.
- **Single programs.** One became quieter, silent and heard again, went to another output and came back to that of everything.
- **The microphone** goes off and on.
- **The bell** of the timer reaches the server.
- **Auto relief.** A program with more work than the computer can do kept its speed in front. Behind another window it went to one core of four, in front again it had all of them back. GNOME on Wayland does not tell who is in front, so nothing was held back there, as intended.

Only on Openbox: a language was downloaded from our releases and translated a text in the search.

The first trial of this stage found two faults that are repaired: a program stayed on the old output after the output of everything had changed, and the button of the microphone stayed pale when the sound started after the panel was opened.

**Less is known about Sway.** It does not tell X11 who has the keyboard, so nobody could ask there whether the panel has it. Escape came through Sway and closed the panel. Letters came through X11: when they came through Sway, all of them reached the panel, but X11 read them by the keyboard layout before. So a change of the layout while the panel is open has to be tried.

**Not seen anywhere:** a press on a window of Wayland itself, a display with a scale, several displays, opening by hover, things dragged to the shelf, a start at login, a second keyboard layout on Wayland, pasting into a terminal, GIFs and pictures from the internet, another microphone and its level, and everything in the [list below](#how-it-is-tried-without-a-linux-computer) that no such trial can show.

**Missing for a user:** without a bar for icons NimbTray ends with the button in the settings.

**Needed beside the program:** `libxkbcommon-x11.so.0`. Without it the program ends at launch, and Ubuntu with GNOME, Sway or Openbox alone does not bring it along. The package is called `libxkbcommon-x11-0`.

## Modules

**Was used in the trial:** notes, calculator, timer with its ring, banners without a sound, settings, both languages, search for applications and names of files, showing a file in its folder.

**Works by its code,** not tried yet:

- Units and currencies, world time, phone codes, holidays and own days. Their pages open
- Stopwatch, themes, start at login
- AI plan limits, and the sums of the AI usage
- Search: pages and buttons of NimbTray, sums, Wikipedia
- Shelf: dropping files in, opening them

**Needs work.** All of it says "not supported" today, and the log calls that an error at every start:

| Module | How | Stage |
|---|---|---|
| Dragging things out of the shelf | X11: the drag and drop protocol. Wayland: with our own window layer | 5 |
| Search by a description of a picture | our model, with pictures read by our own decoder | later |
| Cleaning mode, presenter mode, window layouts | X11 only | later |
| Speed test | provider not chosen, as on Windows | later |
| External displays | DDC/CI over i2c. The user needs the rights for it | later |
| Calendar events | no service that every desktop has | later |

**Not possible:**

| What | Where | Why | The nearest thing |
|---|---|---|---|
| Never keeping copies from a chosen application | Wayland | Nobody tells who has copied something | Copies that are marked as private are still left out |
| Pressing keys in other programs without a question | KDE and GNOME on Wayland | No program may send keys to another one without the permission for remote control | The question comes once, with the first text. After a no the text goes into the clipboard, and the user pastes it |
| Seeing keys and clicks, cleaning mode | Wayland | The same | None |
| Moving windows of other programs | Wayland | The same | The shortcuts of the desktop |
| Notifications of other applications in the island | KDE and GNOME | One program is the notification service, and there it is the desktop | On Sway and Hyprland NimbTray could be that service |
| Four fingers on the touchpad | everywhere | Needs the rights to read input devices | A shortcut |
| Text of a picture | everywhere | The system has no reader | A library such as Tesseract, as a decision of its own |

## The computer

What stage 2 does, and what it cannot do.

**Icon in the bar.** The desktop draws it and its menu. It appears as soon as something shows icons of programs, also when a bar starts later than NimbTray or starts again. Where nobody shows icons the switch for it is not there. GNOME needs the AppIndicator extension, which Ubuntu brings along.

**Keep awake.**

- GNOME asks only its own session, KDE and the others ask logind. NimbTray asks whoever decides, and the request ends together with NimbTray, also after a crash. No administrator is needed.
- With the lid closed it goes on, if the user sits at the computer. Somebody who is connected from far away may not decide about the lid, and then the row says "Sleeps with the lid closed".
- While it is on, the command "Sleep" of KDE asks for the password of an administrator, because that is how logind protects a request.
- On Sway and the like the display is turned off by a program such as `swayidle`, which asks nobody on X11. There the computer stays awake, and the display goes dark until stage 5.
- "While these apps are open" looks every ten seconds which programs run, and only when the user has chosen some. The kernel tells nobody without special rights when a program starts. An application is known by its entry in the menu of the desktop, and a program without one by the name of its file.

**Battery.** UPower tells of every change. Where it is not installed, the kernel tells of the charger, and the charge is read once a minute.

**Brightness.** The built-in display, through logind and without more rights. On a driver with many steps the lowest level is 1%, because 0 turns the light off.

**Readings.** Processor, memory, disks, network and temperatures come from `/proc` and `/sys`. Nothing runs for them while nobody looks.

**Programs.**

- The list, the limits in percent, "Show", "Close" and "Force quit" are the same as on macOS.
- "Ease" moves a program to the small cores, or to a quarter of them where all are alike, and lets its work with the disk wait. A lower priority would be simpler, but only an administrator can take it back. A program that has chosen its cores itself is left alone.
- Which program is in front tells the X server, Sway over its socket, and KDE through a small script that NimbTray gives to its window manager when it needs to know. GNOME under Wayland tells nobody, and neither do Hyprland and others. There a program with a lasting limit keeps it also while the user works with it. "Show" is missing for windows of Wayland.
- "Ease load" and auto relief hold back neither the program in front nor one that plays a sound or listens. Where nobody tells who is in front they are not offered.

**Music.** Every player that speaks MPRIS, which browsers do as well. A cover is shown if it is a file of up to 16 MB. Covers with an address on the internet are not loaded, because NimbTray asks no server that the user has not chosen.

**Dark appearance and files.** The portal of the desktop tells which appearance the user wants, and shows its window for files. Without a portal `zenity` or `kdialog` show one, and without them the path is typed.

**Locked screen.** Banners wait until logind hears that the screen is open again. GNOME and KDE tell it. `swaylock`, `i3lock` and others do not, and there banners come as if nobody had locked it.

**Icons** of applications and files come from the theme of the desktop, as PNG or SVG.

## Keys and the clipboard

What stage 3 does, and what it cannot do.

**Shortcuts.** Who tells NimbTray about them depends on the desktop:

| Desktop | Who | What the user does |
|---|---|---|
| Every one on X11 | the X server | nothing |
| Sway | Sway, over its own socket. Keys that its settings use already count as taken | nothing |
| KDE on Wayland | the service of KDE that all its programs use. The keys are in the settings of the system as well | nothing |
| GNOME 48 and newer | the portal for shortcuts | confirms the keys in a window of the desktop, once for each change |
| Hyprland, older GNOME, labwc and others | nobody | copies a command from the row of the shortcut with "Copy the command", and gives it to a key in the settings of the desktop |

The command is `nimbtray --act wheel`, with the other names in `nimbtray --act help`. It tells the program that runs already, and works on every desktop. Keys belong to their places on the keyboard, so another language changes nothing.

On GNOME a shortcut acts when it is let go. GNOME hides that moment from all windows, so a panel that had the keyboard already would write the letter again and again.

**Clipboard history.** On X11 and on GNOME the X server tells of every copy: GNOME hands on those of Wayland. On KDE, Sway, Hyprland and others the compositor does, over [data control](https://wayland.app/protocols/ext-data-control-v1). Nothing looks at the clipboard in between. Passwords that a manager marks as such are left out everywhere.

**Typing and pasting into other programs.**

| Desktop | How |
|---|---|
| Every one on X11 | XTest. Spare keys learn the letters that the keyboard does not have, so the clipboard is not touched |
| Sway, Hyprland and others with a [virtual keyboard](https://wayland.app/protocols/virtual-keyboard-unstable-v1) | the same with a keyboard that exists only for a moment |
| KDE and GNOME on Wayland | the portal for remote control. A text goes over the clipboard, which has its content back after 1.5 s |

- The portal asks the user at the first paste and not before. With a yes it gives NimbTray a key for the next time, which is kept in the private file `typing` of the data folder. The session is closed after every paste, because the desktop shows a sign for remote control as long as it is open. GNOME leaves the sign there for a few seconds more.
- After a no the text goes into the clipboard.
- Terminals paste with Ctrl+Shift+V. Where nobody tells which program is in front, such as on GNOME under Wayland, a terminal gets Ctrl+V, and the user pastes by hand.

**Radial menu and emoji** open at the pointer. Under Wayland X11 knows the pointer only over its own windows. So for a moment a window that nobody can see covers everything, and the compositor tells where the pointer is.

**Emoji** are drawn by Pango and Cairo with the font for emoji of the system. Both are loaded when the window opens for the first time, and they are not part of NimbTray. Without them or without such a font the tab for emoji does not open.

**GIFs** move with our own reader. **WebP** stands still.

**Stickers** go as pictures, also into a program that takes no files. One that moves goes as a file and as a GIF. A field that takes only texts gets nothing, and not the path of the file.

## Sound

What stage 4 does, and what it cannot do.

NimbTray speaks the protocol of PulseAudio. PipeWire understands it as well, through `pipewire-pulse`, which every distribution with PipeWire brings along for its programs. So one way serves both, without a library and without anything to install. One thread sleeps until the server tells of a change. Without a server the volume is not there, and appears as soon as one starts.

- **Volume and outputs** are those of the desktop, with the same numbers. An output is named after what is plugged in, such as "Headphones".
- **Single programs** are louder, quieter or silent, up to 150% as in the mixers of the desktops, and play on another output. The system remembers it. What a browser plays is one program, whichever page it comes from.
- **The microphone** is turned off for all programs, every one that is there and every one that is plugged in later. One that was off before stays off afterwards.
- **Sounds of the desktop** and those of NimbTray are not in the list.
- **The bell** of the timer is made by NimbTray itself, because not every desktop has sounds. It plays as a sound of the system, so a desktop that is told to be quiet can hold it back.
- **Calls.** Nothing stops a program from being changed during a call, as on Windows.
- **The sound settings** open on GNOME, KDE, Cinnamon and MATE, and elsewhere in `pavucontrol`, if it is there.

## Translations

The downloaded languages are the same as [everywhere](translation.md). Linux has no service that knows the language of a text, so NimbTray goes by the letters: "translate" and a text in Latin letters are taken for English, as long as the text does not name its language. The names of the languages come from ICU, which nearly every desktop has for its own programs. Without it they are in English. There is no voice that reads a translation.

## Libraries

The Linux build already contains the first three, because our window library uses them. Using them ourselves adds no download and almost nothing to the program.

| Library | Licence | For | Instead of | New crates | Advice |
|---|---|---|---|---|---|
| `x11rb` 0.13 | MIT or Apache-2.0 | Type of the window, place below a bar, presses outside, later keys and clipboard | Our own protocol code | none | yes, stage 1 |
| `libc` 0.2 | MIT or Apache-2.0 | The alarm | A thread that wakes up again and again | none | yes, stage 1 |
| `zbus` 5 | MIT | Battery, lid, brightness, music, portals, the lock of the screen, the folder of a file | Starting `busctl` for each question, or the C library of D-Bus | none | yes, stage 1 |
| `ksni` 0.3, as a switch of Slint | Unlicense | Icon in the bar | About 600 lines of our own | 5 small ones: `ksni`, `arc-swap`, `crossbeam-queue`, `pastey`, `task-local` | yes, stage 2. The licence is a new one for our list and fits the GPL |
| `wayland-client` 0.31, `wayland-protocols` 0.32, `wayland-protocols-wlr` and `wayland-protocols-misc` 0.3 | MIT | Clipboard and keys on Wayland | Starting `wl-copy` and `wtype`, which many systems do not have | none | yes, stage 3 |
| Pango and Cairo, if the system has them | LGPL | Emoji in colour | A library that reads fonts for emoji | none, they are only loaded | yes, stage 3 |
| `smithay-client-toolkit` 0.20 and `wayland-protocols-wlr` | MIT | Our own windows on Wayland | Ready crates for Slint and layer shell. The best known one calls itself not ready and draws with the graphics card | none, other parts of them | yes, stage 5 |
| ICU, if the system has it | Unicode-3.0 | Names of languages | A list of our own in every language | none, it is only loaded | yes, stage 4 |
| `pipewire-rs`, or a client for PulseAudio | MIT | Sound | About 1,700 lines of our own for the protocol, see the [decision log](decision-log.md) | the first one needs the C headers for a build | no |

No GTK and no Qt: each of them would be larger than NimbTray.

## Packages

What stage 6 does. Both packages are for 64-bit Intel and AMD processors and hold the same files.

| | AppImage | `.deb` |
|---|---|---|
| For | every distribution, without installing | Ubuntu, Debian, Mint and others that are made of them |
| Starts after | "Allow to run as a program" in the file manager, or `chmod +x` | `sudo apt install ./NimbTray-…-linux-x64.deb`, then from the menu of programs |
| A new version | NimbTray replaces the file, see [Updates](updates.md#linux) | the release page, because a package belongs to the package manager |
| What is missing | libraries for windows are inside, and used only where the system has none | comes along, also `curl` |
| Is removed by | deleting the file | `sudo apt remove nimbtray` |

Settings, notes and history stay in `~/.local/share/nimbtray` in both cases.

- **The oldest system** has version 2.35 of the C library: Ubuntu 22.04, Debian 12, Mint 21, Fedora 36 and everything later. The packages are built on Ubuntu 22.04 for that, and the build stops if the program needs something newer. Distributions with another C library, such as Alpine, are not supported.
- **`curl`** is not part of every distribution. Without it there are no updates, languages, rates, holidays and GIFs, and NimbTray says "curl is not installed" at these places.
- **An AppImage** is a small program with an image of a disk behind it. At every start it mounts the image and runs NimbTray from there. That needs `fusermount3`, which nearly every distribution has. Without it, `--appimage-extract-and-run` unpacks everything for one start.
- **The switch "Start with the system"** names the AppImage itself. If the file was moved or has another name, the next start by hand writes the new place down.
- **Other programs do not hear of the AppImage.** NimbTray takes the variables `APPIMAGE` and `APPDIR` away before it starts anything. An application that updates itself could otherwise take our file for its own. In the same way NimbTray believes them only when it really runs from that image.
- **The beginning of the AppImage** is the [runtime](https://github.com/AppImage/type2-runtime) of the AppImage project, release 20251108. Its SHA-256 is fixed in `xtask/src/linux.rs`, so no other one gets in.

Not made: a repository for `apt`, which would need a server and a key of its own, Flatpak and Snap, whose sandboxes keep programs from placing windows, pasting and seeing other programs, and packages for ARM.

## How it is tried without a Linux computer

The workflow "Linux trial" is started by hand, in the way of `windows-trial.yml`, on `ubuntu-26.04` of GitHub, which is free for public repositories. One job builds the program. Then each desktop gets a job for the basics, one for what needs services of the desktop, one for what needs those of the system, one for keys and the clipboard and one for the sound. They start the program, press and type as a person would, fail if something did not go as it should, and keep pictures of the screen for 7 days:

| Job | Desktop | Pictures by |
|---|---|---|
| Openbox, i3 | Xvfb with the window manager and a compositor | the X server |
| KDE | `kwin_wayland --virtual --xwayland` | the X server, every window alone. KWin takes no pictures without a graphics card, so what is transparent is black there |
| Sway | Sway without a display | `grim` |
| GNOME | `gnome-shell --headless --virtual-monitor` | the screenshot interface of GNOME in its mode for tests |

The first two have to pass. The others show what XWayland is worth, and do not stop the workflow.

The packages have jobs of their own. They are installed, started and removed in containers of Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora, Arch and openSUSE, once more without the libraries that a desktop may not have, and without `curl`. A trial build replaces itself with a next version on the oldest and the newest Ubuntu, with everything that can go wrong on the way, see [Updates](updates.md#linux). Started with `packages` in the field `only`, the workflow does nothing else.

Everything runs in a session of its own, as after a login. The kernel plays a battery, the trial plays a lid, a bar for icons, a player of music and a program with a text field. Keys that have to reach the desktop itself come from a virtual keyboard on Sway, from the shell on GNOME and from the portal on KDE. On GNOME the trial also presses the buttons in the questions of the desktop. KDE gets its yes beforehand, so nobody has seen its question yet.

The sound has no card there. Two outputs and a microphone exist only for programs, and `pactl` tells what has become of them. Openbox has PulseAudio in the way its authors ship it, where a loud program moves the volume of the whole output. The others have PipeWire.

**It cannot show** a real display with its scale, a graphics card, a real laptop, the brightness, sound that somebody hears, sleep, other keyboards and input methods, the whole session of a desktop with its settings, and whether it feels right.

## What a person has to try

Before every sentence in the README that says "works on Linux", somebody has to sit at a real computer, with KDE and with GNOME on Wayland, on a laptop if possible. The packages for that come from the workflow "Packages", started by hand.

1. **The capsule** stands at the top centre and is sharp, also with a scale of 125% or 150%. With a second display it is where the pointer is.
2. **The panel** opens by a press and closes by a press elsewhere: on the empty desktop, in a program of Wayland such as the file manager, and on the bar.
3. **The icon** is in the bar. Its menu opens the panel and the settings, and quits.
4. **Keep awake** for longer than the desktop waits before it darkens the display. Then with the lid closed. Then turn it off while the lid is closed: the computer has to fall asleep.
5. **The battery** shows the same as the desktop, also right after the charger is connected.
6. **The brightness** follows the slider, and the slider follows the keys.
7. **Music** of a browser and of a player: title, cover, pause, next.
8. **Programs:** a busy one is at the top of the list. "25%" slows it down, "No limit" gives everything back.
9. **Dark and light** in the settings of the desktop change NimbTray with "Change with the system".
10. **Choosing a file** shows the window of the desktop.
11. **Lock the screen** and let a battery warning or a finished answer of an AI tool come. It has to wait until the screen is open.

12. **Shortcuts** for the history, the radial menu and the emoji, from a program of Wayland and with every keyboard layout that is in use. GNOME asks once.
13. **Pasting** an entry of the history, a saved text, an emoji, a sticker and a GIF: into a browser, a messenger, an office program and a terminal. KDE and GNOME ask at the first one. Then once more with "No", when the text has to be in the clipboard.
14. **The radial menu** opens where the pointer is, also on the second display and with a scale.
15. **The volume** is the same as in the bar of the desktop, also with its keys. Plug headphones in and out: the name changes, and the sound goes where the desktop sends it.
16. **Single programs:** a browser with music and a player. One quieter, one silent, one on another output. Then start them again: it has to be as before.
17. **The microphone** off, in a call: nobody hears anything, and the program sees it as well. Then a headset with its own microphone is plugged in: still nobody.
18. **The bell** of the timer is heard, and sounds pleasant.
19. **Auto relief:** something heavy in the background, such as a build, and a window in front that stays quick. Music goes on without a gap.

Please send the distribution, the desktop with its version, Wayland or X11, and the file `nimbtray.log` from `~/.local/share/nimbtray`.

## Stages

Each one is useful alone and ends with a report and pictures.

1. **First start, X11.** Done, see [above](#what-the-trial-has-shown). The capsule stands at the top, the panel opens and closes, the settings open. Notes, calculator, world time, holidays, timer with its ring, search of applications and files. The trial workflow. Pictures from KDE, Sway and GNOME through XWayland for information.
2. **The computer.** Done, see [above](#what-the-trial-has-shown). Icon, keep awake, battery, brightness, readings, programs, music, dark appearance, choosing files.
3. **Keys and clipboard.** Done, see [above](#what-the-trial-has-shown). Shortcuts, clipboard history, radial menu, emoji, pasting, each as far as the desktop allows it.
4. **Sound** and translations. Done, see [above](#what-the-trial-has-shown).
5. **Our own windows on Wayland** with layer shell, for KDE and the others that have it: sharp at every scale, in front of full screen, several displays. This is about as much code as the window layer for macOS. If a person finds nothing wrong with XWayland on KDE and Sway, it can move behind the packages.
6. **Packages.** Written, see [above](#packages), and still to be tried. AppImage that updates itself, and `.deb`. `curl` is not part of every distribution: the `.deb` asks for it, and the AppImage says so where it is missing.

The first package needs stages 1 to 4 and 6, and the exit criteria of the [roadmap](roadmap.md): KDE on Wayland, one compositor of the wlroots family and X11 pass, and the fallback for GNOME is described here.
