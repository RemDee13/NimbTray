# Changelog

The app shows these lines under "About" and once after an update. The Russian text is in [ru.md](crates/nimb-app/news/ru.md), with the same versions and the same number of lines. Every version has up to three blocks in this order: Added, Removed, Fixed.

## 0.1.2

### Added

- On a Mac the notifications of all applications come out of the island, with their icons, and the list of macOS still keeps them
- Point at the island, and the latest ones hang below it, with the AI limits in one thin line above them. A press opens the place they came from
- The island shows whose notification you have not seen yet, and how many there are
- Choose how much of the text is seen, how many lines, and how long they are kept, for all applications and for each one
- The sound is that of macOS, one of NimbTray, a file of your own or none, also for a single application
- Below the island there can be what goes on, as before. It is one choice in the settings
- Two more looks of a notification: only the sign, or only in the list
- Radial menu: drag the buttons where you want them, and give each one its own name, icon and colour
- Radial menu: folders, and one for music with pause, the next track and the volume
- A window for emoji that opens at once, with a search, the ones you used last and skin tones
- GIFs from Giphy and pictures from Pexels in the same window, with a free key of your own
- Your own stickers in sets, by dragging pictures into the window

### Removed

- The emoji window of macOS in the radial menu. Our own takes its place

### Fixed

- Emoji in the radial menu open on every Mac, also where the keys of macOS for them were changed
- A browser is no longer shown as music while nothing plays and a page only keeps the sound open
- Escape and the arrows work at once in the radial menu that was opened with keys

## 0.1.1

### Added

- A radial menu around the pointer: tap the trackpad of a Mac with four fingers, or set a shortcut
- Emoji, quick texts, apps, web pages and shortcuts in it, all of your choice
- A new menu under the icon in the menu bar of macOS: every function with its state, and its settings one press away
- A new settings window with one page per function and a search
- Choose the sound output next to the volume
- Shortcuts for the panel, keep awake, the timer, the clipboard, a new note and the microphone
- Choose what is on the home page and in which order, how fast the panel opens, on which display and when it closes
- Keep awake pauses on a low battery and goes on when there is power again
- Keep awake can turn itself on: while AI works, with a second display or while chosen apps are open
- Clipboard: apps whose copies are never kept, how many entries stay, and a press that pastes at once
- Timer: quick buttons with your own minutes, and a pomodoro that waits for you before the next part
- Shelf: how long things stay, and a question before everything is cleared
- Notes: larger text, and all notes saved in one file
- AI limits: how often they are read, and how little has to be left for a warning
- Sound: a button that turns the microphone off, your own step for the volume keys, and only the parts you want
- Music: hidden after a pause, without the cover or the progress, and never from the apps you choose
- System: only the readings you want, °C or °F, and warnings about a full disk, heat and memory
- Look: the transparency of the glass and the size of the panel on sliders that show the result at once, a colour of your own, and a theme that changes with the system
- Island: your own order of what is shown, the charge when the charger is plugged in, and hidden while nothing goes on or an app is in full screen
- Notifications: quiet hours, your own levels for the battery, and only answers of AI that took long enough
- Save all settings in a file, load them again, or go back to how it was at first
- Type your own number wherever there were only ready ones

### Removed

- The line below the halo in the icon. Only the halo is left

### Fixed

- Keep awake also works with the lid of a Mac closed. The system asks for the password once
- Keep awake and the timer go on after an update or a restart, until you turn them off or their time is over
- A name, a number or a path that was just typed is kept when you go to another page
- A timer that rings is no longer sent away together with another notification

## 0.1.0

### Added

- A panel at the top edge of the screen, with a live island around the camera
- What is left of the Claude, ChatGPT and Gemini plans, and when the limits reset
- What Claude Code and Codex have used, and what they are working on right now
- Music, volume and brightness, also in the island instead of the display of macOS
- Timer, pomodoro and stopwatch
- Notifications as a small drop of glass
- Keep awake, battery, processor, memory, disk, network and temperatures
- Clipboard history, a shelf for files, and notes
