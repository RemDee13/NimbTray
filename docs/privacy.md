# Privacy

These are design rules for every module.

- No account, analytics, telemetry or crash upload.
- Network access happens only in these cases:
  - Update check. **On by default, with a switch in the settings.** At most once a day it downloads one small file from our releases on GitHub. The request contains the address of that file and the name `NimbTray`, and nothing about you or your computer: no version, system, language or identifier. GitHub sees your IP address, as with every download, and publicly counts how often the file was downloaded. Installing an update downloads one more file, whose name contains the system and the processor type. [Details](updates.md#what-goes-out).
  - Internet speed test, only when you press the button. On macOS Apple's built-in tool runs it, and Apple sees your IP address, as with every download. NimbTray sends nothing about you.
  - AI plan limits, only while that module is on. NimbTray starts the service's own tool, and that tool contacts its service with its own sign-in.
  - Exchange rates, only when you calculate with a currency and the stored rates are older than a day. NimbTray downloads one small file with all rates from `open.er-api.com`, the same for everybody. The amounts and the currencies stay on your computer. The service sees your IP address, as with every download.
  - Search for GIFs and pictures. **Off until you turn it on, for each of the two services by itself.** While its tab is open, Giphy or Pexels gets the words that you type there, the language, your key and, as with every download, your IP address. The pictures of the answer come from the same service. NimbTray sends nothing else, and no identifier of its own. Emoji and your own stickers never need the network.
  - Holidays of the countries that you have chosen in the settings of the calendar. **No country is chosen at first.** While the calendar page or its settings are open, and at most once a week for each country, one public file comes from Google Calendar. Its address contains the country and the language of the names. The request has the name `NimbTray` and nothing about you, and Google sees your IP address, as with every download.
  - Questions in the search window, **only after Return**. The words of the question, without the asking ones, go to Wikipedia and Wikidata, with the name `NimbTray`, the address of this repository and, as with every request, your IP address. The settings can switch this off, or ask by itself when what you type begins like a question. Questions are not stored. "Search in Google" and "Ask Duck.ai" open a page in your browser with the question in its address.
- The keys of Giphy and Pexels are in two files in the data folder that only the current user can read. They are not encrypted. They are not part of the settings, so a saved settings file does not contain them, and they are never logged.
- NimbTray never reads passwords, tokens or cookies of AI services. It keeps only plan, percentages and reset times, in memory.
- The name of the Claude plan comes from `claude auth status`. Its answer also holds the email address and the organisation. They are dropped at once, never shown, stored or logged.
- If Codex gives no answer, limits are taken from the end of its latest local session file. That file also contains conversation text, which is skipped, never shown, stored or logged.
- AI usage is counted from the logs that Claude Code and Codex keep on this computer. They hold conversations. NimbTray takes only times, models, token counts and the name of the project folder, and never shows, stores or logs the text. The sums are in `ai-usage.bin`, which only the current user can read. Nothing is sent anywhere. The part has a switch, and switching it or the whole module off deletes the file.
- To know that an AI tool works and for how long, NimbTray lets the system report changes in the conversation folders of Claude Code, Codex and Antigravity. From the new lines of the Claude Code and Codex logs it takes the same as for the usage, and whether a question was asked, answered or stopped. This stays in memory only. Files of Antigravity are not opened.
- The calendar page reads your events only after you have pressed "Allow" there and in the question of macOS. It reads the days that are shown and the next event for its reminder. They stay in memory, only while they are needed, and are never written to a file, logged or sent. What you write goes into the calendar that you choose, through the calendars of macOS. The settings file keeps which calendars are hidden, by the identifier that macOS gives them, the countries and your own days.
- Notifications show what a module knows already: the name of a service or a project folder, a percentage, a time, the name of a timer. They are kept in memory until they have been shown, and nothing is stored or logged. They need no permission, because NimbTray draws them itself.
- On macOS NimbTray also shows the notifications of other applications, with the Accessibility permission and only while that switch is on. It reads what the banner of the system shows: the application, the title, the text and the buttons. This stays in memory, at most 50 conversations and for as long as the user has chosen, and is never written to a file, logged or sent. Only the names and places of the applications that have sent something are in the settings file, because each can have its own rules.
- What arrives while the screen is locked is not shown before it is unlocked.
- Clipboard history is off until enabled. It is stored locally in a file only the current user can read. It is not encrypted, and the settings page says so.
- Entries marked as concealed or transient by password managers are never stored. Apps can be excluded in the settings file. An app is recognised by being in front at the moment of copying.
- Clipboard history has limits by count, size and age, plus a "clear all" button. Pinned entries stay until they are deleted.
- Switching the history off keeps what is stored, and the settings then offer to delete it. The age limit still holds: it is applied every time NimbTray starts.
- The last speed tests are kept in the data folder, 20 at first: the time, the numbers, the traffic, the kind of the network and whether a VPN was on. The name of a Wi-Fi network is neither read nor kept. The page clears them, and 0 in the settings keeps none.
- The list of programs shows names, load and memory. What a program was started with is not read. The list stays in memory only. The settings keep the names of programs that have a lasting limit or are to be left alone. While a program is held back, a file in the data folder has the numbers of its processes, so that they are given back after a crash.
- While the computer is kept awake or the timer runs, a small file holds until when, so that it goes on after a restart.
- To stay awake with the lid closed, macOS needs an administrator once. The system asks for the password itself, and NimbTray never sees it. The permission is a file in `/etc/sudoers.d` for two commands: `pmset -a disablesleep 1` and `pmset -a disablesleep 0`. `sudo rm /etc/sudoers.d/nimbtray-$(id -u)` removes it.
- The data folder and the files in it can be read only by the current user. Windows gives this access to the folders of a user by itself.
- World time works without the network. Phone numbers and places that you type there are looked up in tables inside the program, and are never stored, logged or sent. Only the chosen places are in the settings file.
- Pasting on the shelf reads the clipboard once, at the moment of the press. It does not need the clipboard history. Copies that are marked as passwords are refused.
- The text of a picture is read by macOS on this computer. The picture goes to a second process of NimbTray that ends with the answer, not into a file and not into the network. The text is not logged.
- "Text from screen" gets its picture from the cross of macOS, over the clipboard. It is not kept in the clipboard history, and NimbTray has no permission to record the screen.
- The cleaning mode takes every key before other programs get it, only while it is on. It looks at one thing, whether the key is the space bar. No key is kept, logged or sent.
- The shelf opens only `http` and `https` addresses. Any other address is kept as text with its full form visible, because opening it could start a program or change a setting. A press copies it.
- The donation button opens a web page in the browser, and only when it is pressed. NimbTray does not learn whether somebody has donated.
- That the question about the keys for the volume and the brightness was answered is kept in the data folder as an empty file, so that it does not come again.
- While the microphones are off, the data folder has a file with their names in the system and the volume from before. It goes when they are turned on, and it says nothing about what anybody hears.
- The version that ran last is kept in the data folder, so that the news of an update comes only once.
- What was changed about the sound of a program is kept in the settings file: the identifier of the program, its name, the level and the device. Which other programs have played is known only until NimbTray ends.
- NimbTray has no access to the microphone. It changes only which one the system uses, its level and its switch.
- Logs contain no clipboard text, file names, window titles, track names or account details.
- With the Accessibility permission NimbTray receives only media keys, the fact that a mouse button was pressed, and a few rare events of the system. It does not ask for ordinary keys, so it cannot see what is typed.
- With the same permission, and only while the tap with four fingers is on, macOS tells NimbTray where fingers are on the trackpad. It looks only for that tap and keeps nothing.
- A shortcut reaches NimbTray only as "these keys were pressed". While the settings wait for new keys, only that window sees them.
- Quick texts are stored in the settings file, which only the current user can read. It is not encrypted, so it is no place for passwords. They are typed only after a press on one of them, and never logged.
- The emoji and stickers that were used last are kept in the data folder, 16 of each, and one press in the settings forgets them. The own stickers are copies of the pictures in a folder there.
- The last calculations are kept in the data folder, 20 at most, in a file that only the current user can read. The settings clear them or switch them off.
- A GIF is kept in the data folder for a day after it was inserted, because the other application may still read the file.
- To insert a picture, NimbTray puts it on the clipboard for a moment and then brings back what was there before. If that is larger than 32 MB or cannot be read, the picture stays on the clipboard. The clipboard history does not record it.
- A picture that you choose as an icon is copied into the data folder.
- The search looks at your files only on this computer, and never sends a name, a word or a picture anywhere. The names in the folders that you have chosen, and what was seen on pictures and videos, are in `search-files` in the data folder: names, dates, things, the text on pictures and the times in videos. It has no pictures. Only the current user can read it. It is not encrypted, and one press in the settings deletes it.
- Pictures and videos are looked at only after you have pressed "Start", by a second process of NimbTray. Files that are only in the cloud are not downloaded for it.
- Never in that file, whatever is chosen: `.ssh`, `.gnupg`, `.aws`, key chains, keys and certificates, password databases, `.env` and the folders of password managers. Lines on a picture that look like a key or the number of a card are left out.
- A translation in the search window is made on this computer, by macOS or by a language that you have downloaded. The text goes nowhere and is not stored. Only the languages that were used last are in the settings. A language is downloaded from the releases of NimbTray on GitHub, only after a press, and GitHub sees which one and your address on the network. The row that opens Google Translate, DeepL, Yandex or your own address hands the text over to that page, and only after a press.
- What was opened from the search is kept in the data folder, the last ones only, in a file that only the current user can read. The settings clear it or switch it off.
- Permissions are requested when a feature is first used, or at the start if it is on from the beginning, as with the keys for the volume and the brightness. Refusing one disables only that feature.

## Why macOS may ask

| Permission | Used by |
|---|---|
| Paste from Other Apps | Clipboard history, only while it is on. The shelf, only when something is pasted there |
| Accessibility | Showing the notifications of all applications in the island, hiding the display of the system for the volume and the brightness, the tap with four fingers, typing quick texts and pressing keys from the radial menu, inserting emoji, GIFs, pictures and stickers, seeing in the menu bar whether a Focus mode is on (off at first, reads only the names that the items have for programs), the quick buttons for a screenshot, the lock and "Do Not Disturb", the cleaning mode. Later window layouts and paste as plain text |
| Desktop, Documents, Downloads, other disks | Files in the search. Asked for only by a press on "Allow" there |
| Full Disk Access | Text of all documents in the search, in the place of the questions about single folders. NimbTray opens the page of the system settings, and only by a press |
| Calendars | The events on the calendar page and the reminder before them. Asked for only by a press on "Allow" there |
| Password of an administrator, once | Staying awake with the lid closed |
| Screen Recording | Screenshots |
| System Audio Recording | The volume and the device of single programs, on macOS 14.4 or later. Asked for only after the first change of a program. The sound goes through the memory of NimbTray from the program to the device. It is not saved, not logged and not sent, and nothing is taken while every program is as usual |
