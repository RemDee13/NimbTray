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

The system layer exists in `nimb-controls` for macOS and Windows. The interface does not.

- One switch on Home. Choices: 30 minutes, 1 hour, 2 hours, until turned off.
- The panel shows the time left. The resting island shows a small mark while it is on.
- Option: let the display turn off while the computer keeps running.
- Option: stop when the battery falls below a level, 20% by default. Uses the battery events we already receive.
- Ends when the app quits, even after a crash, because the system releases the request.
- The end time is one single-shot timer, not a ticking one.

**Limit to state in the interface:** this prevents sleep from inactivity. A closed lid, the Sleep command and an empty battery still put the computer to sleep. Working with the lid closed needs administrator rights and a system-wide change, so it is a later idea with its own decision.

Later: turn on automatically while a chosen app runs, on mains power or with an external display.

## Readings (0.2, first part works now)

| Group | Shown | State |
|---|---|---|
| Processor | Total and per core, short graph | Total works on macOS |
| Memory | Used, total, pressure | Works on macOS |
| Disk | Used and free. Later: read and write speed | Used and free are collected, not shown |
| Network | Download and upload rate. Later: total since start, local address | Rates are collected, not shown |
| Temperatures | Processor, graphics | Collected on macOS, best effort, not shown |
| Graphics | Load | To research |
| Battery | Level, charging, time left. Later: health, cycles, temperature, power draw | Level works on macOS |
| Computer | Time since start | Planned |

- Sampling runs only while the numbers are visible, every 1 to 2 s.
- A reading the computer cannot give is hidden, not shown as zero.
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
