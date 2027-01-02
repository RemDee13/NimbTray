# Performance budgets

The budgets are **targets**. Results are added below as they are taken, with machine, OS and build.

## Results

2026-12-26, development build 0.0.0, MacBook Air M2 with 8 GB, macOS 27.2, all modules on, nothing playing. The clipboard history was off, so its timer is not in these numbers. The computer was busy with other work.

| Metric | Result | Target |
|---|---|---|
| CPU, panel closed, 40 s, with AI limits, shelf and notes on | 0.000% of one core. 0.050% and 0.067% in runs under heavy load | met, but the 10 min run is still to do |
| CPU, panel closed, 40 s, while the island counts the seconds of an AI question | 0.18% of one core, under heavy load of other programs. 19 MB for the app | none |
| CPU, panel open, 40 s, nobody touches it | 0.63% of one core | none |
| Memory, panel closed, never opened | 18.4 MB with the music helper | met |
| Memory, panel closed, after 30 openings and 15 s of rest | 15.8 MB for the app, plus about 4 MB for the helper | met |
| Memory, panel closed, 2 s after five quick openings | 29.5 MB with the helper, falls back later | met |
| Memory, panel open, after reading AI limits | 32.3 MB with the helper | met |
| Idle wakeups, panel closed, 15 s | 0 | met |
| Cold start to the first window | about 0.4 s | **not met**, repeat on an idle computer |
| Version 0.1.0 installed from its disk image, panel closed, never opened | 20 MB for the app, 5 MB for the music helper. About 0.05% of one core from 15 s after the start on, under load of other programs | met |
| Version 0.1.2 from its disk image beside version 0.1.1, panel closed, never opened, notifications of other applications off, 2026-12-28 | 18 MB for the app, as 0.1.1, and 4 MB for the music helper. Both used 0.07 s of processor time in 30 s, about 0.2% of one core, on a busy computer | the same as 0.1.1 |
| Version 0.2.0 before its release beside version 0.1.2, both just started, panel closed, 2026-12-28 | 17 MB for the app and 15 MB for 0.1.2. 0.03 s and 0.02 s of processor time in 30 s, about 0.1% of one core | met |
| Readings in the menu bar, every 2 s, the first 9 s after the start | 35 ms of processor time in 5 s with three of them, 43 ms with six, under 1% of one core. macOS draws the item once more for every space in full screen: with three of them it was 1.7% on the same M2. 5 ms while an application fills the screen, because nothing is measured or drawn then | met |
| Text of a picture in another process | 0.3 s of processor time and 0.7 s to wait. The very first time took 100 s, because the system prepares its model | met |
| Version 0.2.0 from its disk image beside version 0.1.2, panel closed, never opened, notifications of other applications off, 2026-12-28 | 18 MB for the app and 0.06 s of processor time in 30 s, both the same as 0.1.2, on a busy computer | the same as 0.1.2 |
| The same program with the thrifty mode of the system's allocator and without it, two copies side by side doing the same, 2026-12-28 | Panel open: 28 MB instead of 48. After 28 changes of page: 30 instead of 51. 2 s after it was closed: 16 instead of 18, and after 20 s: 17 instead of 19. Processor time of the whole run: 1.5 s and 1.7 s | met |
| Version 0.4.0 beside versions 0.3.1 and 0.2.0, factory settings, panel closed, never opened, 2026-12-30 | 19 MB for the app in all three, and 5 MB for the music helper. From two minutes after the start on, 0.32 s of processor time in 244 s, 0.13% of one core. Version 0.3.1 took 0.34 s and version 0.2.0 0.32 s. The computer was busy | met |
| Version 0.4.0 in its first three minutes on a computer under heavy load, 2026-12-30 | 0.86 s of processor time in 103 s, falling from 1.0% to 0.6% of one core. The same with AI limits and notifications off | none |
| Version 0.4.0 in daily use with nearly everything on, 2026-12-30 | 54 MB with its helpers and 0.48 s of processor time in 25 s, about 1.9% of one core, while Claude Code was working | none |
| Version 0.5.0 from its disk image beside version 0.4.2, factory settings without notifications of other applications, icon and search for updates, panel closed, never opened, 2027-01-02 | 14 MB for the app and 4 MB for the music helper in both. From two minutes after the start on, 0.06 s of processor time in 120 s, and 0.08 s for 0.4.2. In the first minutes a helper of 16 MB prepares the reading of text, in both | met |
| Program size, version 0.2.0 | 29.1 MB for Apple silicon, 33.0 MB for Intel. The map, the cities, the holidays and fourteen languages are in it | none |
| Download, version 0.2.0 | 14.0 MB as a zip for Apple silicon, 15.4 MB for Intel. The disk image for both is 21.7 MB. In version 0.1.2 they were 11.7 MB, 12.8 MB and 18.5 MB | zip for Apple silicon met. The disk image is over 15 MB and under the limit of 30 MB |

