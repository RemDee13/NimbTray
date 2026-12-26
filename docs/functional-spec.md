# Functional specification

What each module does, and what we leave out to keep it simple. Platform limits are in [features.md](features.md), order of work in the [roadmap](roadmap.md).

Behaviour, texts and layout here are our own, see the [rule about original work](../CONTRIBUTING.md#original-work-only).

## Priorities

1. **AI plan limits:** Claude, ChatGPT, Gemini.
2. **Keep awake.**
3. **Readings and internet speed test.**
4. Everything else, in roadmap order.

## What "simpler" means

- One panel. No second menu with the same controls.
- Each module works with its defaults. At most five options per module in settings.
- One way to do each thing, plus an optional hotkey.
- No mascots, icon pickers or decorative animation.

## AI plan limits (0.1)

Remaining share, reset time and whether the plan lasts at the current pace, for each service. Under it, what Claude Code and Codex used on this computer: amounts at API prices, current work, models, projects and activity. Full specification: [ai-limits.md](ai-limits.md).

## Keep awake (0.1)

Works on macOS. The Windows code is type-checked only.

- One row on Home: a switch and the choices 30 minutes, 1 hour, 2 hours, ∞ and "Until…". The switch means until turned off. Picking a time starts it from now, also while another one runs.
- "Until…" starts with the first full or half hour after the running end, or after an hour. Two controls replace the choices: how long, and until what time (24-hour clock). They show the same end, so changing one changes the other. A press moves it to the next multiple of 5 minutes. Holding the button goes on, and after about 1.5 seconds in steps of 30. The end is at most a day away. Turning the row off brings the choices back.
- The row shows the time left, refreshed once a minute and only while the panel is open. The resting island has a small cup while it is on. On a display with a camera cutout the island then reaches 30 points beyond the camera on both sides, and the cup is on the right.
- Option: the display may turn off while the computer keeps running. Off by default.
- Option: stop on a low battery, below 10%, 20% or 30%, or never. 20% by default. It counts only without mains power. The row then says why it is off, and it cannot be turned on again until there is power or another level.
- The end is a moment of the wall clock. If the computer slept past it, it is over when the computer wakes up.
- It starts switched off after every launch. It ends when the app quits, even after a crash, because the system releases the request.
- The module can be switched off like any other. Then the row is gone and nothing is held.

**Limit stated in the interface:** this prevents sleep from inactivity. On a computer with a battery the row and the settings say "Sleeps with the lid closed". The Sleep command and an empty battery also still work. Working with the lid closed needs administrator rights and a system-wide change, so it is a later idea with its own decision.

Later: turn on automatically while a chosen app runs, on mains power or with an external display.

## Readings (0.2, first part works now)

They have a page of their own. The row at the top of the panel shows battery, processor and memory, and a press on it opens the page. One switch in the settings turns the page, its tab and the processor and memory in the row off.

| Group | Shown | State |
|---|---|---|
| Processor | Total and per core, short graph | Works on macOS |
| Memory | Used, total, pressure: normal, raised or high | Works on macOS |
| Disk | Used and free on the system disk. Later: read and write speed | Works on macOS |
| Network | Download and upload rate, short graph. Later: total since start, local address | Works on macOS |
| Temperatures | Processor, graphics | Works on macOS, best effort, checked on an M2 only |
| Graphics | Load | To research |
| Battery | Level, charging, time left. Later: health, cycles, temperature, power draw | Level works on macOS |
| Computer | Time since start | Planned |

- Sampling runs only while the numbers are visible, every 2 s. Disk, network, cores and temperatures are read only while the page is in front.
- The graphs cover up to four minutes. They are kept in memory and start empty each time the panel opens.
- The network graph shows what is sent above the middle and what is received below it, on one scale. It fills up from 20 KB/s, so silence looks like silence.
- A reading the computer cannot give is hidden, not shown as zero.
- Free disk space is what programs can use right now, the same number as in `df`. Finder shows more, because it counts files that macOS may delete. Sizes of disks use the units of the system's own file manager.
- Orange means that something runs out: the highest memory pressure, a disk with less than 10% and less than 25 GB free, a temperature from 95 °C. The reasons are in the [decision log](decision-log.md).
- Later: apps using the most processor time or memory, and alerts for load, heat, disk space and battery. Alerts need background work, so each is off by default and needs a line in [performance.md](performance.md).

## Internet speed test (0.2)

- Runs only when the user presses the button. Can be cancelled.
- Shows download and upload in Mbit/s, delay in ms and the time of the test.
- macOS: the built-in `networkQuality -c -M 12`. Tried by hand on 2026-12-26: it finished in 12 s and returned all the values.
- Windows and Linux: provider not chosen. It needs a decision, because it adds a network service.

**It uses a lot of data.** That one run transferred about 830 MB on a fast connection. The first run explains this and asks. On a connection the system marks as metered or low-data, it asks every time.

A disk speed test is a later idea: it writes large files, so it wears the drive.

## Sound (0.1 and 0.2)

- Now: master volume and mute. Next: choose the output device.
- 0.2: volume per app, mute the microphone everywhere.
- Later: output per app, preferred devices, volume above 100%.

## Displays

- Now: built-in brightness on macOS. Next: external monitors where the hardware allows it.
- Later: keyboard light, dimming below the monitor's minimum.

## Music and island

- Now: track, cover, playback buttons. Later: queue and lyrics. Lyrics need a network source and a decision.
- The resting island shows one thing, chosen by the user: nothing, music, battery or the tightest AI limit. A running timer or keep-awake session takes priority.
- Later: calendar, finished downloads, low battery in headphones and mice.

## Timer (0.1)

Countdown, stopwatch and a notification at the end. Later: focus sessions.

## Clipboard, shelf, notes (0.3)

- History with search and pins, plain-text paste, exclusions, automatic cleanup.
- Files and text parked on the shelf and dragged out again.
- Notes in tabs with autosave.
- Later: remove tracking parameters from copied links, text abbreviations that expand.

## Windows, capture, search (0.4)

- Window layouts by hotkey. Screenshot of an area, window or screen. Launcher with calculator.
- A new screenshot waits on the island for a few seconds and can be dragged straight into another app.
- Later: annotation, text and QR code recognition, colour picker, screen recording, camera check before a call.
- Later: quick actions such as dark mode, empty trash, eject drives and lock.

## Considered and not in 1.0

| Group | Examples | Why |
|---|---|---|
| Mouse and keyboard changes | Scroll direction, smooth scrolling, key remapping, extra buttons | Needs to watch all input, with a high cost in trust and stability |
| Window manager extras | App switcher with previews, dock previews, green-button behaviour | Needs constant screen access and depends on private system details |
| Replacing parts of the system | Taskbar, Start menu, Alt+Tab | A failure would leave the user without a basic tool. NimbTray only adds a panel |
| App maintenance | Uninstaller, cleaner, package manager, app updates | Can delete user data. Belongs in a separate tool |
| Process and port tools | Force quit, open ports | Readings come first |
| Fan control | Manual speed | Can damage hardware, needs a privileged helper |
| Media conversion | Compress video, make GIFs | Large dependencies, not a panel task |
| Entertainment | Mascot, animated bars | Works against the battery goal |

A group can come back if users ask for it. It then needs an entry in the [decision log](decision-log.md).
