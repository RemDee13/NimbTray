# Changelog

The app shows these lines under "About" and once after an update. The Russian text is in [ru.md](crates/nimb-app/news/ru.md), with the same versions and the same number of lines. Every version has up to three blocks in this order: Added, Removed, Fixed.

## 0.5.1

### Fixed

- Windows: the installer is made in another way, because some virus scanners gave a false alarm for the old one. The program in it is the same

## 0.5.0

### Added

- Window layouts: the window in front goes to a half, a third, two thirds, a quarter, the whole screen or the middle, and back to where it was. With your own keys, from the new page "Windows" in the panel and from the search
- The same keys again change the size in turn, such as 50, 67 and 33 percent. On a Mac a window in full screen leaves it first, and with Stage Manager the other windows stay in sight
- Places of your own for windows: a width and a height in percent or points, one of nine spots and a name. The gaps between windows are from 0 to 100 points
- Windows: from this version on, NimbTray updates itself with one press, without an installer. If the new version does not start, the old one comes back. Only automatic runs have tried it so far
- Pause for notifications, in the menu under the icon: for half an hour, for minutes of your own, until a time or without an end. Messages go into the list without a sound, and urgent applications and the timer still come (macOS)
- Pause for the clipboard history, in the same place. What you copy in the meantime is not stored, not even afterwards (macOS)
- Quiet hours can be ended for one night, with "End" above the list of notifications
- While a Focus mode of macOS is on, the notifications of NimbTray itself wait for its end
- Clipboard: files can be left out of the history, and the older entries of an excluded application can be deleted
- The rows of the menu under the icon can be moved and hidden, in the settings under "Menu bar"

### Fixed

- Escape and the arrows work in the panel right after the start of NimbTray, and not only after you have closed it once
- In the quiet hours macOS no longer plays its own sound for a notification that NimbTray keeps quiet
- A timer that waits until it is pressed waits as long as it takes and says when the time was up. It left after ten minutes and was lost in a restart
- A number above the limit becomes the limit. 25 became 2 where 12 is the most
- A long quick text no longer stops NimbTray while it is typed, and two in a row do not mix
- Escape works again in the menu under the icon after Return in one of its fields

## 0.4.2

### Added

- A log of what happens to NimbTray, under "About" in the settings. It says how many errors there were today, and one press copies it for a message. Nothing that you type, copy or search for is in it, and it never leaves your computer by itself

### Fixed

- The panel opens again after an application has left the full screen. Until now it could stay away until the next start of NimbTray
- Volume of single programs: one look that fails, for example while headphones connect, is no longer taken for a refused permission
- Translations: a press on another one reads it at once, also while the first one is still being read
- The island also leaves a game that hides the menu bar only some seconds after it has started
- The panel no longer opens again by itself right after you have closed it, and a press outside closes it also when the island has just become smaller under the pointer
- A press on the icon or a reading in the menu bar works at once, also right after a press somewhere else
- Search: a full disk no longer costs you what was learned about your pictures and videos, and a server that does not answer no longer stops the window
- Calendar: a quick second press does not add the same event twice, and a reminder comes at the right time after you have changed the time zone
- Clipboard: the list opens at once while a large picture is being stored
- "Ease load" gives back only the programs that it has held back. It could also take small helpers of macOS out of the background

## 0.4.1

### Fixed

- The panel opens also over an application in full screen, such as a browser. Whether the island hides there is a choice of its own, and it works at once
- Windows: the search window grows with what it finds. It stayed one line high, and the rows lay on top of each other
- Windows: the panel stays open after a double or a quick press and after a press into it
- Windows: files, programs and pictures have their own icons and small pictures in the lists
- Windows: emoji can have a shortcut, which opens the emoji of the system, the settings come to the front again, and the first notification is as wide as its text
- Search: the filters above the list no longer show "Nothing" every second time, and Return does not wait for files longer than a moment
- Search: a date, a time and a phone number are no longer taken for a sum, and "Remove" beside a folder removes that folder also when an external disk is in the list
- The field in the emoji window takes the keys again after you were in a browser or have inserted an emoji
- After the settings are closed, the keyboard goes back to the application that you used before
- An automatic update waits until the presenter mode, the cleaning mode, a speed test or a picture of the screen is over, and "Check now" stays when GitHub did not answer
- "Ease load" lets the programs go when you hide its button, and it wakes no program that you have stopped yourself
- The island rests while an application in full screen covers it, also while music plays
- Calculator: whole numbers are shown with all digits, up to 21 of them
- Calendar and World time: "today at midnight" is the coming night, and a day of December typed in January is the one that has passed

## 0.4.0

### Added

- Pictures and videos by a description: "a person in a red coat by the sea" finds them, and a video opens at that second. In Russian and in English, on a Mac and on Windows, and everything stays on your computer. The model for it is downloaded with one press in the settings, 119 MB. On Windows nobody has tried it yet
- A preview in the search with the space bar: go down with the arrow, press Space, and the arrows show the next file. Nothing is typed meanwhile. A press on the field brings the typing back
- "Ease load" on the page "System": programs in the background take less of the processor until you press it again. Beside it stands who is busy
- Programs in the list of the load can be forced to quit, one or all processes of them, after a second press
- Presenter mode: the keys that you press and rings around your clicks, for a lesson or a recording. The place, the display and the look can be chosen. On Windows nobody has tried it yet
- A pointer for the audience while you hold a key of your choice