The first launch of a new build takes 1.5 s or more, because macOS checks the file. Not measured yet: trigger to first frame, animation smoothness, any other computer or system.

Two earlier runs with an open panel showed 3.2% and 4.2%. The panel was on the screen then, where it can be pressed and pointed at. That is the likely cause, but it was not recorded. The measured copies now open beside the screen and stay open.

### Counting AI usage

The logs of Claude Code and Codex are read only while the AI page is in front. On the same computer they take about 10 GB.

| Metric | Result |
|---|---|
| First count | 8.0 s in the background, first numbers after 0.4 s |
| Every later start | 0.06 s, because the sums are saved |
| Page in front, after the count | 0.6 to 0.7% of one core |
| Memory with the page in front | 39 MB for the app, 64 MB at the peak of the first count |
| Saved sums | 2.2 MB, readable only by the user |

### System page

2026-12-26, the same computer, `measure` build. Two copies side by side beside the screen, 25 s of rest and then 25 s of counting, twice. The computer was busy compiling, so repeat this on an idle one.

| Metric | Result |
|---|---|
| CPU, page in front | 0.52% and 0.48% of one core |
| CPU, home page in front | 0.36% and 0.40% of one core |
| Memory, page in front | 33 MB for the app, 28 to 29 MB with the home page |
| One sample of everything | 0.66 ms in the median, 1.19 ms at most |

The samples are taken on the main thread. They are short, so a thread of their own would only cost memory.

### Notifications

2026-12-26, the same computer, `measure` build, display at 60 Hz. A copy that shows one banner for 4 seconds next to a copy that shows none. The computer was busy.

| Metric | Result |
|---|---|
| CPU, one banner from beginning to end | 0.29 s of one core, about 0.16 s to come and 0.13 s to go |
| CPU while it stands still, 4 s | 1 ms |
| CPU after it has gone | the same as without a banner, apart from one time when its window is released |
| Memory | 5 MB more while it is on the screen. The system took it back within 10 s in one run, and not within 30 s in another |

The work of the system's window server, which draws the glass, is not included. About half of our own time goes into converting the colours of the picture for the display. That happens in every window, so a better way to hand over pictures would help everywhere.

2026-12-27, the same computer, `measure` build, panel closed. Version 0.1.1 next to the build that shows the notifications of other applications, once with that switched off and once switched on. 25 s of rest, twice. The computer was busy.

| Metric | 0.1.1 | Switched off | Switched on |
|---|---|---|---|
| CPU at rest, 25 s | 0.01 s | 0.00 to 0.01 s | 0.00 to 0.01 s |
| Memory at rest | 16 MB | 16 MB | 16 MB |
| Threads | 4 to 6 | 4 to 6 | one more |
| CPU for 6 notifications within 12 s | | | 0.38 to 0.41 s of one core, with their banners |
| Memory right after them | | | 19 MB |

### Radial menu

