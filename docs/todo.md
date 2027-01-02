# TODO

## Next, in this order

1. **The menu and the settings, in five steps,** with a trial version after each. The logic is in [functional-spec.md](functional-spec.md#three-levels-of-control).
   1. Menu with rows and pages, a settings window with one page per function. Built, waits for a trial.
   2. Shortcuts for everything on one page: done, with the pages "Panel" and "Keep awake". The radial menu: own names, icons, colours, folders, dragging and music are done. Own keys for a button and more ways to open it are left.
   3. Notifications: a pause, quiet hours and the latest ones are done. Own thresholds and a choice of sounds are left.
   4. Clipboard: a pause, excluded apps, files and pictures, how many entries are done. Timer, AI limits, sound and capsule: the rest of their choices.
   5. Music, System, Shelf, Notes: their choices. Rows of the menu can be hidden and moved.
   Found by the full check of 2026-12-27, to be settled within these steps:
   - Windows: brightness and the start of the media service can hold the interface, a log folder that appears later is not followed, and the last seconds of typing are lost at sign-out.
2. **Versions 0.2.0 and 0.3.0 are out since 2026-12-28 and 2026-12-29.** Left are the live checks below that need a person: the calendar with real accounts, text from the screen, two displays, a real external disk. Also from 0.1.2: search for GIFs and pictures with real keys, and inserting them into Messages, Telegram and a browser.
   - Calculator: a button for it on the radial menu, and a trial on Windows.
3. **Rustyard:** the application is prepared.
4. **Windows:** version 0.2.0 by hand on Windows 11: two displays, World time, calendar, calculator. Then the update from inside the program. Written for 0.3.0 and not run on Windows yet:
   - The island on the second display stays there, and the wheel, the emoji window and the menu close with a press beside them.
   - A display is remembered by its screen, not by its number. Whoever has chosen one in 0.2.0 has to choose it again.
   - The search: only its types are checked, and nobody has seen it there. The names of languages for its translations come from the ICU of Windows, and which language a text is in is asked there too. The engine of the downloaded languages runs there, with 36 to 125 ms for a sentence on a virtual processor of GitHub. A real computer is not measured.
   - Copies are not lost while another program holds the clipboard, a player that tells its track late shows up, and a tool for the AI limits ends together with everything it started.
5. **Version 0.4.1 is out since 2026-12-30 and repairs what was reported from a Windows computer:** the search window stayed one line high, and the panel closed after a few presses. The trial on a Windows machine (`windows-trial.yml`) showed both in 0.4.0. Left is a look on the computer that showed them. Still missing there: the preview with the space bar, the dot of running programs, and a window of our own for emoji, GIFs and stickers.
6. **Bugs that are left from the search of 2026-12-28:** a headset with a microphone that is pulled out while it is off, which needs a real one. In the twelve newer languages the date of World time is taken only in numbers, not with the name of a month. Holidays of a program that runs for months are not asked for again.
   Found by reading the code on 2026-12-30, and each needs a trial with the real thing first:
   - A volume of a single program: a first look that fails, for example right after the start with wireless headphones, counted as a refused permission. Since 0.4.2 there is a second look before that. Not tried with headphones.
   - "Keep awake while AI works" with a closed lid, over an update or a crash. The clean-up now waits for the reason to come back, but no real lid was closed for it.
   - A game or a player that hides the menu bar later than 0.6 s after it came to the front kept the island over it. Since 0.4.2 there is a second look after 5 s. Not tried with a game.
   - Windows: icons are read while the interface waits, which can be felt with files on a sleeping or a network disk.

## M0 spike

- [x] Rust toolchain and workspace
- [x] macOS top-edge panel with our own host
- [x] Focus stays with the user's app at launch and when the panel opens
- [x] `cargo xtask budget` and first numbers in [performance.md](performance.md)
- [x] Media adapter on macOS 27
- [ ] Hover with a real pointer, Spaces, full-screen apps, several displays
- [x] Panel on Windows, tested by hand on a Windows 11 computer
- [x] Check that a self-signed certificate keeps macOS permissions across updates

## 0.1 Core, in this order

- [x] AI limits: crate, data model, helper runner with timeouts ([specification](ai-limits.md))
- [x] AI limits: ChatGPT plan through Codex, Gemini through Antigravity
- [x] AI limits: Claude, compared with a signed-in command-line tool
- [x] AI limits: room for a third limit, left or used, choice of services, three gauges
- [x] AI limits: check that NimbTray itself may read the Claude app's file
- [x] AI limits: page, states, pace mark, short view on the home page, settings
- [x] AI usage: amounts, current work, bars, models, projects, activity, from local logs
- [x] A press on the island opens the panel, a press outside closes it
- [x] The panel opens over a browser in full screen on macOS. Version 0.4.1 did it at first and stopped after an application had left the full screen. Repaired in 0.4.2, seen by the user
- [x] A log of errors and events in the data folder
- [x] The log in the settings, page "About": a switch, what is written, copy, show the file, clear
- [x] The island grows under the pointer, and the panel grows out of it. On Windows the capsule at the top centre does the same
- [x] New look for the panel and the settings: light instead of colours and cards
- [x] Island: what goes on at rest, chosen values, details under the pointer
- [x] Island: moving it with a long press where there is no camera
- [ ] Island: volume and brightness after a key, applications that play sound without a track, an icon in the bar. Written, still to be tried on a Mac
- [ ] Sound without a track on Windows, through its audio sessions
- [x] Sound of single programs on macOS: levels, a device of their own and wireless headphones, heard by a person
- [ ] Sound of single programs on macOS: a call, Safari, sleep, a refused permission, and headphones that go while a program really plays on
- [ ] Sound of single programs on Windows: written, a first look by somebody
- [ ] Sound of single programs: keys for the program in front, one program on two devices, a delay in milliseconds for a device
- [x] Icon on Linux, with the library `ksni`
- [ ] AI limits: alert
- [ ] AI limits: file activity trace, proof that no credential file is opened
- [ ] AI limits: own JSON file, after the three services work
- [x] Keep awake: switch, durations, a chosen end, time left, mark on the island, battery stop, settings
- [x] Keep awake: the mark is beside the camera cutout, not under it
- [x] Keep awake: the lid on macOS, with the permission, a crash, a new version and the end of the time
- [x] Keep awake: a real lid, on battery, closed for 14 s on 2026-12-27. No sleep, no "Clamshell Sleep" in `pmset -g log`. Without the setting the same computer slept after 5 s
- [ ] Keep awake: the lid closed for an hour or longer, then the same look into the log
- [ ] Keep awake: the lid on Windows and on Linux
- [x] World time: zones on Windows, from its own library ICU
- [ ] World time: a look at the page on a real Windows, and at the zone it finds there
- [ ] World time: real borders of the zones, if the nearest city turns out to be wrong too often
- [ ] World time: Russian names of the smaller cities, read by a second person
- [x] Readings: page with processor, memory, disk, network and temperatures
- [x] Readings: every disk with its name, open, take out, hide, and warnings that name the disk
- [ ] Readings: a plugged in disk and one in the network, live. Letters of disks on Windows
- [ ] Readings: try the temperatures on other Macs than an M2
- [x] Notifications: banner, settings, battery and keep awake
- [x] Notifications: connect AI and the timer
- [x] Notifications of all applications on macOS: caught, shown, opened, kept in a list below the island, with settings for all and for each one
- [x] Notifications of all applications, live on macOS 27.2: a press on a banner and on a line of the list opens the place it came from, one that stays until it is answered stays in the island too, a widget on the desktop keeps its place
- [x] Notifications of all applications: the window of the system comes back after an ordinary end, after `kill`, and after a crash with the next start, also with the notifications switched off
- [ ] Notifications of all applications: a real call with its buttons, a locked screen, two displays, macOS 27.3
- [ ] Notifications of all applications on Windows and Linux
- [ ] Pause of notifications and of the clipboard on Windows: the icon has a plain menu of the system there, so nothing starts one
- [ ] Focus modes: our own notification waits while one is on and comes at its end, with a real mode
- [ ] Sound "as macOS plays it": over an application in full screen the sound of macOS is still heard
- [ ] Two tests that fail now and then: `gallery::tests::a_new_wish_ends_the_old_one` on a busy computer, `search::translator::tests::a_word_has_the_same_language_every_time` when macOS names no language for "привет"
- [ ] Notifications: wait for a real AI limit at 90% and for its reset
- [ ] Notifications: try them with an application in full screen, a mirrored display and a locked screen
- [ ] Notifications: Do not disturb on Windows, through `NotificationMode`
- [x] Settings window: theme, panel style, language, opening, modules
- [x] Settings of the program: size and transparency on sliders with the real panel beside them, accent, theme of the system, animations, order in the island, quiet hours, levels of the battery, a file with all settings
- [ ] Settings of the program on Windows: size, full screen, theme of the system
- [x] Music, volume, brightness, battery, processor and memory with live data
- [x] English and Russian
- [x] German, Spanish, French, Italian, Polish, Portuguese, Turkish, Ukrainian, Thai, Chinese, Japanese and Korean
- [ ] The twelve languages read by people who speak them
- [x] Connect clipboard history, shelf and notes
- [x] One-press permission button, Permissions page
- [ ] Clipboard: try the permission question with a packaged app, drag and drop with a real pointer
- [x] Clipboard: excluded apps, most entries, pictures, paste with one press
- [x] Shelf: a time to stay, items that go after dragging, a question before clearing
- [x] Notes: large text, the list first, all notes in one file
- [x] Timer: quick lengths of one's own, parts that wait, a notification that leaves
- [x] AI limits: how often they are read, and when to warn
- [x] Sound: step of the keys, parts of the panel, a button for the microphone
- [x] Music: cover, progress, hide after a pause, players that are never shown
- [x] System: chosen readings, °F, how often, warnings about disk, heat and memory
- [ ] The windows for choosing and saving a file on Windows
- [x] Timer, pomodoro, stopwatch: page and row, scale of minutes, typed numbers, pause, one more minute, sounds, settings
- [ ] Timer: close the lid past the end and listen after waking up
- [x] Volume and brightness keys: only the island shows the level on macOS
- [x] Volume and brightness keys: a notification asks for the permission after the start
- [ ] Volume and brightness keys: give the permission to a running copy and see that no restart is needed
- [ ] Volume and brightness keys: the same on Windows, for the volume with `RegisterHotKey`
- [x] About: donation button, and what is new once after an update
- [x] Output switcher
- [ ] Output switcher: change the output with a second device connected
- [x] Own menu under the icon in the menu bar of macOS
- [x] Menu with rows and pages, settings window with one page per function and a search
- [ ] The new menu and settings window tried by a person
- [x] Readings beside the icon in the menu bar of macOS, with a page in the settings
- [ ] Readings in the menu bar: a whole day by a person, unplugging, a second display, a light bar
- [x] Readings in the menu bar: found their place on a real bar in both looks, gave way when a second copy took the room, and rested behind an application in full screen. The load is in [performance](performance.md)
- [ ] Readings in the menu bar: the next event and the time in another city
- [ ] Readings in the notification area of Windows
- [ ] Menu of the icon: on a second display, and with a menu bar that hides itself
- [x] Radial menu: glass, emoji, quick texts, applications, web pages, shortcuts, settings
- [ ] Radial menu: four fingers, emoji and typing by a person, in several applications and over full screen
- [ ] Radial menu: type the texts and press the keys on Windows
- [x] Radial menu: dragging, folders, music, own names, icons and colours
- [x] Window for emoji with GIFs, pictures and own stickers
- [ ] Emoji, GIFs, pictures and stickers: insert them in Telegram, Messages, a browser and an editor
- [ ] GIFs and pictures: search with real keys of Giphy and Pexels
- [x] Search: its window, sums, applications, files, what is on pictures and videos, questions to Wikipedia
- [x] Search: translations by macOS 26 and newer, with the browser for everything else
- [x] Translations: a trial of the models of Firefox on an Apple M2, see the [decision log](decision-log.md)
- [x] Translations: languages that can be downloaded, see [translation.md](translation.md)
- [ ] Translations by a person: inserting into other programs, listening, macOS 15, Windows and its speed there
- [ ] Translations on Linux
- [ ] Search by a person: Option and Space while another application wants them, typing, "Allow", Full Disk Access, and a real album looked at while nobody is there
- [ ] Search: a video that opens at the found moment in IINA, VLC and mpv
- [ ] Search on Windows: the window, the index of the system, the text on pictures and in videos, the preview
- [ ] Search: whole phrases and things on pictures with a model of its own, the answer of an assistant in the window, the distance between two cities, what is said in videos, the library of Photos
- [ ] GIFs: the terms of Giphy also ask for its logo beside the words
- [ ] Stickers: drag them out of the applications of Apple into a set
- [ ] Emoji, GIFs, pictures and stickers on Windows
- [ ] README: folders, GIFs and stickers in the row and the picture of the radial menu, with the release that has them
- [x] A field for an own value beside every ready one
- [x] Start with the system: switch in General
- [ ] Start with the system: sign out and in again on macOS and Windows, and once more after an update
- [x] Global shortcuts for the panel and the radial menu
- [x] Shortcuts for keep awake, the timer, the clipboard, a new note and the microphone
- [x] Page "Panel": pause, display, first page, closing, the lines of Home and their order
- [x] Keep awake: the usual time, AI at work, a second display, open applications
- [x] Several displays: an island on each, the choice of displays, a place for each, notifications where the pointer is
- [ ] Several displays, live: plugging, unplugging, different scales, the main one changed, keep awake while the second one is connected
- [x] Music: buttons and the place in the track under the island, seeking, seconds instead of tracks
- [ ] Music: seek in several players on Windows
- [x] Shelf: paste with the keys, links with names, a field, a choice of what is shown
- [ ] Shelf: paste on Windows
- [ ] Microphone: turn it off in a real call
- [x] Quick buttons: row on Home, details, order, captions, own programs
- [ ] Quick buttons: turn the display off by a person, and change the level of the microphone
- [ ] Quick buttons: change the light of the keys, the dark look and Night Shift, lock the screen and take each kind of picture, by a person
- [ ] Quick buttons: "Do Not Disturb" after giving it keys in macOS
- [x] Cleaning mode on macOS and Windows: block, black displays, card, settings, shortcut
- [ ] Cleaning mode: with two displays, with a real cloth, and on Windows
- [x] Presenter mode: keys, clicks, pointer, places, displays, settings, shortcuts
- [x] Presenter mode with real keys, clicks and a held key on a Mac, 2026-12-29
- [ ] Presenter mode, live: a lesson over a shared display, two displays, passwords in several programs, and on Windows
- [x] Relief with a button, force quit, sessions of Claude Code one by one
- [ ] Relief and force quit on Windows
- [x] Search: the arrows lead into the list, the space bar shows a file, the arrows go on from there
- [x] Text of a picture in the clipboard history and on the shelf
- [x] Text from screen: tried on 2026-12-29, slow the first time. Now it gets ready in the background, and a reading that hangs is replaced
- [ ] Text from screen: once more by a person, with 0.3.1, a long text in paragraphs
- [x] The dot of a new version in the icon: seen in the menu bar of a Mac, with a made-up newer version
- [ ] The same dot on Windows, and on a Mac with the next real version
- [ ] Text of pictures on Windows, with the reader of the system
- [x] Disks: names, room, taking one out. Tried on 2026-12-28 with a disk image: a free one goes, a busy one says so
- [ ] Disks: a real external one, one of the network, and disks on Windows
- [x] Tabs of the panel: order and switches
- [ ] Focus modes: switch one while the notification is on
- [ ] Shortcuts: try them on Windows
- [x] Calendar: month, events, a typed line, calls, holidays, own days, reminder, settings
- [ ] Calendar with real accounts, in a signed build: the question of macOS after "Allow", events of iCloud, Google and Exchange, a new one, a changed and a deleted one, one day of a repeated event, and the reminder with "Join"
- [ ] Calendar: the memory of the open calendars, with and without the page
- [ ] Calendar: events on Windows and Linux
- [ ] Accessibility of our macOS host

## 0.2 decisions needed

- [ ] Speed test provider for Windows and Linux
- [x] Speed test on macOS: live numbers, grades, earlier tests, a limit for the traffic, metered networks. Tried on a real Wi-Fi network, also that the limit stops it
- [ ] Speed test: through a VPN, on a hotspot of a phone and in the mode that saves data
- [x] Load: list of programs, limits, auto relief, a second process that gives everything back
- [x] Load: tried live on a program of our own. 5% of eight cores were 40% of one, eased it ran on the small cores, and after `kill -9` of NimbTray and after a normal end it was free again
- [ ] Load: auto relief in daily work, it was only tried in tests
- [ ] Load: a real hang of the computer with auto relief on
- [ ] Load: a full pause, sessions of Claude Code without work, a percentage on Windows, Linux
- [ ] Load on Windows by a person

## Before 0.1

- [x] CI: workflows for format, licences, clippy, tests and release builds on macOS and Windows, compile check on Linux
- [x] CI: first run on GitHub. Two tests failed, one on macOS and one on Windows
- [x] CI: a run with both repaired
- [ ] CI: known vulnerabilities in dependencies, for example with `cargo-deny`
- [x] Packages: `cargo xtask package`, draft release for a version tag
- [x] Packages: download the disk image with a browser, allow it, start it from Applications
- [x] Packages: put a newer build over an older one, the permission for the keys stays
- [ ] Packages: the same on another Mac, with an Intel processor if possible
- [x] Layout matrix: sizes, styles, languages, long texts, modules off
- [x] App icon
- [x] `THIRD-PARTY.md`, written by `cargo xtask third-party`
- [x] Issue and pull request templates
- [x] [Guide for Windows testers](windows-testing.md)
- [ ] Scan the Windows build with Microsoft Defender
- [x] Updates: design and decisions, see [Updates](updates.md)
- [x] Updates: two signing keys, made by the maintainer
- [x] Updates: own certificate for the macOS app
- [x] Updates: the certificate as a secret on GitHub, together with the release workflow
- [x] Updates: check, signature, replacing the app on macOS, way back, settings and menu
- [ ] Updates: the rest of [the list for 0.1.0](updates.md#what-010-must-contain)
- [x] Icon, disk image, npm packages and Homebrew cask, tried on macOS from local files, npm and Homebrew with a stand-in for the program
- [x] Installer for Windows: built, installed, repeated over a running copy and removed on GitHub
- [ ] Installer for Windows: tried by a person
- [ ] Installer for Windows with the 64-bit start, since 0.5.1: tried by a person on an ordinary computer
- [x] Read the terms of Claude, ChatGPT and Gemini again, see [AI limits](ai-limits.md#terms)
- [x] README: real screenshots, measured numbers, steps to run from source
- [x] README: install steps for the first release, new pictures
- [x] Packages: attest the release files with `actions/attest-build-provenance`, so that anybody can check where they were built
- [x] First release: 0.1.0 on 2026-12-26, with a signed list for the updater
- [x] Version 0.1.1 on 2026-12-27, the first one that the updater, npm and Homebrew got by themselves
- [ ] Measure 0.1.1 installed from its disk image, and update the numbers in the README
- [x] npm: four packages, later versions are published by GitHub. Installed from npm on macOS, not on Windows
- [x] Homebrew: our own tap, checked with `brew audit` and `brew fetch`. Later versions are published by GitHub
- [ ] After the first release: an entry in [Rustyard](https://github.com/rustyardorg/rustyard/blob/main/CONTRIBUTING.md), the registry of Rust apps. It needs a published release with files for each system

## Done

- [x] Scope, stack, licence and platform order agreed
- [x] Planning documents
- [x] Functional specification, sources of AI limits tried by hand
- [x] GPL-3.0-or-later