### Fixed

- Escape closes the panel also after you leave a page with a text field, and a number that you typed is kept

## 0.3.1

### Added

- The icon shows when a new version is there: a dot stands in a gap of its halo. NimbTray looks for one once a day while it runs, also when the panel stays closed. On Windows nobody has tried it yet
- Text from screen: "How to copy" has three choices, in paragraphs, in one line, or as on screen. It is in the settings and in the details of the button

### Fixed

- Text from screen is copied in whole paragraphs, not with a break after every line
- Icons in the panel and in the settings are as bright as the words beside them. Many were grey
- In sizes other than 100%, a thin line no longer stays behind the pointer in the calendar and in the list of programs

## 0.3.0

### Added

- Search in a window of its own with Option and Space, on Windows Ctrl, Alt and Space: sums, money, the time in cities, applications, and every page, setting and button of NimbTray. On Windows nobody has tried it yet
- Files by their name and text in documents, with the words around what was found, the page of a PDF, and filters for files, pictures, videos and text
- On a Mac, pictures and videos by what is on them: "pineapple" finds the picture, and the video with the minute. Text on pictures and in videos is found too. Everything stays on your computer
- A preview in the search window with ⌘Y: documents, pictures, and videos with marks where your word can be seen
- Translations in the search window: "translate hello to Thai", "привет по-испански". They are made on your computer and can be copied, inserted and listened to
- 57 languages for them that can be downloaded, also for older versions of macOS and for Windows. Nothing is downloaded without your press, and one language takes 26 to 90 MB
- Quick questions such as "how old is Keanu Reeves" or "distance to the Moon": Return asks Wikipedia. Google and Duck.ai are one press away, without an account
- Every answer in the search has a button that copies it and leaves the window open. ⌘C does the same
- Sound: a volume for every program, up to 200% on macOS 14.4 or newer or up to a limit that you type, and up to 100% on Windows. A program can play on a device of its own
- The microphone on the same page: which one, its level, and a switch that holds the level when a program changes it
- Internet speed test on a Mac: live numbers, what the line is enough for, earlier tests and a limit for the traffic
- Which programs load the processor and the memory, and a button that holds one back. "Auto relief" does it by itself while the computer has too much to do
- Cleaning mode: the keyboard, the trackpad and the mouse do nothing and the displays go dark, so that you can wipe them. Five presses of the space bar end it. On Windows nobody has tried it yet

### Fixed

- NimbTray no longer closes by itself on a Mac. A service of macOS looked something up in it and then asked it to quit, as if nobody was using it
- Text from screen is there right after you let go. The minute that macOS takes to get ready for it passes in the background, and a reading that hangs is started again
- The readings in the menu bar stay as they are in full screen
- The warning about memory names the programs that have most of it

## 0.2.0

### Added

- Quick buttons on Home in one row: microphone, sound output, timer, keep awake, screen off, light of the keys, dark appearance, Night Shift, lock, screenshot, programs, files, quick texts, emoji and music
- Their order, number and captions are yours, the right mouse button opens the details, and the radial menu has the new ones too
- Calendar: the events of your macOS calendars, iCloud, Google and Exchange, created, changed and deleted in the panel. One typed line is enough: "Call tomorrow at 15:00 for an hour"
- Holidays of 245 countries and territories, days of your own, and a reminder with a button that joins the call
- Calculator: type "100 thousand baht in dollars", "15% of 4200 + 380" or "6 feet 2 inches in cm" and see the answer at once. It knows 166 currencies and 13 kinds of units
- World time: a map of time zones, two clocks to plan a call, and a search by city, country, phone code or whole number. On Windows nobody has tried it yet
- Readings beside the icon in the menu bar of macOS: processor, memory, temperature, battery, network, disk, AI limits, timer and keep awake, in any order and number. Off at first
- Text from screen: draw a rectangle over any picture, video or window on a Mac, and its text is on the clipboard. By a shortcut, a quick button or the radial menu
- The same for pictures in the clipboard history and on the shelf
- An island on every display: on all of them, where the pointer is, on the main one or on those that you pick
- Music under the island: cover, previous, pause, next and a line for the place in the track that can be dragged. The buttons beside the pause can also skip seconds
- Shelf: paste files, pictures, links and text with ⌘V or Ctrl+V, type a link, give it a name, show only links, files or texts
- Every disk with its name: how much room is left, open it, take it out, hide it. The warning about a full disk names it
- Twelve more languages, picked from a list: German, Spanish, French, Italian, Polish, Portuguese, Turkish, Ukrainian, Thai, Chinese, Japanese and Korean
- The arrow keys switch the tabs of the panel, and the tabs can be put in your own order
- Accent colour: any colour from a circle, with a sample on dark and on light
- Notifications when the microphone goes off or on, and when a Focus mode does. The second is off at first

### Fixed

- The time and the battery stay in the island while "Keep awake" is on
- The microphone button switches the microphone of the Mac off and on reliably with an iPhone nearby, and says so when a microphone cannot be silenced
- The island is no longer empty after the start on a display without a camera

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