2026-12-26, the same computer, optimised builds, panel closed, AI limits and music off, 40 to 45 s. Copies side by side while somebody used the trackpad almost without a break. The system then sends about 60 events a second.

| Metric | Result |
|---|---|
| CPU, listening all the time, the first version | 0.58% of one core more than version 0.1.0 |
| CPU, with a pause of 100 ms once the fingers cannot become a tap | 0.23 to 0.25% more |
| CPU, tap with four fingers switched off | 0.00%, version 0.1.0 had 0.03% beside it |
| Memory, menus closed | 18 MB, as in version 0.1.0 |

Nothing comes while no finger is on the trackpad. The menu of the icon and the radial menu have a window only while they are open.

### World time

2026-12-28, the same computer, with other programs being compiled. Optimised builds. Two copies side by side for 70 s, one with this page open and one with the notes.

| Metric | World time | Notes |
|---|---|---|
| CPU in 70 s, page open | 0.32 s | 0.24 s |
| Memory, page open | 25 MB | 24 MB |

| Metric | Result |
|---|---|
| Program | 1.07 MB more than the build without the page |
| Program, compressed | 0.41 MB more |
| Tables of places, codes and land in it | 270 KB, 119 KB compressed |

- The tables are read when the page is opened for the first time. The map is drawn once for its size and colours.
- With the page closed nothing of it runs.
- Windows has the zones in its library ICU, which is loaded with the first look at the page and stays until the end of the program. All 374 zones of the map took 54 to 108 ms with the same library on macOS, in a build without optimisations. Not measured on Windows.

### Emoji, GIFs, pictures and stickers

2026-12-27, the same computer. Optimised builds, a copy of the last release beside the new one, 38 s with everything closed.

| Metric | Result |
|---|---|
| CPU, closed | 0.08 s, the same as the release beside it |
| Memory, closed | 14 MB, the same as the release beside it |
| Memory, window for emoji open | 28 MB |
| Memory, 9 s after it was closed | 17 MB |
| From the wish to the window | 8 to 11 ms, up to 135 ms while other programs were compiled on all cores |
| From the wish to the first emoji | 32 ms, up to 380 ms in the same case |
| Program, compressed | 0.5 MB more, most of it the icons and the names of the emoji |

- The window, its lists, its pictures and its threads exist only while it is open. One thread reads the pictures of the tiles in sight. The tabs for GIFs and pictures have a second one that asks the service, and one more while a GIF moves under the pointer. All of them sleep until they are asked and end with the tab.
- At most 60 pictures of the internet are kept in memory.

### Search

2026-12-28, the same computer, `measure` build, copies side by side beside the screen, busy compiling.

| Metric | Result |
|---|---|
| Memory, everything closed, 22 s after the start | 17 MB |
| Memory, empty window | 23 MB |
| Memory, window with results and small pictures | 40 to 45 MB |
| Memory, preview of a video | 41 MB |
| Window with results that nobody touches | 0.07 to 0.11 s of processor time in 10 s |
| Names of 102,040 files | 1.6 s for the first look, 8.7 MB on the disk. Later 14 ms to open them and 11 ms to see that nothing is new |
| A search in those names | 12 to 28 ms |
| A search in 10,000 pictures with 60,000 texts of 260 letters | 0.06 s, and 1.2 s for a word that is on every one of them |
| Those pictures on the disk | 38 MB |
| Translation, the first one after a while | 4 to 5 s, the system wakes up |
| Translation, the next ones | 0.2 to 0.4 s for a word, 0.5 to 1 s for a sentence |
| The helper for translations, only while the window is open and only after the first one | 8 MB, 0.24 s of processor time for three translations, nothing while it waits |
| A downloaded language, Russian to Greek through English, once it is loaded | 3 to 4 ms for a word, 24 ms for two short sentences |
| The process for downloaded languages, only while the window is open and only if one is needed | 23 MB with four models, nothing while it waits |
| The model for descriptions, one picture | 0.2 s with one thread, 0.12 s with two, 0.08 s with two threads and seven at once |
| The model for descriptions, one phrase | 0.12 s with two threads, 0.05 s to open it |
| Memory of the second process with the model | 162 to 179 MB at the peak, only while it looks |
| Memory of the process for phrases | 98 MB, only while the window is open and only after the first phrase |
| The second process, 8 pictures and 2 videos of 12 and 80 s | 4.5 s, 2.1 s of processor time, 131 MB at the peak |

