# Functional specification

What each module does, and what we leave out to keep it simple. Platform limits are in [features.md](features.md), order of work in the [roadmap](roadmap.md).

Behaviour, texts and layout here are our own, see the [rule about original work](../CONTRIBUTING.md#original-work-only).

## Priorities

1. **AI plan limits:** Claude, ChatGPT, Gemini.
2. **Keep awake.**
3. **Readings and internet speed test.**
4. Everything else, in roadmap order.

## What "simpler" means

- One panel for looking and working, one small menu under the icon for how things are and for the choices of every day, one window for everything that can be set. See [three levels](#three-levels-of-control).
- Each module works with its defaults. The settings of a module are on one page of its own.
- Every switch leads to its details. A bare on and off is not a finished feature.
- One way to do each thing, plus an optional shortcut and a place on the [radial menu](#radial-menu-01).
- No mascots or decorative animation. Icons can be chosen only for the buttons of the radial menu.

## Three levels of control

| Level | Where | What it is for |
|---|---|---|
| Row | Menu under the icon | How the function is right now, and one action beside it |
| Page | The same menu, after a press on the row | The choices of every day |
| Settings | Settings window, from the gear on that page | Everything that can be set |

A choice is one value. Changed on one level, it is changed on all of them at once.

## AI plan limits (0.1)

Remaining share, reset time and whether the plan lasts at the current pace, for each service. Under it, what Claude Code and Codex used on this computer: amounts at API prices, current work, models, projects and activity. Full specification: [ai-limits.md](ai-limits.md).

## Keep awake (0.1)

Works on macOS. The Windows code is type-checked only.

- One row on Home: a switch and the choices 30 minutes, 1 hour, 2 hours, ∞ and "Until…". The switch means until turned off. Picking a time starts it from now, also while another one runs.
- "Until…" starts with the first full or half hour after the running end, or after an hour. Two controls replace the choices: how long, and until what time (24-hour clock). They show the same end, so changing one changes the other. A press moves it to the next multiple of 5 minutes. Holding the button goes on, and after about 1.5 seconds in steps of 30. The end is at most a day away. Turning the row off brings the choices back.
- The row shows the time left, refreshed once a minute and only while the panel is open. The resting island has a small cup while it is on. On a display with a camera cutout the island then reaches beyond the camera on both sides, and the cup is on the right.
- Option: the display may turn off while the computer keeps running. Off by default.
- Option: stop on a low battery, below 10%, 20%, 30% or a typed number, or never. 20% by default. It counts only without mains power. That is a pause: the switch stays on, the row says why, and it goes on by itself with the same end when there is power again or another level is chosen. The switch ends the pause for good. What is started meanwhile waits too.
- The end is a moment of the wall clock. If the computer slept past it, it is over when the computer wakes up.
- It goes on until it is turned off or its time is over, also after an update, a crash, "Quit" or a restart of the computer: the next launch continues it with the same end. While the app does not run, nothing holds the computer awake.
- If the battery is too low at such a launch, it waits for power, and a notification says so.
- The row on Home and the cup on the island can be taken away. The function stays, in the menu, on the radial menu and with its keys.
- The switch starts what is chosen under "Turn on for": 30 minutes, 1 hour, 2 hours, no end (at first) or a typed number of minutes.

**On by itself.** All of these are off until the user turns them on:

- **While AI works.** Claude Code or Codex work on a question. It counts for one more minute after the answer, because the next question often follows. The other tools write no reliable sign of work.
- **While a second display is connected.**
- **While these apps are open.** Any number of applications, chosen from the disk.
- The row says which of them it is. The first application is named.
- Off is off: the switch ends it although the reason is still there. The reason counts again when it has ended and come back.
- A session of the user and a reason add up. It is on until both are over. A session is written down and goes on after a restart, a reason is looked at anew.
- A low battery pauses both. They go on by themselves when there is power again.
- The end of a reason tells nothing. The user did not start it.

**With the lid closed** (macOS): no request of a program is stronger than the lid, only the system-wide setting `pmset -a disablesleep 1` is.

- NimbTray sets it whenever "Keep awake" is on and takes it back when it is off, when its time is over, on a low battery, when the user quits and after a crash. After a crash that takes about 30 seconds, because a new version may be starting and goes on without a gap.
- The command needs an administrator. The first time the system asks for the password in a window of its own, once. What is stored is a rule for exactly two commands, the one that sets it and the one that takes it back.
- If the user refuses, the computer still stays awake with the lid open. The row says "Sleeps with the lid closed", a press on it or "Allow" in the settings asks again. Nothing asks by itself a second time.
- If it ends while the lid is closed and no other display is connected, the computer goes to sleep at once, so that it does not get hot in a bag.
- If the user or another program has set it before, it stays as it was.
- "Awake with the lid closed" turns it off for good. It is on by default, because the name of the function promises it.
- The Sleep command and an empty battery still work.

On Linux the system itself leaves a closed lid alone while NimbTray asks for it. Nobody needs a password, and it ends together with NimbTray, also after a crash.

On Windows a closed lid still counts. A computer with a battery says so.

Checked with a second display by nobody yet. Windows has the first of the three reasons only.

## Readings (0.2, first part works now)

They have a page of their own. The row at the top of the panel shows battery, processor and memory, and a press on it opens the page. One switch in the settings turns the page, its tab and the processor and memory in the row off.

| Group | Shown | State |
|---|---|---|
| Processor | Total and per core, short graph | Works on macOS |
| Memory | Used, total, pressure: normal, raised or high | Works on macOS |
| Disks | Used and free on each: inside, plugged in and in the network. Later: read and write speed | The system disk works on macOS. Others are not tried yet |
| Network | Download and upload rate, short graph. Later: total since start, local address | Works on macOS |
| Temperatures | Processor, graphics | Works on macOS, best effort, checked on an M2 only |
| Graphics | Load | To research |
| Battery | Level, charging, time left. Later: health, cycles, temperature, power draw | Level works on macOS |
| Computer | Time since start | Planned |

- Sampling runs only while the numbers are visible, every 2 s or as often as the user wants. Disk, network, cores and temperatures are read only while the page is in front.
- The graphs cover up to four minutes. They are kept in memory and start empty each time the panel opens.
- The network graph shows what is sent above the middle and what is received below it, on one scale. It fills up from 20 KB/s, so silence looks like silence.
- A reading the computer cannot give is hidden, not shown as zero.
- Free disk space is what programs can use right now, the same number as in `df`. Finder shows more, because it counts files that macOS may delete. Sizes of disks use the units of the system's own file manager.
- **Disks:** the system disk is first, then the others inside, those that are plugged in, and those in the network. A press opens one in the file manager. One that can be taken out has a button for that beside it, on macOS only. While it is still in use, the row says so and nothing is lost.
- Parts that belong to the system, disk images and simulators are not shown. A disk that the user has hidden is neither shown nor watched.
- A disk in the network is asked every 30 seconds on a thread of its own, because one that has gone can keep a program waiting for a minute.
- Orange means that something runs out: the highest memory pressure, a disk with less than 10% and less than 25 GB free, a temperature from 95 °C. Who chooses other numbers for the warnings moves the colour too. The reasons are in the [decision log](decision-log.md).
- **Warnings:** a notification when a disk has less room than the chosen number, when the processor is hotter than the chosen one, and when the memory runs out. A press on it opens the page. It names the disk. A disk that is not the one of the system is full at a tenth of its size at most, so a small stick does not complain all the time. Only the one for the disks is on at first, because a look every 10 minutes is enough for it. What is true already at the start is not told: it is no news.
- The notification that the memory runs out names the two programs that have most of it, and a press on it opens the list below, sorted by the memory.

### Load (0.3, macOS and Windows)

A press on the processor or the memory opens the list of programs in place of the page. The arrow and Esc lead back.

- **A line** has the icon, the name, the share of the processor and the memory. 100% is the whole processor, as at the top of the panel. A press on a heading sorts by it. While the pointer is over the list, the lines keep their places.
- **What belongs together is one line.** Processes from the package of an application are part of it. What an application has started outside itself, such as a build, has a line of its own that says from whom it comes. Sessions of Claude Code are counted in one line.
- **macOS** is the last line. It is what is left of the load, without a number for its memory, because processes of the system cannot be read without an administrator.
- **Orange** means the same as on the page: 85% of the processor or what the user has chosen, and the highest pressure of the memory.

A press on a line opens what can be done with the program:

| Choice | What it does |
|---|---|
| No limit | Nothing holds it back |
| Ease | The background class of the system: small cores, and the disk and the network after the others |
| 25%, 50% or a typed number from 5 to 95 | Short pauses, ten times a second. On macOS only |
| Now or Always | Until the program ends, or whenever it runs |
| Show, Close | Brings its window to the front, or asks it to close. It can still ask about unsaved work |
| Force quit | Ends all of its processes at once, after a second press that confirms it. Nothing is ever forced to end without both |

- **Force quit** is there for programs without a window too, such as `node`. It is missing for the system, for processes of another user and for NimbTray. A process is known by its number and the time of its start, so another one that has got the same number is safe. If it is still there after 5 seconds, the line says so.
- **Claude Code** opens into its sessions: the folder of each one, its processor, its memory and a cross that ends it, which asks as well. The folder comes from the system. Conversations are not read. A session gets 2 seconds to leave its terminal in order before it is forced.

- **A program gets its speed back by itself** while it is in front, plays sound, listens to the microphone or stands in the way of the keys and the mouse. The line has a lock and says why. The limit comes back afterwards.
- A program from a terminal gets no percentage, because a pause would take the terminal away from it.
- Never held back: the system and what is in its folders, Finder, Dock, input methods, and NimbTray.
- "Give all back" ends every limit at once.

**Ease load** is a button on top of the page about the system, for a computer that is slow right now.

- **A press** eases every program in the background that needs 2% of the processor or more, at once. It does not wait for the computer to be overloaded. A new busy one is held back as well while the button is lit.
- **It stays lit** until the second press, which gives everything back. Limits that the user has set by hand stay.
- **Beside it** are the busiest programs before the press, those that are held back after it, or "Nothing heavy in the background". If memory is short, those that use the most of it stand there, because holding a program back frees none.
- **It leaves alone** what auto relief leaves alone. After a restart it is off.
- **The other mouse button** opens its settings. It is also a quick button, on the radial menu and a shortcut, and there a notification says what it did. It can be taken off the page.

**Auto relief** is off at first. It holds programs in the background back while the computer has too much to do.

- **It begins** when the processor was at 85% or the chosen load for 10 seconds, or when more than 64 MB a second go from the memory to the disk and back. While the system says that memory is short, 16 MB are enough. That memory is short alone means little: on a small computer it always is.
- **It takes** the heaviest program in the background, then the next one, until the load is 15 points below the start. It only eases, or uses the percentage that the user has chosen.
- **It lets go** when the load was 25 points below the start for half a minute, but not in the first 15 seconds. A program that the user gives back is left alone for an hour.
- **What is seen:** one notification with "Give back", at most every 10 minutes, a leaf on the island, and a mark on each line.
- **Leave alone** is a list of programs that it never touches.

**Whatever happens, everything goes back.** A second process of NimbTray holds the limits and waits for the end of the first one. If that ends, crashes or is replaced by an update, it takes everything back and ends too. If both are killed, a file names what was held, and the next start takes it back.

## Internet speed test (0.3, macOS)

- It runs only after a press on "Speed test" on the page with the readings, and can be stopped. A closed panel does not stop it, and the page is open with the result when somebody looks.
- macOS: the built-in `networkQuality`. It fills the line in both directions at once and asks for answers meanwhile. Windows and Linux: not chosen yet.
- **While it runs:** both speeds with a graph, the latency under load, what it has used, the time. There are no grades yet, because the speeds still grow.
- **Afterwards:** download, upload, latency without load, latency under load, and what this is enough for.

**It uses a lot of data,** up to 1 GB in 12 seconds on a fast line. The first run says so and asks. On a line that the system marks as expensive or as one to save data on, it asks every time, and always if the user wants. The limit is real: NimbTray counts the bytes of the network and stops the test. From the last test in the same kind of network it chooses a length that fits. Other programs use the network meanwhile, and their bytes count too until the end.

**Grades.** Good, fair or poor, the worst number decides. A press on a line says which number that was. ↓ and ↑ are Mbit/s, "loaded" is the latency under load.

| For | Good | Fair | Where the numbers come from |
|---|---|---|---|
| Chats and mail | ↓ 1, ↑ 0.5, loaded to 500 ms | ↓ 0.2, ↑ 0.1 | our estimate: a mail of 1 MB in 8 s |
| Photos | ↓ 10, ↑ 5 | ↓ 2, ↑ 1 | a photo of 4 MB comes in 3 s and goes in 6 s |
| HD video | ↓ 10 | ↓ 5 | [Netflix](https://help.netflix.com/en/node/306) and [YouTube](https://support.google.com/youtube/answer/78358) want 5, twice as much is good, because nobody is alone in the network |
| 4K video | ↓ 40 | ↓ 15 | Netflix 15, YouTube 20 |
| Video calls | ↓ 3, ↑ 3.8, loaded to 150 ms, jitter to 40 ms, losses to 2% | ↓ 0.6, ↑ 1, to 300 ms, jitter to 100 ms | Zoom for the [speed](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0060748) and the [quality](https://support.zoom.com/hc/en/article?id=zm_kb&sysparm_article=KB0070504). 300 and 100 ms are our estimate |
| Online games | latency to 40 ms, loaded to 100 ms, losses to 1% | to 80 ms, loaded to 200 ms | [NVIDIA](https://www.nvidia.com/en-us/geforce-now/system-reqs/) for the latency, our estimate under load |
| Large files | 1 GB in 2 minutes, ↓ 67 | in 10 minutes, ↓ 14 | arithmetic. The line shows the time itself |
| Work in the cloud | ↓ 10, ↑ 10, loaded to 150 ms | ↓ 3, ↑ 3, to 300 ms | our estimate |

- The latency is the one to the nearest server of the test, and not to the server of a game. The line says so.
- Lost packets are not measured by the tool of macOS. The line says so, and the grade comes from the other numbers.
- **Earlier tests:** the last 20 with date, kind of network, the numbers and small bars for the grades. A press shows the grades of that day. Each can be deleted, or all.
- **Without a result:** "No network", which leaves by itself, "The server does not answer", and "The network has changed", which stops the test.
- With a VPN the way through it is measured, and a mark says so.

A disk speed test is a later idea: it writes large files, so it wears the drive.

## Sound (0.3)

One page: on the left how loud, on the right where. From top to bottom the whole computer, every program and the microphone. The button beside the volume on Home opens it, and so do the quick button "Sound", the radial menu and the sign on the music card, which opens the page of that program. Under the island the same sign puts the level of the program in the place of the track.

**Programs**

- In the list are the programs that play now, the latest one first, then up to eight that have played since NimbTray was started, pale, and then the others that were changed before. While the page is open no line moves. More than three scroll, and more than eight get a search field.
- **Level:** 0 to 100% as in the program itself, and up to the limit above it, in orange. The limit is 200% at first, and 100, 150, 200 or a typed one up to 400. The slider stays at 100 for a moment. A press on the number types one up to 400, whatever the limit is. A limiter keeps loud parts from cracking.
- **The sign** turns the sound of the program off, and on again with the level from before.
- **Device:** a press on it, or the other mouse button on the line, opens the page of the program. "Like everything" follows the whole computer. A computer with one output has no such column.
- **Reset** puts everything back, and "Put back" takes that back while the page is open.
- **Keys:** Tab goes through the lines, the arrows change the level by 5, with Shift by 1, digits begin a number, M turns the sound off, Return opens the page, `Esc` goes back.
- **In a call,** which means while the program uses the microphone, it sounds as it does by itself: taking its sound breaks the echo cancelling of many programs. The line says "Call", and a notification tells why a quiet program is loud. "Also during its calls" on its page, or a switch in the settings, changes that.
- **Headphones that go while the program plays** leave it silent, with a notification and a button "Turn on". Nobody else should hear what was meant for one pair of ears. The settings can choose "like everything" instead. Any other device that goes sends the program to where everything plays. When the device is back, the program goes there by itself.
- **Kept:** always, until the program ends, or until it falls silent.
- A browser is one program for the system, with all of its tabs.
- **Permission:** macOS asks for "System Audio Recording" after the first change of a program, and never before. While a changed program plays, macOS shows a purple dot in the menu bar. With everything at 100% and no device chosen, nothing is running. A refusal leaves the sound as it is, and the page says so.
- **macOS 14.4 or later.** Before that the page has no programs.
- **Windows** changes the level itself and remembers it, up to 100%. Nothing runs in NimbTray, and there is no permission. A change in the volume mixer of Windows shows here as well. The device comes from the interface that this mixer uses. If a version of Windows does not have it, a button opens the mixer. Not tried on a real computer yet.
- **Linux** does the same with PipeWire and PulseAudio, up to 150% as in the mixers of the desktops. The limit in the settings belongs to macOS.
- **Not possible:** devices with a microphone of their own, such as a USB headset, cannot play a single program apart, because macOS would then treat us as somebody who listens. The page says "One volume for all programs on this device" when such a device plays everything.

**Microphone**

- Which one the system uses, and its level where it has one. The sign turns it off and on, like the [quick button](#quick-buttons).
- **Hold the level:** programs for calls turn the microphone down by themselves, and NimbTray turns it back up. If another program changes it more than five times in a minute, NimbTray gives up and says so. Off at first.
- 100% is all that a microphone gives. More would need a driver, which NimbTray does not install.
- There is no display of the voice, because it would need the permission for the microphone. "Try it in the system settings" opens the place that has one.

## Quick buttons

- A row on Home, below the volume and the brightness. One press does one thing. The other mouse button opens the details in the place of the row, or the settings of the row where there is nothing to choose.
- **Off is dark, on is light.** A microphone that is off is orange with a line through it. One that somebody still hears is orange without the line. Without any microphone the button is pale.

| Button | A press | Details |
|---|---|---|
| Microphone (macOS) | Turns all of them off, or on again, like its [shortcut](#shortcuts-01) | Which one the system uses, and its level where it has one |
| Screen off (macOS) | The displays go dark, the computer works on | |
| Timer | Starts the chosen time, pauses, goes on. Silences one that rings | 5, 25 or a typed number of minutes up to 180 |
| Keep awake | On for the usual time, or off | |
| Sound | Opens the [page about the sound](#sound-03) | |
| Light of the keys (macOS) | A slider in the place of the row | By hand, or by itself where there is a sensor |
| Dark appearance (macOS) | Light or dark for all programs | |
| Night Shift (macOS) | On or off, until the hours of the system change it again | How warm |
| Screenshot (macOS) | A picture as the keys of the system take it | An area, a window or the whole screen, into the clipboard or a file |
| Text from screen (macOS) | The cross of the system. The text of the area goes into the clipboard, and a notification shows its first line | |
| Lock (macOS) | The entry "Lock Screen" of the menu with the apple | |
| Cleaning (macOS, Windows) | Begins the [cleaning mode](#cleaning-mode) | |
| Presenting (macOS, Windows) | Turns the [presenter mode](#presenter-mode) on or off | |
| Ease load (macOS, Windows, Linux where the desktop tells who is in front) | Holds back what works in the [background](#load-03-macos-and-windows), or gives it back | |
| Focus mode (macOS) | "Do Not Disturb" on or off | |
| Emoji, quick texts, play, back, next | As on the [radial menu](#radial-menu-01) | |
| A place for the window in front (macOS, Windows) | Moves it there, see [window layouts](#window-layouts) | |
| A program or a file of the user | Opens it | |

- **Screenshot, lock, cleaning and Focus mode need Accessibility** on macOS. Without it a press opens the page "Permissions". Screen Recording is never asked for, because macOS takes the picture itself.
- **Keys of the system can be changed or turned off.** NimbTray reads them before every press. Where the ones for the chosen picture are off, the press opens the settings of macOS for them. Without any of them there is no button.
- **The button for a Focus mode is there only after the user has given "Turn Do Not Disturb on/off" keys** in the settings of macOS, because it has none at first. It is light while any mode is on. Other modes, and for how long, cannot be chosen.
- The first six that work here are on. A function that is off, or that this computer does not have, has no button.
- All of them are on the radial menu too. There the light of the keys goes off and comes back.

## Cleaning mode

For wiping the keyboard, the trackpad and the screen without pressing anything by accident.

1. **Start** with the quick button, the radial menu, a shortcut or the button on its page in the settings. The panel closes, and from this moment no key, click or gesture reaches a program: also not the volume, the brightness, the keys that switch between programs, a mouse or a second keyboard.
2. **A card for two seconds** in the middle of the display with the pointer: "Space 5 times" and five marks. Then all displays go black, with the menu bar, and there is no pointer.
3. **The first press of anything** shows the desktop again, behind the card. Everything is still blocked.
4. **Five presses of the space bar in a row** end it. Each lights a mark. Another key, or more than a second between two presses, begins again, and holding the space bar counts once. So a cloth does not end it.
5. **After 5 seconds** without a press it is dark again.

- **Afterwards everything is as before:** the same program in front, the same layout of the keyboard, Caps Lock as it was. What was held down at the beginning or at the end does not stay down in a program.
- **Nobody is locked out.** It ends by itself after 10 minutes, for a space bar that is broken. It ends with the program, because the system takes the block away with it, and when the screen is locked, the computer sleeps or the lid is closed. The brightness is not touched: the black is a window.
- **Without Accessibility** on macOS it does not begin, and the page "Permissions" opens. Half a block would be worse than none.
- **Several displays** are all dark, also one that is plugged in meanwhile.
- **Music and calls go on.** Notifications and the bell of the timer wait and come afterwards.
- **What cannot be blocked:** on macOS the power button with Touch ID, which locks the screen and so ends the mode. On Windows Ctrl+Alt+Del, the power button and perhaps gestures with three fingers. Nobody has tried it on Windows yet.

## Presenter mode

For a lesson, a call or a recording: others see which keys were pressed and where the mouse was clicked. It is turned on and off with a quick button, the radial menu, the menu of the icon, its page in the settings, or Control, Option and K, on Windows Control, Alt, Shift and K. While it is on, the island has an orange keyboard. After a restart it is off, so that nobody shows the keys by accident.

- **Keys** appear in a drop of glass below the island and leave 2 seconds after the last one. A shortcut is shown as a whole. Letters gather into words, and the same key again is a number: ⌫ × 6. Show all keys or only shortcuts. There are three looks, any colour, a size from 50 to 250%, six places and one of the user, who moves an example there.
- **Passwords:** macOS gives the keys of such a field to nobody, and a lock stands there instead. Windows has no such rule, so NimbTray looks for the field itself in usual programs and browsers. An unusual field can be missed, and the page says so.
- **Clicks** are a ring, a wave or a circle. The right button is a double one, and while the mouse is dragged the ring goes along. A circle around the pointer can stay all the time, which is off at first.
- **Displays:** the one with the pointer, the main one, all of them, or one by its name. If that one is gone, the main one takes its place until it is back. With one display chosen, typing on the others is not shown, so notes stay private. The display of the window in front counts. Clicks are drawn only on the chosen one.
- **The pointer for the audience** is a red dot with a trail, or a spotlight. It is there while the right Option key is held, on Windows the right Control key. It comes after a quarter of a second, and another key pressed with it is a usual shortcut. The key can be changed, a shortcut can turn the pointer on and off, and it can work without the mode as well.
- **Whoever shares a single window** in a call shows neither keys nor rings, because the program for the call takes only that window. It has to be the whole display.
- **Without Accessibility** on macOS it does not begin, and the page "Permissions" opens.
- Nothing that is typed is stored or written to a log.

## Displays

- Now: built-in brightness on macOS. Next: external monitors where the hardware allows it.
- Later: dimming below the monitor's minimum.

## Music and island

- Now: track, cover, playback buttons. Later: queue and lyrics. Lyrics need a network source and a decision.
- On macOS an application that plays sound without telling the system what it is, such as a messenger or a game, appears with its icon and name once the sound has lasted for 1.5 s. It has no buttons, because it listens to none. A browser never appears like that: it names its songs and videos, and a page that only keeps the sound open is often silent. A track that plays comes first, then such an application, then a paused track.
- **What is going on** has the island for itself: a small sign on the left and one short value on the right. The user decides about the order. At first it is this one, after volume and brightness:
  1. The charger, for 4 s after it was plugged in: the charge.
  2. A countdown with the time left.
  3. A question that Claude Code, Codex or Antigravity works on. The value is the time since it was asked or the tokens written so far, whichever the user picks. Of several questions the oldest is shown.
  4. Notifications that nobody has seen yet: the icon of the application with the newest one, and how many there are.
  5. Music that plays: the cover and moving bars.
  6. Keep awake. It is a state that may last for days, so it never takes the place of the chosen values: a cup stands beside them. When it has an end and the user has moved it above something else that goes on, the time that is left is shown.
- **Volume and brightness** take the place of everything below them for 1.6 s when somebody changes them with the keyboard or in the system: a sign and the number on the left, and on the right the level, drawn in the way that is chosen for the AI limits. The island grows for it and shrinks again. The light sensor alone does not cause this. The settings can switch it off.
- **Instead of the display of the system:** on macOS NimbTray can take the keys for the volume and the brightness, so that only the island shows the level. This needs the Accessibility permission and has a switch, which is on. Without the permission, a silent notification with the button "Allow" asks for it 2 s after the start, and once more after the first change of a level. It also names the notifications of other applications while they wait for the same permission. Once it is answered or closed by hand, it does not come back. The permission works within a second, without a restart. Steps are the same sixteen, and Option and Shift together make them four times smaller. In full screen, where the island is not visible, and for an output without a volume of its own, the keys stay with the system.
- When two things go on, the sign of the second stands beside the first. More signs would not fit.
- **Otherwise** each side shows what the user has picked for it: nothing, the time, the battery, the network speed, the processor load or the memory.
- The island is as wide as the widest value of its kind, so it stays still while the digits change. Both sides are equally wide, so the camera stays in the middle.
- With the click trigger, the pointer on the island for 0.3 s lets something hang below it. The user chooses what:
  - **The notifications,** which is the choice at first on macOS, see [the list](#the-list-below-the-island).
  - **What goes on:** every question with its project, tokens and time, the music, and the AI limits with the time until the reset. A press on a question opens the AI page, a press on a load or the network opens the system page. This is also there while the permission for the list is missing.
- The "Hidden" and "Wide" styles have no values.
- **Place.** A camera holds the island: on such a display it is always behind it. Everywhere else it is a capsule in the middle of the upper edge, and the settings also offer left, right and a free place.
- A press of two seconds takes the capsule off its place, wherever it is. It gives way slowly, jumps back with a light rim and follows the pointer until it is let go. The upper edge and the middle attract it. A shorter press opens the panel as usual.
- The panel opens below the capsule, or above it when there is no room below.
- The other two styles show no values, and nothing is measured for them.
- **Several displays.** At first there is an island on each of them. The one with the pointer is the real one: it grows, its details hang below, and the panel opens there. The others are pictures of it with the same values, and the pointer or a press on one makes it the real one. The settings also offer the display with the pointer, the main one, or the displays that the user picks. The last one that is left cannot be switched off. An island that was moved by hand has a place of its own on each display. Linux shows one island, because it was not tried there with more.
- A display that was plugged out takes its island along, and gets it back with its place when it returns. A notification comes on the display with the pointer, or always on the main one if the user wants that.
- **The buttons for the music** hang below the island with the pointer, above the limits and the notifications: cover, title, the place in the track, previous, pause and next. They are there while something plays that listens to buttons, and after a pause as long as the line on Home. A press beside the buttons opens Home.
- **The place in the track** moves every second while somebody sees it. A press or a drag goes there, and the new time is shown on the way. With the keyboard the arrows go 5 s. A live stream has no such line. If the player does not go there within 2.5 s, the line returns to where the track is.

## Icon in the bar

- An icon in the menu bar of macOS and in the notification area of Windows. It is a halo. While there is a new version, the halo has a gap at its upper right end, and a dot of the accent stands in it. On Windows a left click opens the panel at once, and a right click opens a menu of the system.
- On macOS a press opens our own menu under the icon, in the look of the panel. Escape, a press outside or a second press on the icon closes it. Tab and Return work.
- On Linux the desktop draws the icon and its menu, as Windows does. Where a desktop shows no icons of programs there is no switch for it. The icon comes by itself as soon as there is a place for it.
- On by default, with a switch under "General".

### Readings beside the icon

macOS only. All of them are off after the installation, and any number of them can be on together.

| Reading | What it says | Orange |
|---|---|---|
| Processor | The load of all cores | Above 90% for longer than 10 seconds |
| Memory | How much of it is used | The highest memory pressure |
| Temperature | The processor, in the degrees of the page "System" | Hotter than the limit of that page for longer than 10 seconds |
| Battery | The time left, or the percent. While it charges, the time until it is full | Less than 20 minutes left |
| Network | What comes in and what goes out, in two small lines | Never |
| Disk | Free or used space | Less room than the limit of the page "System" |
| AI limits | What is left of the tightest limit of one plan: Claude, ChatGPT or Gemini | Less left than the limit of the page "AI limits" |
| Timer | The time of the timer, the pomodoro or the stopwatch, only while there is one | When the time is up |
| Keep awake | The time left, or only its sign without an end. Only while it is on | Never |

- **Look:** a sign and a number, or two small lines, a short name above the number. The digits have one width, so nothing moves when a number changes.
- **Colour:** white or black like everything else in the menu bar, orange only when it is time to look.
- **Too little room,** for example beside a camera: readings leave from the end, one by one. The icon always stays. They come back when there is room again.
- **The time left on battery** comes from macOS. In the first minutes after unplugging macOS does not know it, and then the percent is shown. When the battery is full, only the percent is shown.
- **A press** on a reading opens its page of the panel, and the next one closes it. Battery and "Keep awake" are on Home. A press on the icon and the right button anywhere open the menu.
- **Every 2 seconds** the numbers are measured, or every 1 to 60 seconds. Only what is switched on is measured, and nothing while the display sleeps or is locked.
- Later: the next event of the calendar and the time in another city.

### Rows of the menu

A press on a row opens its page. The control at its end acts at once and opens nothing. A line under the name says how things are, in orange while something runs or runs out.

| Row | What the line says | Control |
|---|---|---|
| Keep awake | Off, until when and how long, until turned off, stopped by the battery | Switch, without an end |
| Notifications | Shown, shown as one line, off, or until when they are paused | Switch. Brings back the size that was chosen before |
| Timer | The next length, the time left, paused, the part of a pomodoro, time is up | Start, pause, and stop while it rings |
| AI limits | What is left of the tightest limit of each service, what is wrong | A button while a service needs a sign-in. It copies the command |
| Sound and brightness | The output and its volume, muted | None |
| Capsule | What it shows while nothing goes on, or that another style is chosen | None |
| Radial menu | How it opens and how many buttons it has, or that a permission is missing | Switch, or "Allow" |
| Clipboard | How many entries there are, until when it is paused, or that a permission is missing | Switch |

- A new version stands above the rows with a button that installs it. Without one there is nothing about updates here. The check by hand is under "General".
- "Settings" and "Quit" are at the lower edge.
- A function that is off keeps its row, so it can be found and switched on. One that this system does not have has no row.
- **Order and number of the rows** are chosen in the settings under "Menu bar". A hidden row turns nothing off. "Settings" and "Quit" are always there.
- Opening the panel, opening the radial menu and looking for updates are not in the menu. The panel opens at the island and the wheel with its tap, so a row for them would only repeat that.

### Pages of the menu

Every page has a way back, its name and a gear that opens the settings of the same function. Escape goes back, and closes the menu from the list. A page that is higher than the display scrolls.

- **Keep awake:** until when, a button that turns it off, 30 minutes, 1 hour, 2 hours or no end, a number of minutes and a time of day that are typed, whether the display may turn off, and the battery level that stops it.
- **Notifications:** a [pause](#a-pause) at the top, what to tell about, and the sound.
- **Timer:** the three modes, the time in large digits, start, pause, one more minute, stop, the quick lengths of the user or a typed number, and the sound at the end.
- **AI limits:** every service as on the page of the panel, what is left or what is used, and a refresh.
- **Sound and brightness:** volume, mute, the outputs, single programs and what was changed about them, the microphone, brightness, the levels on the capsule and the display of the system.
- **Capsule:** the capsule as it will look, what is on the left and on the right, AI tasks, music, the levels, and how the panel opens.
- **Radial menu:** the wheel as it will look, quick texts, the tap with four fingers and the shortcut. Its buttons are arranged in the settings window.
- **Clipboard:** a [pause](#a-pause) at the top, search, and the latest entries, of which a press copies one.

## Settings window

- On the left a search field and the pages in three groups. A function that is off says so. Each function has one page with its switch at the top and its choices in groups below. There is no list of bare switches.
- **Program:** General, Appearance, Panel, Quick buttons, Capsule, Notifications, Shortcuts, Permissions. **Computer:** Keep awake, Sound and brightness, Windows, Music, System, Cleaning mode, Presenter mode. **Work:** AI limits, Timer, Radial menu, Emoji and GIFs, Clipboard, Shelf, Notes, Calendar, Calculator, World time, Search. At the bottom "About".
- The search looks at the names of the pages and of what is on them, and leaves the pages that match. Return opens the first one.
- "Quit NimbTray" is at the end of "General". Without the icon in the bar it is the only way out.
- Beside ready numbers there is a field that says "own" until a number is typed. Above the limit of a field the limit counts, below it the smallest number when the field is left, and an empty field keeps what it had.
- Later: finished downloads, low battery in headphones and mice.

### General

- Language from a list of fourteen, each under its own name, start with the system, the icon in the bar, updates.
- **Save to a file** and **load from a file.** The file has every setting except what belongs to one computer. Paths of programs in it are never taken over. A file that is no such file changes nothing, and the row says so.
- **As after the installation** asks once and sets everything back. The history, the notes, the shelf and the quick texts stay.

### Appearance

- **Theme:** four tiles. **Change with the system** takes a light one by day and a dark one in the evening, and both tiles are marked. A press on a tile then changes the one for its half of the day.
- **Accent colour:** five ready ones, a typed `#rrggbb`, or any other from a circle with all colours and a slider for the brightness. Two samples show it on a dark and on a light ground. The page and the island follow the hand at once, and the colour is stored when the hand lets go. On light themes a colour that is too bright to read gets darker.
- **Panel size** from 70 to 150% and **glass transparency** from 0 to 80%, each on a slider with a field for a number. While the slider moves, the real panel comes out and follows. It leaves 2 s after the hand has let go, unless the pointer is over it. The usual value has a mark, and the slider stops there more easily. The transparency is there only with a glass theme.
- **Animations:** like the system, twice as fast, or none.

### Capsule

- What is on the left and on the right at rest, and **hide while nothing goes on.** The pointer at the upper edge brings it back. A display with a camera has nothing to hide.
- **With the pointer on it:** the notifications or what goes on, each with a small picture. For the list, whether the AI limits are above it and how many rows are visible.
- **What goes on, the most important first:** seven lines that are dragged or moved with the arrow keys, each with a switch, and time or tokens for the AI tasks.
- The place, and **hide in full screen apps,** which is on at first. This is about the island only: the panel opens over every application when it is asked for.

### Menu bar

- macOS only, see [readings beside the icon](#readings-beside-the-icon). One switch for all of them. Without a choice, the first press shows processor, memory and battery.
- **The readings, from left to right:** dragged or moved with the arrow keys, each with a switch. Battery, disk and AI limits also have what they say. A reading that this computer cannot give is not there. Switching on one whose function is off turns the function on too, and the icon.
- **Look** and **read every** 1, 2, 5 or a typed number of seconds up to 60.
- **Orange:** the limits of the readings that are on, all with a typed number. Those for the temperature, the disk and the AI limits are the same as on their own pages.
- **Menu under the icon:** its nine rows, dragged or moved with the arrow keys, each with a switch that hides it. All of them are there at first.

### Notifications

- **Of all applications,** macOS only: the switch, the permission if it is missing, how much of the text is seen, how many lines, how long the list keeps them, and whether the island counts the new ones.
- **Look:** full, one line, only the sign, or only in the list. Place, animation and how long they stay, as before.
- **Sound:** of macOS, one of NimbTray or none. For the second one the sounds of the system, each played when it is pressed, a file of the user's own and the volume.
- **NimbTray** has a page of its own with what it tells about, and every application that has sent something has one too, see [notifications](#of-all-applications-012-macos). An application can be removed from the list. It comes back with its next notification.
- What to tell about. **AI is done** has the shortest time that is worth telling, 1 minute at first. **Battery is low** has its level from 5 to 50%, 20% at first, and is told once more at 10%. **Battery is full** has its level from 60 to 100%, 80% at first. **Focus mode** (macOS, needs Accessibility) has the seconds that it stays and a sound of its own, and is off at first, see [Focus modes](#focus-modes-macos).
- **Do not disturb:** in full screen apps, on at first, in a Focus mode of macOS, on at first, and at certain hours, off at first, from 23:00 to 8:00. What NimbTray has to tell then waits for the end. The timer still rings, because the user has set it. The line for the Focus says so if the Accessibility permission is missing, and has a button for it.
- While a [pause](#a-pause) runs, it stands at the top of the page with a button that ends it. It is started in the menu of the icon.

### Permissions

- Reading the clipboard, Accessibility, the calendars, the two commands for the closed lid and the start with the system. Each row says whether it is allowed. The one for the lid can be taken back here. The system asks for the password then, as it did for giving it.

### Panel

- **Open the panel:** on hover or on click. On hover a pause comes first: 0, 0.1, 0.2, 0.5 or a typed number of seconds up to 5. 0.1 at first.
- **Displays:** on all of them, which is the choice at first, on the one with the pointer, on the main one, or on those that the user picks from a list with names and sizes. **Notifications** come where the pointer is or on the main one. Both are there only with two displays. A panel that is open stays where it is.
- **Page:** the last one or always Home.
- **Close when the pointer leaves.** On with hover and off with click until the user decides. Where it is off, a press outside, Escape or the island closes the panel.
- **Home page, in this order:** readings, music, volume and brightness, quick buttons, keep awake, timer and AI limits. They are dragged or moved with the arrow keys, and each has a switch. Switching on a line whose function is off turns the function on too.
- **Tabs, in this order:** the buttons at the lower edge, moved in the same way. The switch of a tab is the one of its function, so a page that is not there does nothing at all: it reads, counts and loads nothing. Home always stays.
- **The arrow keys** go to the tab on the left or on the right, and round at the ends, while the panel has the keyboard. A field with a text, a slider, the line of the music and the ruler of the timer keep the arrows for themselves. With Shift, Control, Option or Command held nothing happens.

### Quick buttons

- The switch at the top takes the whole row away. It is the same as the one of the line on the page "Panel".
- **Buttons, in this order:** dragged or moved with the arrow keys, each with a switch. Only what works on this computer is in the list. A button that has a [shortcut](#shortcuts-01) shows it. **Add an app** puts a program at the end, and a cross takes it away again.
- **Captions under the buttons,** on at first. **In a row:** 4, 6, 8 or a typed number from 2 to 12, 6 at first. Where the panel has less room, fewer stand beside each other and the others go into the next row.
- **What a press does:** the minutes of the timer, and what a screenshot takes and where it goes.

### Sound and brightness

- **Keys:** the levels on the capsule and the display of the system. **Step of the volume:** the sixteenth of the system, 2% or a typed one up to 25%. It is there only while NimbTray takes the keys.
- **In the panel:** volume, brightness and the page about the sound, each with a switch. A part that this computer does not have is not drawn, whatever the switch says.
- **Programs:** the switch, and on macOS the permission, the limit, how long a change is kept, what happens in a call and what happens without the headphones. Below it every program that was changed, with a cross, and "Reset all".
- **Microphone:** its line on the page, and "Hold the level".

### Music

- **Cover** and **progress of the track** in the panel, the music on the capsule, and the **buttons under the island.**
- **Beside the pause:** the previous and the next track, or 15, 30 or a typed number of seconds up to 600 back and forward, for podcasts and videos.
- **Hide after a pause of** 1, 5 or a typed number of minutes, or never. 5 at first. The line on the home page goes and comes back with the next track.
- **Never show music from:** a list of applications like the one of the clipboard. The one that plays right now stands above it with a button, so nobody has to look for it.

### System

- What the page shows: processor, memory, disks, network, temperatures. What is off is not read either.
- **Disks:** a switch for each disk that is there, and one for all in the network. A disk that was hidden and is not there now stays in the list, so it can be shown again.
- **Degrees** in °C or °F. A limit that was set moves along. **Read every** 1, 2, 5 or a typed number of seconds up to 10. It is also how often the capsule looks at the load and the network.
- **Warn:** see [readings](#readings-02-first-part-works-now).
- **Load:** the button "Ease load", auto relief, the load from which it begins (70, 85 or a typed number from 40 to 98%), what it does (eased, 50% or a typed number), its notification, its sign on the island, programs to leave alone, and the lasting limits, each with a button that removes it.
- **Speed test:** its length (8, 12, 20 or a typed number of seconds from 5 to 60), how much it may take (300 MB, 1 GB or a typed number), when it asks, Mbit/s or MB/s, how many tests are kept (20, 50, a typed number, 0 for none), and a switch for each grade.

### Presenter mode

- **An example** on top shows the look that is chosen now.
- **Display,** and whether typing on the others is shown.
- **Keys:** all, only shortcuts or none. Look, colour, size, how long they stay (1, 2, 4 or a typed number of seconds up to 60) and the place, on a small display with six places. "Own place" puts an example on the real display that can be moved.
- **Mouse:** the kind of the ring, its colour and size, and the circle around the pointer.
- **Pointer for the audience:** a dot, a spotlight or none, the key that is held, the shortcut, colour, size, and whether it works all the time.

### Cleaning mode

- **Start** begins it at once.
- **Dark screen,** on at first. Without it the card stands in front of the desktop.
- **Dark again after** 3, 5, 10 or a typed number of seconds up to 60, 5 at first.
- **End after** 5, 10, 30 or a typed number of minutes up to 180, or never. 10 at first.
- **The shortcut,** none at first.

### AI limits

- The services, the gauge, whether numbers say what is left or used, and what the tools have used.
- **Refresh every** 1, 5, 15 or a typed number of minutes up to 120. It counts while the panel is open. A closed panel asks only after an answer, and not more often than every 15 minutes.
- **Tell when less is left than** 10, 20, 30 or a typed percentage up to 90. 20 at first. The menu under the icon marks the same limit.
- **Programs:** each one says whether it was found. Another one is chosen in a window of the system. On a Linux desktop without one it is typed.

### Timer

- **Quick buttons:** up to six lengths, 5, 15, 25 and 60 at first. A press on one takes it away, and a typed number adds one. They stand on the page of the timer, where a press starts it at once, and in the menu.
- **Start the next part by itself.** If it is off, the next part of a pomodoro waits, and the notification has a button that starts it.
- **Stays until it is pressed,** however long that takes, and also after a restart. It says when the time was up. If it is off, the notification leaves by itself and the timer rings once.
- **Show on the capsule** and the shortcut.

### Clipboard

- **Forget entries after** 1, 7, 30 or a typed number of days. **Entries at most:** 100, 500, 1000 or a typed number from 10 to 5000. **Pictures** and **files** can be left out. Of a copied file not even the name is kept then. What is stored already stays.
- **Never keep copies from:** a list of applications. They are chosen in a window of the system. On a Linux desktop without one they are typed. If the history has entries of one of them, its line says how many, with a button that deletes them after a question. Pinned ones stay, and nothing is deleted without that.
- While a [pause](#a-pause) runs, it stands at the top of the page with a button that ends it.
- **A press on an entry** copies it or pastes it. Pasting sends the keys for it to the application in front, needs the same permission as the quick texts, and only copies until it has it. The entry stays in the clipboard.

- **Text in pictures** (macOS): a switch for the button that copies the text of a picture. **How to copy:** in paragraphs, which is the choice at first, in one line, or as on screen, with every line break. A paragraph ends where the space below a line is clearly larger than between the others, and headings and entries of a list stay on their own. The same choice is in the details of the quick button. **Language of the text** is detected, or one of 29. **Text from screen** has a shortcut here, none at first, and is on the radial menu and among the quick buttons as well. Escape changes nothing. Without a text the clipboard stays as it was.

### Shelf

- **A press on a link** opens it, which is the choice at first, or copies it.
- **Take off after** 1, 7, 30 or a typed number of days, or never, which is the first choice. The shelf looks at the time when it is opened.
- **After dragging out** the item stays or goes. It goes only if something took it. macOS only, because Windows cannot drag out yet.
- **Open the panel when I drag a file to it.** If it is off, files can still be dropped on an open panel.
- **Ask before clearing,** in the panel and here.

### Notes

- **Size of the text:** 13 or 17 points. **Begin with** the last note or the list.
- **All notes in one file** writes the names and texts into one text file at a place that the user chooses. **Folder of the notes** opens it.

### World time

- **Own place:** the one of the computer, or a chosen city. **Working hours:** four ready ranges or two typed numbers, also over midnight.
- **Favourites:** any number of places, found by city, country or phone code.

### Calendar

- **First day of the week:** after the region of the user, or any day.
- **Remind before an event,** and how long before.
- **Calendars:** which ones are shown, and where new events go.
- **Holidays:** a search for countries. Each can be hidden without being removed. **Include observances** also shows the days that are not free.
- **Own days:** a name, a date as people write it, and whether it comes every year.

### Calculator

- **Favourite currencies:** a list, a search that adds one of the 166, and a cross that takes one off. US dollar, euro, Russian ruble and Chinese yuan at first. The first two are also what the converter begins with.
- **Places after the point:** 2, 4, 6 or a typed number up to 10. Whole numbers stay whole, and an amount of money always has all of its places.
- **Last calculations** can be switched off, which keeps nothing new, and cleared.
- **Exchange rates** leads to the page of those who publish them.

### Search

- **Keys** to open it, and on macOS whether other applications may have the same ones.
- **Display:** the one with the pointer or the main one.
- **Groups:** which ones, their order and how many rows each has.
- **Questions:** Wikipedia when Return is pressed, at once or never. The search engine and the assistant.
- **Translation** has a page of its own: on or off, the languages that are here and that can be downloaded, the language if the text names none, whether Return copies or inserts, and who translates in the browser: Google, DeepL, Yandex or an own address with `%l` for the language and `%s` for the text.
- **What was opened** can be remembered or not, and cleared.
- **Files and pictures** have a page of their own: the folders for files, pictures and videos, other disks one by one, what is left out, when to look and how often in a video, the limit for the base, and the button that deletes it.

## Radial menu (0.1)

Works on macOS. The Windows code is type-checked only.

- Drops of glass in a circle around the pointer, with the name of the chosen one in the middle. The direction of the pointer chooses, so it does not have to reach the drop. A press runs it. The middle, a press outside or Escape closes the menu.
- **Opens** with a tap of four fingers on the trackpad of a Mac, or with a shortcut that the user sets. A second tap closes it. Fingers that move, stay longer than 0.35 s or do not come together within 0.15 s do nothing.
- **What it can hold,** up to ten things in any order: emoji, GIFs, pictures, stickers, quick texts, the panel, AI limits, timer, clipboard, shelf, notes, keep awake, settings, music, any application or file, any web page, any shortcut, any [place for a window](#window-layouts) and folders. At first: emoji, quick texts, notes, timer, keep awake and the panel. A module that is off is left out.
- **Folders** hold up to ten things as well, but no other folder. A press opens the folder in the place of the menu, and the middle or Escape goes back. A folder that has nothing to show is left out.
- **Music** is offered as a folder: play and pause, the next and the previous track, louder and quieter. These buttons leave the menu open, so that they can be pressed again.
- **Name and icon** of every button can be changed: an icon from the list, an emoji, or a picture from a file. "As before" brings back the usual one.
- **Colour** of every button, folders and the buttons in them included: ten ready ones, a circle with all colours and a slider for the brightness, or a typed value such as `#2f8bff`. The picture above shows it while the hand is still on the way. A colour that another button has is offered again. The sign turns white or black so that it can be seen. A coloured button keeps its colour when the pointer chooses it, and gets an edge of light. Without a choice it looks like the theme.
- **Order:** in the settings the buttons of the picture are dragged to another place, or into a folder. Outside of the circle a button is removed, and one press brings it back.
- **Emoji, GIFs, pictures and stickers** open [a window of our own](#emoji-gifs-pictures-and-stickers) in the place of the menu. Where that window does not exist yet, "Emoji" opens the one of the system, and the others are not offered.
- **Quick texts** turns the menu into a list. A press on a text types it into the application in front. Nothing goes through the clipboard. A line break is typed as Shift and Return, so that a messenger does not send the message. A long text is typed beside everything else, and a second one begins when the first one is complete.
- Everything is set on the page "Radial menu" of the settings, which shows the menu as it will look. The quick texts are on its page in the menu of the icon too.
- The tap, emoji, quick texts and shortcuts need the Accessibility permission on macOS.

## Emoji, GIFs, pictures and stickers

Works on macOS. Windows does not have it yet.

- One window with four tabs. It opens from the radial menu or with a shortcut, with the cursor in the search. What is pressed goes into the application in front, and the window closes. It can also stay open, which is a choice in the settings.
- **Without the Accessibility permission** a press only copies, and the window shows the button for the permission.
- **Emoji:** all that the system can draw, in nine groups, and before them those that were used last. The search knows English and Russian words in either language of the interface. A long press on a hand or a person shows the skin tones, and one tone can be set for all of them.
- **GIFs** come from Giphy, **pictures** from Pexels. Both are off until the user turns them on, and both need a key that the user gets from the service without paying. "Get" opens the page for it. Only the GIF under the pointer moves, and below the list there is who made it. Beside the GIFs there are the stickers of Giphy.
- **What goes out** is described in [privacy.md](privacy.md).
- **Stickers** are the user's own pictures in sets. Every set is a folder, so pictures can also be put there by hand. They are added with "Add" or by dragging files, also from other applications. A long press moves a sticker to another set, shows its file or puts it into the trash.
- **How a picture gets there:** it is copied, the keys for pasting are pressed, and then the clipboard gets back what it held before. A picture that moves is handed over as a file, because only that keeps the movement.
- **Not possible:** there is no public way to the stickers that macOS itself keeps. They can be dragged into a set.

## Shortcuts (0.1)

- On the page "Shortcuts" of the settings, all empty at first but the one of the search. A press on the field records the next keys. Escape leaves it as it was, and the cross removes the shortcut. Keys that are given to a second action leave the first one.

| Keys for | A press |
|---|---|
| Panel | Opens or closes it |
| Radial menu | Opens or closes it at the pointer |
| Keep awake | Turns it on for the usual time, or off |
| Timer | Starts, pauses and goes on. Silences a timer that rings |
| Clipboard | Opens the history with the cursor in its search. A second press closes it. A history that is off opens its settings instead, because only the user decides that copies are kept |
| New note | Opens a new note with the cursor in its text |
| Microphone | Turns all microphones off, or on again |
| Search | Opens its window or closes it. Option and Space at first, on Windows Control, Alt and Space |
| Ease load | Holds back what works in the background, or gives it back |
| Presenter mode | Turns it on or off. Control, Option and K at first, on Windows Control, Alt, Shift and K |
| Pointer for the audience | Turns it on or off, where holding a key is not enough |
| Places for windows | Moves the window in front. They are on a [page of their own](#window-layouts) |

- Keep awake, the timer and the microphone answer with a short notification without a sound. The one of the microphone names it. It comes after a press on the quick button as well, because nothing else on the screen would show what happened.
- **Microphone** (macOS): all of them, because an application can use another one than the system does. While they are off, the island has a sign, a new microphone goes off too, and if another application turns one on, the sign goes and a notification says so. Quitting NimbTray turns them on again. An update or a crash does not: the new start knows what was turned off, shows the sign and can put everything back as it was. If one of them cannot be turned off, the others are turned on again, because nobody may believe that nobody hears.
- **An iPhone nearby** is a microphone of the Mac as well, and it has no switch. It hears only while a program has chosen it, so it does not keep the others from being off. If the system itself uses it, the microphone of the Mac takes its place until everything is on again. If a program listens to it all the same, the sign goes, the button is an orange microphone without a line through it, and a notification says which one hears the user and that only the other program can turn it off.
- A shortcut needs Control, Option or Command, or has to be a function key.
- **Taken keys:** Windows says so, and the row shows it. macOS gives the same keys to two applications without a word, and both hear them. Only the search takes its keys for itself alone, because many applications want Option and Space. It can be told to share them, and the row says if another application has taken them in the same way.

## Start with the system (0.1)

- A switch under "General", off at first. The system keeps the answer, so a change made there shows up here as well.
- macOS may show a message about it. If the user has switched NimbTray off in the system settings, the switch becomes the button "Allow", which opens that page.
- The row is not there while NimbTray runs from the disk image.

## About, and what is new (0.1)

- The page "About" has the version, a large button for a donation, and what is new in this version, in the language of the interface. The button opens the donation page in the browser.
- What is new comes in up to three blocks for each version: added (a green plus), removed (a red minus), fixed (a yellow wrench). A block without lines is not shown.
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
- **Pomodoro:** focus sessions with short breaks between them and a long break after the last one. The parts follow each other by themselves, each with one sound, unless the user wants to start every part. The row says "Focus 2/4", "Break" or "Long break". The length of a session, of both breaks and the number of sessions can be typed on the page, up to 180 minutes and 20 sessions. The settings have the same fields with a few usual numbers beside them.
- At the end of the timer and of the whole pomodoro the row says "Time is up", until the panel was closed or another page opened after showing it. If the notification does not wait to be pressed, also until 10 minutes have passed. The next one can be started right away.
- The sound is an alert sound of the system, at the volume that is set for alerts. At the end it comes again every 4 seconds until Home or the page of the timer is opened, for 5 minutes at most. If one of them is in front, or the notification does not wait to be pressed, it sounds once. Option: no sound.
- All moments are those of the wall clock. If the computer slept past an end, it comes when the computer wakes up, and the next part of a pomodoro begins then. The stopwatch counts the sleep too. Nothing of this keeps the computer awake.
- What runs goes on after an update, a crash or a restart of the app, with the same end. An end that has passed in the meantime is announced at the start, if it was less than 10 minutes ago. An end that nobody has seen comes back without its sound and says when it was, for a day at most, if the notification waits to be pressed.
- The module can be switched off like any other. What runs then stops without a sound.

Not planned: several timers at once, laps, tenths of a second.

## Notifications (0.1)

NimbTray's own banner. It works on macOS. The Windows code is type-checked only.

- A small drop of system glass, 310 to 360 points wide and 50 high. It shows a sign, a title, one line of text, and a large number or up to two buttons. The width follows the words, is at most 22% of a wide display, and longer words are cut. The opaque themes and systems without glass have an opaque banner.
- **Size:** full, one line (32 points high), only the sign, or no banner at all and only the list below the island. A notice with buttons and one that waits for an answer are always full.
- **Place:** under the island, or in the middle of the screen a little above the exact centre.
- **Animation:** from the island (a drop leaves the island, holds on to it for a moment, lets go and opens, and in the end it flows back), drop, fade or none. With the reduced-motion setting of the system, movements become a fade.
- **Stays:** 3, 5 or 10 seconds, a typed number up to 600, or until pressed. 5 by default.
- **Sound:** the alert sound of the system, at the volume of its alerts, or the one that is chosen for all notifications. On by default.
- **Sources,** each with a switch: AI is done, AI limit almost used, AI limit full again, timer, an event of the [calendar](#calendar), keep awake, battery is low (20% and 10%, once each until there is power), battery is full (off by default).
- **AI is done** comes for an answer that took a minute or longer, with the project and the time.
- **AI limit almost used** comes once when less than 20% or what the user has chosen is left, with the time until the reset, unless the panel is open. **Full again** comes only for a limit that was announced before.
- **Timer** stays until it is answered, for 10 minutes at most, because it rings. A press, the cross or a swipe silences it, and a button adds 5 minutes. In a pomodoro the notice names the part that begins and leaves by itself.
- Choosing a size, a place or an animation shows an example at once. The button repeats it.

| What the user does | What happens |
|---|---|
| Presses the banner | It closes and does what the notice is about, if there is something |
| Points at it | It waits, and the sign becomes a cross. It goes 2 seconds after the pointer has left |
| Pulls or scrolls it | It follows the hand and goes. Less than 24 points, and it comes back |
| Nothing | It goes by itself |

- One banner at a time. A newer notice replaces the older one of the same source. While others wait, each stays 3 seconds at most, also with "until pressed", and only the words change. The cross and the swipe send the waiting ones away too, except those about something that runs out and a timer that rings.
- A warning about a low battery disappears when power is connected.
- It never takes the keyboard, and it covers only its own area as soon as it stands still.

**Quiet:** while an application is in full screen, a Focus mode is on, the display is mirrored, asleep or locked, notices wait and come afterwards, the last one of every source. The timer comes through, because the user has set it. A Focus is looked at only when there is something to tell, and every 30 seconds while something waits for its end. Known gaps: macOS tells about a Focus only with the Accessibility permission, and has no public way to say that the screen is shared. On Windows full screen and presentations are respected, and Do not disturb is not read yet. Quiet was not tried with a real application in full screen.

### A pause

Notifications and the clipboard history can stand still for a while. Both have the same choices at the top of their page in the menu of the icon, so this is on macOS only: 30 minutes, 1 hour, 2 hours or without an end, a typed number of minutes up to a day, and a typed time of day, which is tomorrow's if it has passed already.

- **Of notifications.** A pause is quiet hours that begin now. What other applications send goes into the list without a banner and without a sound, and no banner follows. A call is a row in the list. An application that is marked as urgent comes as always, with its sound. What NimbTray itself has to tell waits and comes at the end, the last one of every source. The timer rings, and answers to keys are shown as always.
- **Of the clipboard history.** Nothing looks at the clipboard, and nothing new is stored. What lies on the clipboard at the end is not stored either. The entries can be searched, copied and deleted as before.
- **It is seen** as a crossed bell or a crossed clipboard on the island, in the row of the menu, as a line above the list below the island or above the history, and at the top of the page in the settings. Each of these has a button that ends it, except the island.
- **At the end** the sign leaves, and nothing else tells about it. A pause goes on with the same end after a restart, an update and sleep.
- **The quiet hours** have the same line above the list while they run, and its button ends them for this time only. There is no sign on the island, because they come every night. If a pause runs as well, it is quiet until the later end, and the button ends both.
- Without the notifications of other applications in the island, a pause is only about those of NimbTray.

### Of all applications (0.1.2, macOS)

What other applications tell comes out of the island as well, instead of the banner of the system in the corner. The list of macOS keeps all of it. This needs the Accessibility permission and has a switch, which is on.

- The banner shows the icon of the application, the title and one to four lines of the text, two at first. The user can also choose to see only who has written, or only the application.
- A press opens what the system would open: the conversation, the letter, the event. The cross only closes it.
- A notification that waits for an answer, such as a call, has the buttons of the application and stays until it is answered or taken back.
- One conversation has one banner at a time, and its newest words replace the older ones. At most four wait. The others are only in the list.
- **Quiet:** in the quiet hours, in a pause and over an application in full screen an ordinary notification goes into the list without a banner and without a sound, and no banner follows later. A call still comes over full screen, but not in the quiet hours or a pause. An application that is marked as urgent always comes. With the sound of the system, the volume of the alerts of macOS is off in the quiet hours and in a pause, and urgent ones sound with a tune of NimbTray.
- **Sound:** that of the system, one of NimbTray, or none. With the last two, NimbTray turns the volume of the alerts of macOS off, because there is no other way to silence a notification. The other alert sounds of the system are silent then too, but the timer still rings: with the chosen sound, or as before if there is none. The volume comes back when the choice changes and when NimbTray ends, also after a crash.
- **For every application** that has sent something: with a banner, only in the list or not at all, how much of the text, how long it stays, a sound of its own, urgent.

What macOS does not let anybody change:

- When one application sends several within about half a second, macOS shows only the first and the last, so only these two arrive here. The list of macOS has all.
- An application whose banners are switched off in the system settings, or a Focus, sends nothing.
- An application that plays its sound itself is heard anyway.
- What comes while the user has the whole list of macOS open stays there.

### Focus modes (macOS)

- A notification with a moon says that a mode of macOS such as "Do not disturb" has gone on or off, whoever has switched it: the user, a schedule or an iPhone.
- **What macOS does not tell:** which mode it is and until when. So the notification says neither.
- **The plate of macOS stays.** It is not a window that could be moved away like the banner of a notification. Both would be seen, so ours is off until the user wants it.
- It looks at the names of the items in the menu bar once a second, only while it is on, and at nothing else.

### The list below the island

The pointer rests on the island, and the notifications of the last hours hang below it, 420 points wide.

- At the top the AI limits in one line: the name, a thin bar and the number for every service. They can be switched off.
- One row for every conversation: icon, title, text, how many are new, how old. The newest one is on top. With hidden texts there is one row for each application.
- A press opens it and takes it from the list. The cross only takes it from the list. "Clear" empties it.
- What NimbTray itself has told is in the list too. A press opens the page about it.
- Four rows are visible at first, 1 to 12 can be chosen. The rest scrolls.
- They leave after 24 hours, or after a time of the user's own, or only when the list is cleared. At most 50 conversations are kept, in memory only, so a restart begins with an empty list.
- A notification is new until the pointer was on the island, the panel was open, or the user has gone to that application.
- With the hover trigger and in the styles "Hidden" and "Wide" there is no list, because the panel itself is in its place. The banners come there too.

## Clipboard, shelf, notes (0.3)

- History with search and pins (an unpinned entry starts its time anew), plain-text paste, exclusions, a [pause](#a-pause), automatic cleanup after a number of days and of entries, see [settings](#clipboard). A typed number counts when the field is left, because a shorter time forgets at once.
- Files, web links and text parked on the shelf and dragged out again.
- **Text of a picture** (macOS): the button is on a picture in the history and on a picture on the shelf. The text goes on the clipboard and into the history. A notification shows its first line and leads to the history. If there is no text, it says so, and the clipboard stays as it was. The very first time takes a minute or two, and the notification says that too.
- **Pasting on the shelf:** ⌘V, or Ctrl+V on Windows, works as soon as the pointer is over the open shelf, without a press in a field. A button does the same. Files, pictures, links and text are taken. Several addresses on lines of their own become several links. A picture without a file gets one in the folder of the program, and that file goes with the item. A password that is marked as such is refused.
- **Nothing gets lost:** what the shelf cannot take, such as a text over 256 KB or a full disk, stays in the field, and the page says so. A shelf file that cannot be read is kept as `shelf.txt.bak` with its pictures in `shelf.bak`, and a new shelf begins. Clearing the shelf deletes both. A picture that was dragged out stays on the disk for ten minutes, because the other application may still read it.
- **The field on the shelf** takes an address or a text. `example.com` becomes a link by itself. While something is typed there, the keys paste into the field.
- **Links** have a tile with the first letter in the colour of their site. Links and texts can be given a name. Something that is there already blinks instead of coming twice.
- **All, links, files, texts:** a choice above the items, only when the shelf holds different things.
- Notes in tabs with autosave. The name is kept too when another note or page is opened.
- Later: remove tracking parameters from copied links, text abbreviations that expand.

## World time

Works on macOS. The Windows code asks the library ICU of the system for the zones. It was compared with the zone files on macOS, which has the same library, and nobody has seen the page on Windows yet.

- **Two clocks.** The own place is at the left, the other one at the right, with the difference between them. Either time and either date can be typed, and the other clock follows. It says so when it is already tomorrow there. Summer time is right for later dates too, because the rule of the zone is used and not the present difference.
- **What can be typed:** `15:00`, `15.30`, `1530`, `9`, `3pm`. A date as `28.12`, `28.12.2026` or `2026-12-28`. A date without a year is the next one.
- **The day of each place** is a strip of 24 hours with the working hours light. Dragging the mark moves both clocks in half hours. A small clock goes back to the present time.
- **The map** is drawn as dots. The zone under the pointer lights up and says its cities, its difference from UTC, its time and the difference from the own place. A press puts the nearest city of that zone at the right. Zones with the same time at that moment light up together.
- **The search** takes a city, a country, a phone code or a whole number, with spaces, brackets, dashes, `+` or `00`. It knows the capitals, the main cities of every time zone and all cities with 100,000 people or more, in English and Russian. Some smaller ones have only the English name. A country with several zones shows each of them with its cities. Return takes the first line. A press on the name of a card aims the search at that card.
- **A phone number tells where it was issued,** not where somebody is now, so the page names only the country of the code. Free, paid, satellite and other numbers without a country are named as such.
- **Copy** writes both times for a message: `15:00 Bangkok, 08:00 Lisbon, Mon Dec 28`. If the dates differ, each time has its own.
- **Another own place** can be looked at for a while. A press on the house goes back. A typed time stays for ten minutes after the page was closed.
- The minute changes only while the page is in front.

## Calendar

A page of the panel with the events of the calendars that the system knows (iCloud, Google, Exchange and others that were added there), the holidays of any countries, and days of the user's own. What is changed here is changed there, and the other way round.

On Windows and Linux the page has the holidays and the own days. There are no events yet, and nothing asks for them.

| Part | What it shows and does |
|---|---|
| Month | The days, up to three dots for events, holidays and own days in orange. A press on the name of the month goes back to today. The arrow keys move by a day or a week, Page Up and Page Down by a month |
| Chosen day | Holidays first, then whole days, then by time. An event that takes several days says which day of how many it is |
| Later | What comes in the next 31 days, 20 lines at most. A wide panel has it in a column of its own, and shows the chosen day there while an event is written |
| Plus | A new event for the chosen day |
| Press on an event | Changes or deletes it |

- **One line** such as "Call tomorrow at 15:00 for an hour" or "Обед в пятницу 13:30" becomes an event. It understands days, dates, times, lengths, repeats and places in English and Russian, whatever the language of the interface, and what was understood stands below while one types. The day, the beginning, the end, whole days, the calendar, the repeat, the reminder and the place can each be corrected there, and the line does not change again what was corrected by hand.
- **A repeated event** asks "only this one" or "all of them" before it is saved or deleted. Deleting any other event asks too.
- **An event that cannot be changed,** such as an invitation or a birthday, is shown but not opened for writing.
- **Calls:** the address of a call with Zoom, Google Meet, Microsoft Teams, Webex and similar services, wherever it stands in the event, becomes the button "Join" until the event is over.
- **Holidays:** any number of the 245 countries and territories, found by their English or Russian name. They come from the public calendars of Google, are loaded while the page is open and the stored ones are older than a week, and stay when there is no network. Days that are only remembered and not free are in the lists, not in orange, and can be left out. In Russian the names are translated where Google has them only in English.
- **Own days** have a name and a date, and come every year or once.

| State | What the page shows |
|---|---|
| Not asked yet | The month and the holidays, and one button "Allow". Only this button and the one in the settings make the system ask |
| Refused | The same with a button that opens the settings of the system |
| No events | "No events" |
| More than fits | The list scrolls, the month stays |
| No network | The holidays that were loaded last. If there are none yet, a line says so and has a button to try again |

**Reminder:** 5 minutes before an event, or 0 to 10080 minutes. It is one of the [notifications](#notifications-01) with its own switch and has the button "Join" when there is a call. Whole days have none. It comes for events of all calendars that are shown.

- The calendar application of the system may remind of the same event, and its banner comes to us too. Within two minutes only one of the two is shown: ours if it has the button, otherwise the one that came first.
- An event that was over before the computer woke up is not reminded of. One that begins in 15 minutes or less still is, if NimbTray has started or the invitation has come too late for the usual moment.

## Calculator and converter

- One field that has the keyboard as soon as the page is opened with a press or a shortcut. The answer follows every key, and Return copies it. Opening with the pointer alone takes the keyboard from nobody.
- **It reads** sums with brackets, powers and percent, amounts with units, and a wish for another unit, in Russian and in English: `100 тысяч бат в долларах`, `15% от 4200 + 380`, `6 футов 2 дюйма в см`, `1,5 млн руб в евро`, `100 thb usd`. Both decimal signs and spaces within numbers are read.
- **A unit without a wish** goes to the usual partner: miles to kilometres, a currency to the first favourite.
- **What cannot be read** has no answer and no message. The text stays. A division by zero says "Impossible".
- **Beside an amount of money** the same amount stands in the favourite currencies, and below it the rate and its day. A day more than three days ago has the colour of the accent.
- **Converter** with two fields, and both can be typed into. Currency, length, area, volume, weight, temperature, speed, time, data, pressure, energy, power, angle and fuel. A press on a unit opens the list of them with a search. While somebody types above, the converter shows the same conversion.
- **Last calculations** are one line. A press brings one back. A calculation is kept when it is copied or when the page is left, 20 at most, and a number alone is none.
- **Numbers are exact** as long as the parts of a fraction fit into 128 bits. Roots and very large powers have about 15 digits.
- **Rates** come from [Exchange Rate API](https://www.exchangerate-api.com), once a day at most and only when somebody calculates with a currency. Without a connection the last ones are used with their day. See [privacy](privacy.md).
- Switched off, there is no tab, and nothing is read or downloaded.

## Search

One field in the upper third of the display, with Option and Space, or Control, Alt and Space on Windows. The same keys, Escape in an empty field or a press beside it close the window, and the application below is in front again. The window exists only while it is open.

- **At once,** while somebody types: sums, units and money with the [calculator](#calculator-and-converter), the time in cities, applications, the pages, settings and buttons of NimbTray, files by their name, text in documents, pictures and videos by what they show.
- **The arrow down in an empty field** shows what was opened from here the last time. It can be switched off and cleared.
- **What comes later stands below** the chosen row, so nothing jumps away under the finger. Without a touch of the arrows the best answer is chosen.
- **Filters** for files, pictures, videos and text, each with its number. Tab goes through them.
- **The other keyboard layout:** if nothing was found for `fyfyfc`, the same keys are tried as Russian ones, and the window says what it has looked for.

| Keys | What they do |
|---|---|
| Return | Opens the row. An answer is copied |
| Command and Return | Shows the file in its folder. After a sum it opens the calculator with it, and a translation goes into the application below |
| Tab | The next filter, or the next language of a translation |
| Down | From the field into the list, to the row that Return would open. Then to the next one |
| Up | The row before. From the first one back into the field |
| Space, in the list | Shows a document, a picture or a video in the window, and shows the list again |
| Left and right | The next picture, or another time of a video, in the list or when the cursor is at the end of the text |
| Command and C | Copies the file or the found text |
| Option, Command and C | Copies the path. Control, Shift and C on Windows |
| Command and a number | Opens that row |
| Command and comma | Settings of the search |
| Escape | Takes the text away, then closes the window |

On Windows Control stands for Command. A row can be dragged into another application.

- **The field and the list are two places.** In the list nothing can be typed and nothing pasted, the text in the field is grey, and the chosen row is brighter. The arrow up from the first row, a press on the field or Escape leads back to the text. Shortcuts such as Command and C work in both.
- **While a file is shown,** the arrows go on to the next one, also from picture to picture in one row, and pass over what cannot be shown. In a video with several found times left and right go through them, and up and down to the next file. Space or Escape leads back to the list, where the last file is chosen.
- **A video** plays at once, and K stops it and goes on. Command and Y shows a file from the field as well.

### Questions

- "How old is Keanu Reeves", "расстояние до Луны", "capital of Australia": Return asks Wikipedia and Wikidata, and the answer stands in the window after a second or two. It knows ages, heights, distances from the Earth, populations, capitals, areas, lengths, depths, years, and who has written, made or leads something.
- Another question, such as "why is the sky blue", brings the beginning of the article that fits best.
- **A search engine always stands below,** and with a question an assistant too. They open in the browser with the question in the field already. Google and Duck.ai at first, which need no account. Others can be chosen, or an own address with `%s` in the place of the question.
- No key, no account and nothing to set up. Weather, news and prices are for the browser.
- What goes out is described in [privacy.md](privacy.md).

### Translation

- **What can be typed:** `переведи "привет" на бразильский`, `привет по-испански`, `translate hello to spanish`, `hello in thai`, `how do you say thanks in Portuguese`. Quotation marks are not needed. Brazilian is the Portuguese of Brazil, and Mexican the Spanish of Mexico.
- **Without a language** a foreign text goes into the language of NimbTray, and a text in that language into the one from the settings: the one used last, or a fixed one. English at first.
- **What stands there:** the translation in large letters, from which language to which, a button that reads it aloud if the system has a voice, and a button that copies it. Below are four languages and "More" with all of them, those that are here and those that can be downloaded. Tab goes through the four.
- **Return** copies the translation and closes the window, or inserts it, as chosen in the settings. Command and Return does the other one. Without Accessibility an insertion copies too, and the system asks for the permission.
- It begins 0.3 s after the last letter. The first translation of a window takes up to 5 s, because the system wakes up. Return before that waits for it.
- "Translate 100 dollars into euros" is still a sum.
- **On the computer** it is done by macOS 26 and newer, between 27 languages, and by languages that can be downloaded, 57 of them, also on older versions of macOS, on Windows and on Linux. The text never leaves the computer. How it works is in [translation.md](translation.md).
- **A language that is not here** has a row "Download Greek" with its size. Nothing is downloaded without that press. If both languages are missing, one press gets both. The row then shows how far it is and a cross that stops it, and the translation comes by itself when the language is there. Below is a row that opens the browser meanwhile.
- **The window may be closed** while a language is on its way. A notification says that it is there, and a press on it opens the search with the same text.
- **If it does not work,** the row says why: no internet, not enough space with the numbers, or the download failed. The first and the last can be tried again, and the second opens the storage settings of the system.
- **A language that nobody has here** gets a row that opens the translator in the browser with the text in it.
- **The page "Translation" in the settings** has all of it: the rules, the downloaded languages with their sizes, "Update" if a newer version of the program knows a newer file, "Delete", and the list of those that can be downloaded, with a field that finds them.
- **Not possible yet:** several meanings of one word, and the letters of another script written in Latin ones.

### Files

- **Names** in the chosen folders: the desktop, documents, downloads, pictures and films at first. A new file is found at once, and also by a part in the middle of its name.
- **Text in documents** and files elsewhere come from the index of the system, which knows a new file after some minutes. The row shows the words around what was found, and the page of a PDF.
- **Folders that macOS keeps closed** are one row with "Allow". Nothing asks for them before that press. "Disk access" opens all at once, and the text of all documents needs it.
- **A file in the cloud** is found by its name only. Nothing is downloaded before it is opened. A file on a disk that is not connected is grey.
- Keys, key chains, password databases and the folders of password managers never appear.

### Pictures and videos

Works on macOS 14 and newer, for things and text without a download. Windows reads only the text on pictures by itself, in the languages that are installed there. With the model both find pictures and videos by a description. Nobody has run any of this on Windows yet.

- **A description** such as "a person in a red coat by the sea" finds pictures and videos in Russian and in English. It needs a model that is downloaded once with a press, 119 MB. The page "Files in the search" has it with its size, a bar while it comes, a switch and "Delete".
- **Videos stand beside each other,** each with the picture and the time when it shows that. Return opens the video there. Pictures are below them, and "Weaker matches" at the end. If nothing is alike, the window says so and shows no random pictures.
- **Single persons are not looked for,** only what can be seen. On macOS each person on a picture is looked at alone, so that a small one is found too.
- **What was looked at before the model came** is looked at once more, and only once.
- **"Pineapple"** finds the pictures and videos with a pineapple, and for a video the times. There are 1303 things with English and Russian names. **Text** on pictures and in videos is found as well, in the languages that the system reads.
- **Looking at them** is the work of a second process, and only after "Start" was pressed. It works on the charger while nobody has touched the computer for five minutes or the display is off, and stops at the first key. The settings show how far it is and why it waits. It can also be started at once.
- **A video** gets a look every two seconds. A frame that is almost the last one is skipped, and neighbours become one time.
- **Return on a video** opens IINA, VLC or mpv at that time if one of them is the application for it. Any other application would begin at the start, so the window plays the video itself, with the found times and marks for them. Return there opens the application.
- **This is not a pineapple:** the right button says so, and the file is not found by that word any more.
- MKV, WebM, WMV and FLV are found by their name only, because macOS cannot open them.
- **Not possible yet:** what is said in a video, and the library of Photos.

## Window layouts

Moves the window in front to a place on its display. Nothing runs, listens or is measured while nobody asks for it, apart from the shortcuts that the user has set.

### From where

| Where | What happens |
|---|---|
| Shortcut | The quickest way. Every place can have keys of its own |
| Page "Windows" of the panel | Shows the application in front, all places as small pictures, "Other display" and "As before". The panel stays open, so that another place can be tried |
| Radial menu | A ready folder with eight places. The direction of the hand is the direction of the window: up is the upper half, up and to the right the upper right quarter. Any other place can be put on the menu or into a folder |
| Quick button | Any place, added with "Add a window place". None is there at first |
| Search | The name of a place and Return |

### Places

- **Halves:** left, right, top, bottom. **Whole:** the whole screen without hiding the menu bar, and the middle with the size that the window has. **Quarters:** four corners. **Thirds:** a third or two thirds on the left, in the middle, on the right.
- **Own places,** up to twelve: width and height, each in percent of the free room or in points, one of nine positions, and a name. The fields begin with the size of the window in front. "Place" only moves the window, "Save" keeps the place.
- **Other display:** the same place there. A window that is in no place keeps its size and its relative position, and gets smaller only if it does not fit. With more than two displays they follow each other from left to right, then again from the first. With one display there is no button.
- **As before:** the size and the place that the window had before NimbTray moved it, also after several moves in a row, and on the display where it was. If the user has moved it by hand since, that is the new "before". It is kept in memory only, for the last fifty windows.

### The same shortcut again

- **Size,** the choice at first: a half becomes two thirds, then one third, then a half again. For a quarter it is the width. The second and the third number can be typed. Or **other display,** or **nothing.**
- It counts as "again" when the window still is where the last press has put it, however long ago that was, also if that press was in the panel or has moved it to the other display.
- The whole screen again goes back to the size before. Thirds, the middle and own places stay as they are, or go to the other display with that choice. "Nothing" is meant for the whole screen as well.
- In the panel, on the radial menu and in the search a press always does what the picture shows.

### Shortcuts

- None at first, because macOS gives the same keys to two programs without a word. **Ready set** gives keys to the places that have none: Control, Option and an arrow for the halves, Return for the whole screen, C for the middle, 1 to 4 for the quarters, Z for "As before", N for the other display. On Windows it is Control, Alt and Shift with the same keys, because Control and Alt write letters on many keyboards. Keys that do something else in NimbTray already are left out.
- The tiling of the system stays as it is, with its own keys: Fn and Control on macOS, the Windows key on Windows. NimbTray takes none of them and changes no setting of the system.
- All of them are on the page "Windows" of the settings. The page "Shortcuts" has one line that leads there.

### Room

- **Gaps** between windows: none, 8, 16 or a typed number of points up to 100, and a switch for the edges of the display. Without at first.
- The menu bar, the Dock and the taskbar stay free, also at the side. One that hides itself takes no room.
- **Stage Manager:** the strip with the other windows stays visible. A switch gives its room to the windows. It is there only while Stage Manager shows the strip.
- **Several displays:** the window belongs to the one that has the largest part of it. Each display has its own scale.

### Windows that are special

| Window | What happens |
|---|---|
| Has a smallest size larger than the place | Gets as small as it can and stays at its edge. It never leaves the display |
| Has a fixed size, as many dialogs do | Keeps it and goes to the edge or the corner of the place |
| Changes its size only in steps, as a terminal does | The rest of the room is on the inner side |
| A sheet or a question on a window | The window behind it moves with it |
| Full screen on macOS | Leaves it first, then goes to its place |
| Full screen on Windows | Stays, and a notification says so. Windows has no common way out of it |
| Maximized or snapped on Windows | Is restored first |
| Minimized or hidden | Is not in front, so it is left alone |
| The desktop, the Dock, the taskbar, our own panel | Are no windows here |
| Runs as administrator on Windows | Cannot be moved by NimbTray, and a notification says so |
| The program does not answer | The attempt ends after half a second |

### What the user is told

- Nothing when it worked, because that is seen. Otherwise one short notification without a sound: no window, one display only, the window cannot be moved. On the page of the panel it is in the first line instead.
- **Without Accessibility** on macOS the page shows one button for it. A shortcut, a quick button and the radial menu open the page "Permissions". Windows needs no permission.
- The title of a window is read only while the page of the panel is open. It is never stored or written to the log.

### Left out

Dragging a window to an edge: macOS 15 and newer and Windows do it themselves, and it would mean to follow every movement of the mouse all the time.

## Windows, capture (0.4)

- Screenshot of an area, window or screen. [Window layouts](#window-layouts) are there already.
- A new screenshot waits on the island for a few seconds and can be dragged straight into another app.
- Later: annotation, text and QR code recognition, colour picker, screen recording, camera check before a call.
- Later: more [quick buttons](#quick-buttons), such as empty trash and eject drives.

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
