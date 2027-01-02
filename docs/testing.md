# Testing

## Layers

| Layer | What | Where |
|---|---|---|
| Unit | `nimb-core`: state, settings migration, retention, search ranking | every pull request and push to `main`, macOS and Windows |
| Fake platform | Module logic against fake implementations of the platform traits | same |
| Layout images | [Matrix](ui-ux-flow.md#test-matrix) of styles, sizes, scales and languages | same |
| Packages for Linux | Installed, started and removed on eight distributions, and an AppImage that replaces itself | the [Linux trial](../.github/workflows/linux-trial.yml) workflow |
| Package | `cargo xtask package`, then the program has to start and keep running | every run of the [Packages](../.github/workflows/packages.yml) workflow |
| Platform smoke | Real OS calls, ignored by default | by hand on a real machine |
| Full screen on macOS | A small window is allowed and forbidden over an application in full screen, in every order | `cargo run -p nimb-shell --example full_screen`, by hand with such an application in front |
| Leaving a full screen on macOS | A hidden window is shown again after an application has left the full screen, also over another one that is still in full screen | `cargo run -p nimb-shell --example full_screen -- leave`, by hand. It fills the display for about two seconds |
| Trial on Windows | The finished program is pressed and typed into, with pictures of the screen | the [Windows trial](../.github/workflows/windows-trial.yml) workflow, started by hand |
| Trial on Linux | The same on Openbox, i3, KDE, Sway and GNOME without a display | the [Linux trial](../.github/workflows/linux-trial.yml) workflow |
| Budgets | [Performance](performance.md) | by hand before release |

The [Checks](../.github/workflows/checks.yml) workflow also runs the formatter, Clippy, the licence check, a release build and a compile check for Linux. Its jobs run in parallel, and a normal pull request should finish in a few minutes.

Before a push, the same checks run locally. The generated interface of `nimb-ui` takes 3 GB to analyse, so Clippy leaves it to the workflow:

```sh
cargo fmt --all --check
cargo clippy --workspace --exclude nimb-ui --no-deps --all-targets --locked -- -D warnings
cargo test --workspace --tests --locked
cargo xtask third-party --check
cargo xtask package
```

## Windows checklist for external testers

The [guide for testers](windows-testing.md) explains the download, the warnings of Windows and what to send back.

1. App starts, and the island appears at the top centre of the main display.
2. The island shows the chosen values on both sides, and none is under the camera. While music plays, or Claude Code or Codex works on a question, it shows that instead. Under the pointer the details hang below, and they leave with it.
3. A click on the island opens the panel. A click outside, a second click and `Esc` close it. Clicks inside do not, also many of them, and a double click on the island opens it as one click does. With "On hover" in the settings, the pointer alone opens it, and leaving closes it.
4. Hold the capsule for two seconds. It gives way, jumps back and follows the pointer. Leave it at the side and in the middle of the screen, open the panel there, and bring it back with "Centre" under "Island" in the settings.
5. While typing in another app, opening the panel does not steal the cursor.
6. Title-bar buttons of maximized windows still work.
7. Hidden and Wide styles work. Nothing is cut off or overlapping.
8. Change display scaling to 100%, 125% and 150%. The panel stays sharp and centred.
9. With a second display, best with different scaling: move the panel, unplug the display, plug it in again.
10. Play music in a browser and in Spotify. Title, cover and buttons work.
11. Volume follows the keyboard keys and the system slider. With the panel closed the capsule shows the new level for a moment.
12. Brightness works on a laptop, or is reported as unavailable. Its keys show the level in the capsule as well.
13. The panel stays out of full-screen games, video and a browser in full-screen mode.
14. Sleep and wake. Everything still works.
15. In Task Manager, after 5 minutes with the panel closed: note CPU and memory.
16. The icon is in the notification area. A left click opens the panel, a right click the menu, and every entry works. Its colour suits a light and a dark taskbar.
17. With two sound outputs, such as speakers and headphones: the button with headphones beside the volume opens the list, and a press on a device moves the sound there.
    On the same page every program that plays has a line. Its level and its silence are heard at once, and the volume mixer of Windows shows the same. A change there appears here. The device on the right moves only this program, some of them after a pause or a new start. The microphone can be chosen and has a level.
18. Settings, General: set a shortcut for the panel. It opens and closes the panel from any application. Keys that another application has are marked as taken.
19. Settings, Radial menu: set a shortcut and add a quick text with two lines. The shortcut opens the menu around the pointer. Emoji opens the emoji window, and the quick text arrives in Notepad and in a messenger without being sent. The arrows, Return and `Esc` work.
20. World time: the left clock shows the time of the computer and a city of your country. Lisbon, New York and Tokyo show the right time. The first look at the map is not slow. After a change of the time zone in the settings of Windows, the page shows the new one when it is opened again.
21. Quit from the settings window. No process remains.
22. Windows Security, Protection history: nothing from NimbTray was blocked.
23. Ctrl, Alt and Space open the search. It is one line at first and grows with what it finds. Programs, folders and files have their icons, photos and videos a small picture. A photo taken with a phone stands upright there.
24. Settings, Windows: "Set them" gives keys to the places. Try them on Notepad, a browser, a folder, the terminal, the settings of Windows, a program from the store and a program of Office: Ctrl, Alt, Shift and an arrow, twice and three times, then with Z back. Two windows side by side have no gap between them and none at the edge, also with a scaling of 125% and 150%. With a gap of 8 points there is the same gap everywhere.
    Then a maximized window and one that Windows has snapped, the calculator, which cannot have every size, and a video in full screen: it stays, and a notification says so. Start Notepad as administrator: a notification says that it cannot be moved.
    With a second display of another scaling, N moves the window there and back with the same place. With the taskbar at the side or hidden, no window is below it.
    The tab "Windows" of the panel names the program in front, not NimbTray, and its small pictures move that window while the panel stays open.

Report: item number, what happened, screenshot. Hide private content first.

## macOS checklist additions

Package downloaded with a browser: first launch through Open Anyway, then music control. Cutout and external display, several Spaces, full-screen apps, menu bar auto-hide, the question about the volume and brightness keys after the first start, "Allowed" in the settings and no display of the system once the permission is given, without a restart, permission refused, permission revoked while running, update over an older version.

Menu of the icon: at the edge of the display, on a second display, with a menu bar that hides itself, a press on another icon while it is open. Every row opens its page and the gear there opens the same page of the settings. A change in the menu is in the settings window at once, and the other way round. A typed number and a typed time count, also when the menu closes without Return.

World time: pointing at the map names the zone, and a press puts its city at the right. A typed time and a typed date move both clocks, dragging the strip as well. A phone number with spaces finds its country. The copied line arrives in a messenger. After a change of the computer's own time zone the left clock follows at the next opening.

Readings in the menu bar: all of them on, both looks, a light and a dark bar. Open an application with many menus until readings leave from the end, and close it again. Unplug the charger and watch the battery for five minutes. A press on every reading opens its page, the second one closes it, the right button opens the menu. Lock the display for a minute: afterwards the numbers go on.

Sound of programs, in a signed package: the first change of a program brings the question of macOS, and the sound goes on meanwhile. Refuse, look at the page, allow. A quiet program, a loud one at 200%, one on another device, a browser with several tabs, Safari. Wireless headphones: a delay, and what happens when they go back into their case. A call in a browser and in a messenger while the music is at 40%. Sleep and wake. End NimbTray while a program is quiet: it is as loud as before.

Radial menu: four fingers in a browser, in a messenger, over a full-screen application and near every edge of the display. Three fingers, five fingers, a swipe and Launchpad's pinch must not open it. Emoji and a quick text go into the field that had the cursor before.

Translation: a word with and without a language, a sentence, a word in the language of the program. Listen, and press it again to stop. Return, then paste. Command and Return into a messenger, a browser and a text editor, with and without Accessibility. Greek: "Download", and the translation comes by itself. Close the window meanwhile, press the notification. Stop it, take the network away, fill the disk. Georgian opens the browser. macOS 15 and Windows: every language can be downloaded. Delete one on the page "Translation". Close the window while it still translates, and look that `nimbtray-translate` is gone.

Text from screen: by a shortcut, from the radial menu and by the quick button. A line of a web page, a paragraph, a picture without a text. Before each one copy a word, and paste after Escape and after the picture without a text: the word is still there. The clipboard history has the text and no picture. Without Accessibility the page "Permissions" opens. On a computer that has never read a text with NimbTray, take one within the first minute after the start as well: a notification says that it takes longer, and the text comes.

Cleaning mode: begin it with the button, the radial menu and the shortcut, with a text field in front that shows every key. Wipe over all keys and the trackpad, press the keys for the volume, the brightness, the switch between programs and the search, swipe with three and four fingers, use a mouse. Nothing may reach the field or the system. Five times the space bar, held once, slowly, and with another key between them. Caps Lock and the layout are as before. Then once each: a second display, one that is plugged in meanwhile, an application in full screen, a field for a password in front, the lock, a closed lid, the end after the chosen time, a timer and a message that arrive meanwhile.

Window layouts: every place by its keys with a browser, the Finder, a terminal, a document with a sheet open, the settings of the system, which have a fixed width, and our own settings. Three presses on a half, As before after several moves, and after a move by hand. A window in full screen, one on another display with another resolution, the Dock at the left and hidden, Stage Manager with its strip on both sides and with the switch off. The tab of the panel with the desktop in front, and without Accessibility.

Presenter mode: turn it on with the quick button, the radial menu, the menu of the icon and the shortcut. Type a sentence, hold a key, press shortcuts with the left and the right keys, type in another layout and an accent. Go into a field for a password in a browser, in a program and in a terminal with `sudo`: a lock, and never a letter. Click, double-click, press the right button, drag a window. Hold the key for the pointer, move in circles, press a shortcut with it. Then two displays: each choice, typing on the other one, the chosen one unplugged and plugged in. A program in full screen. A call that shares the display, looked at from the other side. Take the permission away while it is on: the sign goes within 10 seconds.

Relief and force quit: the button while something works in the background, with nothing to do, and with little memory. Bring a held program to the front. End a program with a window and unsaved work, one without a window, one with helpers, one session of Claude Code out of two, and a program that ignores the request.

Search, with the keys only: down, space, down, down, space, up until the field, a letter. In the list type letters, delete and paste: nothing changes. Hold the space bar. Press into a PDF and scroll it, then use the arrows and the space bar. A folder with pictures, documents and videos mixed.

Quick buttons and Focus modes: turn the microphone off and on in a call, change its level, turn the display off, change the light of the keys, the dark look and Night Shift, lock the screen, take a picture of an area, of a window and of the screen, each into the clipboard and into a file, and do it once more after changing those keys in macOS. Without Accessibility the last ones must open the page "Permissions". Look at each button on every theme. With the notification for Focus modes on, switch "Do not disturb" on and off, let a schedule do it and do it on the iPhone. The plate of macOS comes as well, that is expected.