- The first picture of all takes a minute or two, or more on a busy computer, because macOS prepares its model for text. A new version of the program does not need it again. A process that has to end in the middle of it does not blame the picture.
- The window, its three threads and its pictures exist only while it is open.

## Budgets

| Metric | Target | Release blocker |
|---|---|---|
| CPU, panel closed, 10 min average | ≤ 0.1% of one core | > 0.5% |
| Timer wakeups, Core modules, panel closed | 0 periodic | any periodic timer not listed below |
| Memory, panel closed, helpers included | ≤ 30 MB | > 50 MB |
| Memory, panel open | ≤ 60 MB | > 90 MB |
| Trigger to first frame | ≤ 50 ms | > 100 ms |
| Open animation | 60 fps at 2x scale | visible stutter |
| Cold start | ≤ 300 ms | > 1 s |
| Download size | ≤ 15 MB | > 30 MB |

Memory means physical footprint on macOS, private working set on Windows and PSS on Linux. Plain RSS counts shared system libraries and is not comparable.

## Allowed background timers

| Module | Timer | Why |
|---|---|---|
| Clipboard, macOS only | about 1 s, with tolerance | macOS has no clipboard change event |
| Island, running clock of an AI question or a countdown | one single-shot timer at the next full second, and after an hour at the next full minute | the digits change |
| Island, music bars | 240 ms, only while music plays and nothing with a higher place hides them | they move. Reduced motion stops them |
| Sound of single programs, macOS only | the thread of Core Audio, about 94 times a second, only while a changed program plays | the sound passes through the app |
| Island, time | one single-shot timer at the next full minute, on the wall clock | the digits change |
| Island, network or processor | 2 s, or 1 to 10 s if the user wants | the system reports no change of a load |
| Warning about a full disk, on at first | 10 min | the system has no event for it |
| Room on disks in the network, only while the page of the readings is open or their warning is on | 30 s at the soonest, on a thread that ends after each look | a server that has gone keeps the one who asks waiting |
| Warning about heat or memory, off at first | 30 s, together with the disk | the same |
| Music, the line on the home page | one single-shot timer after the music has stopped, 5 min at first | nobody needs a player that has nothing to play |
| Island, memory without the other two | 10 s | the same, but it changes slowly. All three stop while the island is hidden, and on macOS also while the display sleeps or is locked |
| Island, after the last sign of work of an AI tool | one single-shot timer: 2 min for Antigravity, 30 min for the others | a tool that was closed in the middle writes no end |
| Island, after music has stopped | one single-shot timer of 4 s | players stop for a moment between two tracks |
| Island, after the charger was plugged in | one single-shot timer of 4 s | the charge has to leave again |
| Panel that shows its look while a slider moves | one single-shot timer of 2 s after the hand has let go | it was opened only to be looked at |
| Notifications of other applications, macOS only: after the first change of the window that shows them | one single-shot timer of 40 ms on a thread of its own, 250 ms for a window without anything in it | one notification brings dozens of changes, and an empty window has to go back |
| The same, when the program that shows them has ended | 1 s, doubled up to 60 s, only until it runs again | the system starts it again by itself, and nobody tells when |
| World time, only while its page is in front | one single-shot timer at the next full minute, on the wall clock. None while a typed time is shown | the digits change |
| Notification about Focus modes, macOS only, off at first | 1 s, on a thread of its own: one question to the menu bar | an observer would also get the events of other applications |
| List below the island | one single-shot timer for the oldest one, and 1 min while the list is seen | they leave after the chosen time, and their ages are shown |
| Pause of the notifications or the clipboard, and the quiet hours | one single-shot timer on the wall clock for each of the two, at the next beginning or end. None without a pause with an end and without the hours | it has to end then, also after the computer slept |
| The same while the menu of the icon is open | one single-shot timer at the next full minute | the minutes that are left are shown |
| Notification that waits for the end of a Focus mode, macOS only | 30 s, only while something waits: one question to the menu bar | an observer would also get the events of other applications |
| Full screen, Windows only, while the island hides there or a notification waits | 10 s | Windows sends no event for it |
| Island, volume or brightness after a key | one single-shot timer of 1.6 s | the level has to leave again |
| Question about the keys, only on macOS and only until it is answered | one single-shot timer of 2 s, at most twice in a run: after the start and after the first level that the system shows as well | the question comes after the island or the level, not over it |
| Answer to that question, after "Allow" was pressed | 1 s, until the permission is there, 3 min at most | macOS documents no event for it |
| Island, a pressed capsule on a display without a camera | one single-shot timer of 2 s, only while it is pressed | a long press takes it off its place |
| Music, an application that begins to play sound without a track | one single-shot timer of 1.5 s | the sound of a message is not worth a place |
| Battery, Linux only, on a computer that has a battery and no UPower | 60 s, on a thread of its own | the kernel tells of the charger, but not of every charge |
| Keep awake with an end time | one single-shot timer on the wall clock | the session has to end, also after the computer slept |
| Keep awake with chosen applications, Linux only | 10 s, only while such applications are chosen: the names of the running programs | no desktop tells every program about the start of another one |
| Keep awake, after an AI tool has finished | one single-shot timer of 1 min, only with "While AI works" | the next question often follows |
| Island on the display with the pointer, macOS | movements of the pointer, with a pause of 250 ms after each, only with that choice and two displays | the system has no event for a change of the display |
| The same on Windows | 500 ms, only with that choice and two displays | the same |
| Island on every display, music bars | 240 ms for each display, only while music plays | they move |
| Place in the track | 1 s, only while the panel is open or the details hang below the island | the time runs |
| Shelf, after a paste that found nothing | one single-shot timer of 2.5 s | the words leave again |
| Text of a picture, while it is being read | one single-shot timer of 1.5 s | if it takes longer, the user is told |
| Text of a picture, macOS only, after the start and after another language was chosen for it | one single-shot timer of 20 s | the system gets ready for reading when the start is over |
| Page of the readings, after a disk could not be taken out | one single-shot timer of 4 s | the same |
| Calendar, the reminder | one single-shot timer on the wall clock for the next event, none while there is none | it has to come in time, also after the computer slept |
| Island on the display with the pointer | movements of the pointer, with a pause of 250 ms after each, only with that choice and two displays | the system has no event for a change of the display |
| Auto relief, off at first, and lasting limits | 5 s: the load of the processor and the state of the memory. The programs are read only when one has to be found | the system reports no change of a load |
| List of programs, only while it is in front | as often as the page of the readings | the numbers have to be current |
| A program with a percentage | 100 ms in the second process, 500 ms while the program needs less than it may have | the pauses are what holds it back |
| Readings in the menu bar, macOS only | one single-shot timer, every 2 s or 1 to 60 s, only while a measured reading is on. For a running clock beside the icon, its next change | the numbers have to be current. Off after the installation, and it stops while the display sleeps or is locked |
| Island over a game, macOS only, after another application or another space came to the front | two single-shot timers of 0.6 s and 5 s, only while the island hides in full screen | a game hides the menu bar when it has loaded, without an event |
| Readings in the menu bar, after their width, their place or the application in front has changed | one single-shot timer of 300 ms | macOS hides an item without room and sends nothing about it |
| Timer and pomodoro | one single-shot timer on the wall clock for the next end, then one 10 min after the last | it has to ring, also after the computer slept, and then be forgotten |
| Timer, after its end | 4 s until somebody looks, 5 min at most, only with the sound on | the sound comes again |
| Window for emoji, after a picture was inserted | one single-shot timer of 1.5 s | the clipboard gets back what it held |
| Window for stickers, after a press beside it | 60 ms, only until the button of the mouse is let go | a picture may be dragged from there, and then the window stays |
| Cleaning mode, only while it is on | one single-shot timer for its next change, and one look each second whether the block still holds | it has to go dark, to end by itself, and to end when the screen is locked |
| Presenter mode, only while something moves on its own, such as a ring that fades | 16 ms | it has to look smooth. Without a movement nothing is drawn |
| Presenter mode, only while it is on | one single-shot timer until the keys leave, and one look every 10 s whether the system still lets us see them | the sign on the island has to be true |
| Pointer for the audience | one single-shot timer of 0.25 s after its key goes down | the key can be the beginning of a shortcut |
| A program that was told to end | one look after 2 s and one after 5 s | it is forced then, and the line says if it stays |
| Calculator, after a result was copied | one single-shot timer of 1.2 s | the sign that says so has to leave again |
| Search, looking at pictures and videos, only while something is unseen and only after "Start" | one single-shot timer until nobody has touched the computer for 5 min | the system does not tell when somebody has gone |
| Search, the time of a video in its preview | 200 ms, only while it plays | the time runs |
| Search, only after a letter of a text that has to be translated | one single-shot timer of 0.3 s | not every letter is worth a translation |
| Search, after something was copied | one single-shot timer of 1.2 s | the sign that says so has to leave again |
| Updates | 1 h: whether a day has passed since the last check. Only then the network is used | the dot in the icon has to appear without a restart |
| Tap with four fingers, only while a finger is on the trackpad | one single-shot timer of 100 ms, again and again until the finger goes | it listens again after a pause, see [radial menu](#radial-menu) |

Any new entry needs a line here and a note in the [decision log](decision-log.md).

"While these apps are open" and a microphone that is off need no timer. The system tells about applications that open or close and about changes of the sound devices, and the app listens only while there is a list or while the microphone is off.

**The sound of single programs** costs nothing while every program is as usual: no thread, no timer, only the event of the system that a program began or stopped to play, and that only with the function on. Two copies side by side for 40 s, with the panel closed and nothing playing: 0.01 s of processor time with the function, less than that without it, and three threads each. Measured on 2026-12-28 on an M2 with a trial program and one changed program: 0.23 to 0.28% of one core in our process and about 2% more in `coreaudiod`, which is the part of macOS that hands the sound over. Mixing eight programs took 5.5 µs for each part of 10.7 ms. The way through us adds 24 ms. On Windows the system does the work.

The text of a picture is read by a second process of about 75 MB that lives for a second. Before the first reading macOS builds its models, with one core at work: 69 s on an M2 on 2026-12-29. It keeps them for this program until the next version of macOS, also through updates of NimbTray. So 20 s after each start a process of that kind reads two tiny pictures of our own and ends. When the models are there, this takes 0.2 s of processor time or less. It does not run while the function is off.

"Text from screen" starts that process together with the cross, so it loads while the user draws. The text of a small area was there 0.16 to 0.35 s after the picture on the same M2, and of a full screen of 44 lines after 0.5 s. Now and then Vision never finishes, seen twice in nine readings that had to build the models. Another process gets the picture then, after 3 s, or after a minute while the models may still be missing.

Pictures and videos are looked at for the search by another process of that kind, of about 130 MB at the peak and with the lowest priority of the system. It begins only after "Start", on the charger and when nobody is at the computer, and ends at the first key or when nothing is left.

"Text from screen" looks every 50 ms whether the picture has come, only while the user has the cross of the system, for a minute at most.

The [update check](updates.md#check) needs no timer. It runs when the panel opens and the last check was more than 24 hours ago by the wall clock.

Taking the keys for the volume and the brightness needs no timer and no thread. The system wakes the app for the media keys, for presses of the mouse buttons and for a few rare events of the same kind, not for ordinary keys or movements of the pointer.

After an answer of an AI tool that took place with the panel closed, the tool of that service may be started once to read its limits, at most every 15 minutes, and only while the notification about a nearly used limit is on. A limit that was announced has one single-shot timer on the wall clock for the moment when it is full again.

While the panel is open on Home or on the page of the timer, and the timer, a pomodoro or the stopwatch runs, its digits are refreshed once a second, just after each full second. On other pages and in a closed panel this refresh stops.

While a program is held back, a second process of our own program waits on a pipe until the app ends or wants something else. Without a percentage it has no timer. With one it took 4 MB and 0.1% of a core on 2026-12-28, and a lasting limit for a program that does not run cost the app itself another 0.1%.

While "Keep awake" holds the lid on macOS, a second process of our own program waits on a pipe until the app ends. It has no timer, used 0.01 s of processor time to start and takes 2.6 MB. After a crash it sleeps once for 30 s before it takes the setting back.

The notifications of other applications have a thread of their own, because the program that shows them answers slowly and would hold the interface. It sleeps until that program says that its window has changed. An own sound for them starts `osascript` for about 0.3 s when it is chosen and once more when NimbTray ends, never for a single notification.

The calendar has a thread of its own, because the calendars of the system can take their time. It sleeps until something is asked or the system says that an event has changed, and it exists only while the page or its settings are open or a reminder is wanted, and only with the permission. Holidays are loaded one after the other by a thread that ends with the last one, and it starts only when the page or its settings are open. After the network has failed, the page asks it again after an hour at the earliest, when it is opened.

The open menu under the icon counts as an open panel for the digits of the timer, the minutes of "Keep awake" and the AI limits, which are looked at every 30 seconds. It has no timer of its own: the modules say that something has changed, and the menu copies it once per turn of the event loop. A closed menu copies nothing.

Tried on 2026-12-26 with a development build and only Keep awake and the timer on: a running countdown used 0.00 s of processor time in 40 s with the panel closed, and 0.14 s in 45 s with the panel open.

## Short-lived helpers

AI limits and the speed test start another program, read its answer and stop it. On 2026-12-26 Codex took 1 to 2 s and up to 138 MB of resident memory, Antigravity 3 to 4 s and up to 198 MB, Claude Code 5 to 8 s and up to 176 MB. Such helpers are not part of the closed-panel budget, so they must not stay running: one at a time, always with a timeout. See the [reading rules](ai-limits.md#reading-rules).

The speed test of macOS runs for 12 s or as long as the user has chosen, and only after a press. NimbTray reads its numbers five times a second on a thread that ends with it. On 2026-12-28 a test of 6 s took 342 MB of traffic on a line with 469 Mbit/s, and the tool up to 70 MB of memory.

The exchange rates need the `curl` of the system too, at most once a day and only when somebody calculates with a currency. The answer has 3 KB.

The update check starts the `curl` of the system at most once a day. A trial on 2026-12-26 took 0.3 to 0.9 s and 4.7 MB of memory.

## Rules

- Sample system readings only while they are visible, 1 to 2 s apart.
- Stop animations when nothing moves. No hidden or looping decoration.
- Decode artwork at display size and keep one image.
- Release panel buffers after the panel has been closed for a while.
- Slow down sampling in low-power mode.

## How we measure

`cargo xtask budget [seconds]` starts a closed and an open panel from a release build, waits 25 seconds for them to settle and for the AI tools to end, samples for 40 seconds and prints a table. Both copies sit beside the screen, so the pointer does not change the result, and the open one ignores presses outside. Helper processes are included. A ten-minute run is done before each release. Shared CI machines are too noisy for CPU and timing limits, so CI enforces only binary size.
