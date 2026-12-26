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
- The row shows the time left, refreshed once a minute and only while the panel is open. The resting island has a small cup while it is on. On a display with a camera cutout the island then reaches beyond the camera on both sides, and the cup is on the right.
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
- On macOS an application that plays sound without telling the system what it is, such as a messenger or a game, appears with its icon and name once the sound has lasted for 1.5 s. It has no buttons, because it listens to none. A track that plays comes first, then such an application, then a paused track.
- **What is going on** has the island for itself: a small sign on the left and one short value on the right. In this order:
  1. A countdown with the time left.
  2. A question that Claude Code, Codex or Antigravity works on. The value is the time since it was asked or the tokens written so far, whichever the user picks. Of several questions the oldest is shown.
  3. Music that plays: the cover and moving bars.
- **Volume and brightness** take the place of everything else for 1.6 s when somebody changes them with the keyboard or in the system: a sign and the number on the left, and on the right the level, drawn in the way that is chosen for the AI limits. The island grows for it and shrinks again. The light sensor alone does not cause this. The settings can switch it off. The display of the system itself still appears.
- When two things go on, the sign of the second stands beside the first. More signs would not fit.
- **Otherwise** each side shows what the user has picked for it: nothing, the time, the battery, the network speed, the processor load or the memory.
- The island is as wide as the widest value of its kind, so it stays still while the digits change. Both sides are equally wide, so the camera stays in the middle.
- With the click trigger, the pointer on the island for 0.3 s lets the details hang below: every question with its project, tokens and time, the music, and the AI limits with the time until the reset. A press on a question opens the AI page, a press on a load or the network opens the system page.
- The "Hidden" and "Wide" styles have no values.
- **Place.** A camera holds the island: on such a display it is always behind it. Everywhere else it is a capsule in the middle of the upper edge, and the settings also offer left, right and a free place.
- A press of two seconds takes the capsule off its place, wherever it is. It gives way slowly, jumps back with a light rim and follows the pointer until it is let go. The upper edge and the middle attract it. A shorter press opens the panel as usual.
- The panel opens below the capsule, or above it when there is no room below.
- The other two styles show no values, and nothing is measured for them.

## Icon in the bar

- An icon in the menu bar of macOS and in the notification area of Windows. Its menu opens the panel, keeps the computer awake, opens the settings and quits. On Windows a left click opens the panel at once.
- On by default, with a switch under "General". Linux: later, because it needs one more library.
- Later: calendar, finished downloads, low battery in headphones and mice.

## Timer (0.1)

Works on macOS. The Windows code is type-checked only.

- One countdown, in one row on Home below Keep awake. Only the narrowest panel, on a display less than 432 points wide, needs two lines for it.
- A press on 5, 10, 25 or 60 minutes starts it. Next to them is a length of one's own, from 1 minute to 8 hours. A press moves it by a minute. Holding the button goes on, and after about 1.5 seconds in steps of 5. The button at the end of the row starts it. This length is kept, also after a restart, and the four others do not change it.
- While it runs, the row shows the time left and has buttons for one more minute, stop and pause. The button that starts, pauses and goes on is always in the same place. The digits have fixed places, so nothing moves when they change.
- At the end the row says "Time is up", until the panel was closed or another page opened after showing it, or until 10 minutes have passed. The next one can be started right away.
- At the end there is an alert sound of the system, at the volume that is set for alerts. Option: no sound.
- The end is a moment of the wall clock. If the computer slept past it, it ends when the computer wakes up. The timer does not keep the computer awake.
- A countdown ends with the app and is not stored.
- The module can be switched off like any other. A running countdown then stops without a sound.

Later: focus sessions. Several timers and a stopwatch are not planned.

## Clipboard, shelf, notes (0.3)

- History with search and pins, plain-text paste, exclusions, automatic cleanup.
- Files, web links and text parked on the shelf and dragged out again.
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
