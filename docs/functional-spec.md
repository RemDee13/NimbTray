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
- One way to do each thing, plus an optional shortcut and a place on the [radial menu](#radial-menu-01).
- No mascots, icon pickers or decorative animation.

## AI plan limits (0.1)

Remaining share, reset time and whether the plan lasts at the current pace, for each service. Under it, what Claude Code and Codex used on this computer: amounts at API prices, current work, models, projects and activity. Full specification: [ai-limits.md](ai-limits.md).

## Keep awake (0.1)

Works on macOS. The Windows code is type-checked only.

- One row on Home: a switch and the choices 30 minutes, 1 hour, 2 hours, ∞ and "Until…". The switch means until turned off. Picking a time starts it from now, also while another one runs.
- "Until…" starts with the first full or half hour after the running end, or after an hour. Two controls replace the choices: how long, and until what time (24-hour clock). They show the same end, so changing one changes the other. A press moves it to the next multiple of 5 minutes. Holding the button goes on, and after about 1.5 seconds in steps of 30. The end is at most a day away. Turning the row off brings the choices back.
- The row shows the time left, refreshed once a minute and only while the panel is open. The resting island has a small cup while it is on. On a display with a camera cutout the island then reaches beyond the camera on both sides, and the cup is on the right.
- Option: the display may turn off while the computer keeps running. Off by default.
- Option: stop on a low battery, below 10%, 20%, 30% or a typed number, or never. 20% by default. It counts only without mains power. The row then says why it is off, and it cannot be turned on again until there is power or another level.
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

- Now: master volume, mute and the output device. Beside the volume on Home a button with headphones opens the list of devices, with the volume above it. The button is there only when the computer has more than one output. Works on macOS. The Windows code is type-checked only.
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
- **Volume and brightness** take the place of everything else for 1.6 s when somebody changes them with the keyboard or in the system: a sign and the number on the left, and on the right the level, drawn in the way that is chosen for the AI limits. The island grows for it and shrinks again. The light sensor alone does not cause this. The settings can switch it off.
- **Instead of the display of the system:** on macOS NimbTray can take the keys for the volume and the brightness, so that only the island shows the level. This needs the Accessibility permission and has a switch, which is on. Without the permission, a silent notification with the button "Allow" asks for it 2 s after the start, and once more after the first change of a level. Once it is answered or closed by hand, it does not come back. The permission works within a second, without a restart. Steps are the same sixteen, and Option and Shift together make them four times smaller. In full screen, where the island is not visible, and for an output without a volume of its own, the keys stay with the system.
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

- An icon in the menu bar of macOS and in the notification area of Windows. On Windows a left click opens the panel at once, and a right click opens a menu of the system.
- On macOS a press opens our own menu under the icon, in the look of the panel. At the top are two large switches, "Keep awake" and "Notifications", then "Open NimbTray" with its shortcut, "Radial menu" and the update, and at the bottom "Settings" and "Quit". Escape, a press outside or a second press on the icon closes it. Tab and Return work.
- "Notifications" switches all of them off and brings back the size that was chosen before.
- On by default, with a switch under "General". Linux: later, because it needs one more library.
- Later: calendar, finished downloads, low battery in headphones and mice.

## Radial menu (0.1)

Works on macOS. The Windows code is type-checked only.

- Drops of glass in a circle around the pointer, with the name of the chosen one in the middle. The direction of the pointer chooses, so it does not have to reach the drop. A press runs it. The middle, a press outside or Escape closes the menu.
- **Opens** with a tap of four fingers on the trackpad of a Mac, with a shortcut that the user sets, or from the menu of the icon. A second tap closes it. Fingers that move, stay longer than 0.35 s or do not come together within 0.15 s do nothing.
- **What it can hold,** up to ten things in any order: emoji, quick texts, the panel, AI limits, timer, clipboard, shelf, notes, keep awake, settings, any application or file, any web page and any shortcut. At first: emoji, quick texts, notes, timer, keep awake and the panel. A module that is off is left out.
- **Emoji** opens the window of the system for them, in the application in front.
- **Quick texts** turns the menu into a list. A press on a text types it into the application in front. Nothing goes through the clipboard. A line break is typed as Shift and Return, so that a messenger does not send the message.
- Everything is set on the page "Radial menu" of the settings, which shows the menu as it will look.
- The tap, emoji, quick texts and shortcuts need the Accessibility permission on macOS.

## Shortcuts (0.1)

- One shortcut for the panel and one for the radial menu, both empty at first. A press on the field records the next keys. Escape leaves it as it was, and the cross removes the shortcut.
- A shortcut needs Control, Option or Command, or has to be a function key. If another application holds the keys, the row says so.

## Start with the system (0.1)

- A switch under "General", off at first. The system keeps the answer, so a change made there shows up here as well.
- macOS may show a message about it. If the user has switched NimbTray off in the system settings, the switch becomes the button "Allow", which opens that page.
- The row is not there while NimbTray runs from the disk image.

## About, and what is new (0.1)

- The page "About" has the version, a large button for a donation, and what is new in this version, in the language of the interface. The button opens the donation page in the browser.
- The first start after an update opens this page once. It then lists all versions since the last one that ran. In full screen it waits until that ends. The first start after an installation shows nothing.

## Timer, pomodoro, stopwatch (0.1)

Works on macOS. The Windows code is type-checked only.

They have a page of their own with everything in one place, and a short row on Home below Keep awake. One of the three runs at a time.

- The page has the three modes by name, the time in large digits, the scale of minutes, a field for a number that is typed, the breaks and sessions of the pomodoro, and a switch for the sound. While something runs, a line shows how much of it is left.
- The row on Home has the same modes, scale and buttons without the fields. Only the narrowest panel, on a display less than 432 points wide, needs two lines for it.

- At rest, three signs on Home choose between the timer, the pomodoro and the stopwatch. The chosen one has its name beside it where there is room. What was started last is chosen again, also after a restart.
- The length of the timer, or of one focus session, is chosen on a scale of minutes that moves under a mark, from 1 minute to 3 hours. It can be dragged, scrolled with two fingers or a wheel, moved with the arrow keys, or pressed at a minute. What is chosen is lit. On the page it can also be typed.
- One button starts, pauses and goes on, always in the same place. Beside it is the time, in grey while nothing runs.
- While something runs, the row says what it is, and has buttons for one more minute and for stop. The stopwatch has only the stop, which also sets it to zero. The digits have fixed places, so nothing moves when they change.
- **Pomodoro:** focus sessions with short breaks between them and a long break after the last one. The parts follow each other by themselves, each with one sound. The row says "Focus 2/4", "Break" or "Long break". The length of a session, of both breaks and the number of sessions can be typed on the page, up to 180 minutes and 20 sessions. The settings have the same fields with a few usual numbers beside them.
- At the end of the timer and of the whole pomodoro the row says "Time is up", until the panel was closed or another page opened after showing it, or until 10 minutes have passed. The next one can be started right away.
- The sound is an alert sound of the system, at the volume that is set for alerts. At the end it comes again every 4 seconds until Home or the page of the timer is opened, for 5 minutes at most. If one of them is in front, it sounds once. Option: no sound.
- All moments are those of the wall clock. If the computer slept past an end, it comes when the computer wakes up, and the next part of a pomodoro begins then. The stopwatch counts the sleep too. Nothing of this keeps the computer awake.
- What runs ends with the app and is not stored.
- The module can be switched off like any other. What runs then stops without a sound.

Not planned: several timers at once, laps, tenths of a second.

## Notifications (0.1)

NimbTray's own banner. It works on macOS. The Windows code is type-checked only.

- A small drop of system glass, 310 to 360 points wide and 50 high. It shows a sign, a title, one line of text, and a large number or up to two buttons. The width follows the words, is at most 22% of a wide display, and longer words are cut. The opaque themes and systems without glass have an opaque banner.
- **Size:** full, minimal (one line, 32 points high) or off.
- **Place:** under the island, or in the middle of the screen a little above the exact centre.
- **Animation:** from the island (a drop leaves the island, holds on to it for a moment, lets go and opens, and in the end it flows back), drop, fade or none. With the reduced-motion setting of the system, movements become a fade.
- **Stays:** 3, 5 or 10 seconds, a typed number up to 600, or until pressed. 5 by default.
- **Sound:** the alert sound of the system, at the volume of its alerts. On by default.
- **Sources,** each with a switch: AI is done, AI limit almost used, AI limit full again, timer, keep awake, battery is low (20% and 10%, once each until there is power), battery is full (off by default).
- **AI is done** comes for an answer that took a minute or longer, with the project and the time.
- **AI limit almost used** comes once at 90%, with the time until the reset, unless the panel is open. **Full again** comes only for a limit that was announced before.
- **Timer** stays until it is answered, because it rings. A press, the cross or a swipe silences it, and a button adds 5 minutes. In a pomodoro the notice names the part that begins and leaves by itself.
- Choosing a size, a place or an animation shows an example at once. The button repeats it.

| What the user does | What happens |
|---|---|
| Presses the banner | It closes and does what the notice is about, if there is something |
| Points at it | It waits, and the sign becomes a cross. It goes 2 seconds after the pointer has left |
| Pulls or scrolls it | It follows the hand and goes. Less than 24 points, and it comes back |
| Nothing | It goes by itself |

- One banner at a time. A newer notice replaces the older one of the same source. While others wait, each stays 3 seconds at most, also with "until pressed", and only the words change. The cross and the swipe send the waiting ones away too, except those about something that runs out.
- A warning about a low battery disappears when power is connected.
- It never takes the keyboard, and it covers only its own area as soon as it stands still.

**Quiet:** while an application is in full screen, the display is mirrored, asleep or locked, notices wait and come afterwards. The timer comes through, because the user has set it. Known gaps: macOS tells about a Focus only with a permission, and has no public way to say that the screen is shared. On Windows full screen and presentations are respected, and Do not disturb is not read yet. Quiet was not tried with a real application in full screen.

## Clipboard, shelf, notes (0.3)

- History with search and pins, plain-text paste, exclusions, automatic cleanup after 1, 7 or 30 days or a typed number up to 365. A typed number counts when the field is left, because a shorter time forgets at once.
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
