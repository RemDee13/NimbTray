# Decision log

Newest first.

## 2027-01-02: Linux gets an AppImage and a `.deb`

- **Decision:** two packages with the same files, built on Ubuntu 22.04. The AppImage replaces itself, the `.deb` is left to the package manager. The runtime of the AppImage project is taken as it is released, in one version whose sum is fixed.
- **Alternatives:** `appimagetool` only puts the runtime and an image by `mksquashfs` together, which are a few lines here. Flatpak and Snap keep programs from placing windows, pasting and seeing other programs. An `apt` repository needs a server and one more key.
- **Cost:** a process beside NimbTray mounts the image as long as it runs. `curl` is not bundled, because it would need an update for every hole in it, so the AppImage says where it is missing.

## 2027-01-02: Linux has its sound from our own client for PulseAudio

- **Context:** PipeWire serves the sound on new desktops, PulseAudio on older ones. Programs speak the protocol of PulseAudio with both, and so do the mixers of GNOME and KDE.
- **Decision:** about 1,700 lines of our own for the part of that protocol that we need, over the socket, with one thread that sleeps. The user chose this over a library.
- **Alternatives:** `pipewire-rs` needs the C headers of PipeWire for every build and does not know PulseAudio. `libpulse` would be one more package that has to be there, and starting `pactl` for each question is slow and needs a package as well.
- **The system remembers** levels and outputs of programs, so NimbTray only changes them, as on Windows. Up to 150%, because the mixers of the desktops end there.
- **"Ease load" and auto relief** come with it, where somebody tells which program is in front. KDE tells it only to scripts inside its window manager, so NimbTray gives it a very small one. It is asked for when it is needed for the first time, and ends with the session or with the next start.
- **The bell of the timer is computed,** because a desktop without a theme for sounds has none.
- **The language of a text** is guessed by its letters. A library for it would be larger than what it brings.

## 2027-01-02: Every Linux desktop gives keys in its own way

- **Context:** the portal for shortcuts is the official way on Wayland. KDE opens its settings for it, Sway has no such portal, and GNOME has it since version 48.
- **Decision:** the X server on X11, the service of KDE on KDE, the socket of Sway on Sway, the portal on GNOME, and a command for everybody else. Typing goes the same way: XTest, a virtual keyboard, or the portal for remote control. That one asks the user, and only at the first paste. The table is in [Linux](linux.md#keys-and-the-clipboard).
- **Libraries:** `wayland-client` and its protocols directly. All were already part of the program for Linux. Emoji are drawn by Pango of the system, which is loaded only when it is needed.
- **Programs that run** are looked for every ten seconds, but only while the user keeps the computer awake for chosen ones.
- **A new window begins outside of the screen.** It is shown before it has its place. In the upper left corner it came out from under the pointer when it moved away, and i3 gave the keyboard to the window below. The first paste was lost that way.
- **Two invisible windows look for the pointer,** one over everything and a small one that appears again and again. KWin looks for the window under the pointer only when a window appears, and the big one is not drawn yet at that moment. The radial menu opened where the pointer had been before.
- **On GNOME a shortcut acts when it is let go,** because GNOME does not tell windows that the key is up again, and the field of the panel filled with its letter.

## 2027-01-02: Linux decides with the desktop, not for it

- **Context:** on macOS and Windows one system decides about sleep, icons and files. On Linux each desktop does, and some leave it to single programs.
- **Decision:** NimbTray asks whoever decides: the session of GNOME, logind for KDE and the rest, the portal for the appearance and the window for files. No administrator is needed for anything. What nobody offers is not shown, such as the switch for the icon without a bar that has icons.
- **"Ease" chooses cores and not a priority.** A lower priority could be taken back only by an administrator, so a program would stay slow after "Give back". The cores and the class of its work with the disk can be given back by everybody.
- **"Ease load" and auto relief wait for the sound.** They choose programs by themselves, and nothing told at that time who was heard or used the microphone.
- **Covers with an address on the internet are left out,** because NimbTray asks no server that the user has not chosen.
- **A window for files that ends within a second has crashed.** The portal gives the same answer for that as for a closed window. Then `zenity` or `kdialog` is asked.

## 2027-01-01: Linux begins with X11

- **Context:** on Wayland an ordinary window has no say in where it stands. Our window library ignores the position there and draws without transparency. X11 has both, and every desktop on Wayland shows windows of X11 through XWayland.
- **Decision:** on Linux the program asks for X11 whenever it is there, also on Wayland. A window layer of our own for Wayland comes later, see the [plan](linux.md).
- **Two kinds of window managers.** KWin, GNOME, Xfce, Openbox and others like them know panels, so our windows are of the type "dock". A tiling one gives a dock a tile or stretches it over the display. There our windows do not ask it at all (`override_redirect`), and the program itself takes the keyboard, hears of presses elsewhere and gives the keyboard back. Which kind it is, the name of the window manager tells.
- **On Sway the panel holds the keys as a menu does** (`XGrabKeyboard`). Compositors of its family take the keyboard back from a window that they do not manage, but leave such a hold alone. The keys go to the connection that asks for it, so this one call goes through the connection of the window backend.
- **A window manager gets no limits for the size of a panel, and hears that its place is chosen.** The window backend makes limits from the contents, and KWin, GNOME and Openbox cut the banner to half of its height by them. Without a chosen place KWin and Openbox put the panel into the middle of the screen when it was shown for the second time.
- **Everything begins below a bar** at the upper edge, by `_NET_WORKAREA`, because GNOME shows its bar in front of all windows.
- **An alarm of the kernel** (`timerfd` on the wall clock) for the timer and the reminders. All alarms share one thread that sleeps until the first of them. A second thread sleeps until X11 tells about displays and bars.
- **Applications are read from their `.desktop` files** and started by the command inside. Only files in the folders for applications are started. Any other file with that ending opens as a file, because it could run anything.
- **Libraries:** `x11rb`, `zbus` and `libc` directly. All three were already part of the program for Linux.

## 2027-01-01: Window layouts move one window and watch nothing

- **Decision:** a place is a part of the free room of a display, calculated in `nimb_core::tiling` without a call to the system. `nimb-shell` finds the window in front, asks how it stands and puts it there, on macOS through Accessibility and on Windows with `SetWindowPos`. No new permission, no library and no private API.
- **Nothing runs while nobody asks.** A second press is known by where the window is, not by a clock: if it still stands where NimbTray has put it, the press means "again". Dragging to an edge is left to the systems, because it needs every movement of the mouse.
- **The size is set before and after the place.** macOS makes a window only as large as the display that it is on, so one of the two alone fails on the way to a display of another size. What the program makes of it is read back, and a window with a size of its own goes to the edge or the corner of its place.
- **No keys at first.** macOS gives the same keys to two programs without a word, and many people have a program for this already. One button gives the ready set, without the keys that something in NimbTray has.
- **Full screen** is left only on macOS, where every window has the same way out. On Windows each program has its own, and some lose what they show.

## 2027-01-01: Notifications and the clipboard can be paused

- **Wish:** to have silence for an hour without opening the settings, and to copy something that the history must not see.
- **Decision:** a pause is quiet hours that begin now, so both share one rule for what waits, what goes into the list and what still comes. `pause.rs` knows both and is the only one that is asked. It is started in the menu of the icon and nowhere else, because a second place would only repeat it. It can be ended wherever it is seen.
- **It is always seen.** Somebody who has forgotten a pause would look for a fault. The quiet hours are not marked on the island, because a sign that is there every night says nothing.
- **Only the end is stored,** as a moment of the wall clock, so restarts, updates and sleep need no rule of their own. One alarm waits for the next change, and nothing looks again and again.
- **The clipboard is not polled during its pause.** The watcher ends instead of throwing away what it reads, and begins again with the next copy, not with what lies there.
- **Ending the quiet hours** is for this night. Its end is stored, so a restart in the night does not bring the silence back.
- **Left out:** a pause in the quick buttons, the radial menu and the shortcuts, a notification at its end, and other hours for every day of the week. On Windows the icon has a plain menu of the system, so a pause cannot be started there yet.

## 2027-01-01: The sound of macOS is off in the quiet hours

- **What happened:** with "as macOS plays it" the system played its own sound for a notification that we had kept quiet, because we only leave out our own.
- **Decision:** during a pause and the quiet hours the volume of the alerts is off, in the same way as with a sound of our own, and it comes back at the end, when NimbTray ends, and after a crash. An application that is marked as urgent then sounds with a tune of ours.
- **Not changed:** over an application in full screen the sound of macOS is still heard with this choice.

## 2027-01-01: A Focus mode keeps our own notifications back

- **Context:** macOS keeps the notifications of other applications back by itself. Ours are windows of our own, and nobody held them.
- **Decision:** they wait for the end of the mode. Whether one is on is seen in the menu bar, as in "Focus modes". The question is asked only when there is something to tell, and every 30 seconds while something waits. An observer is out of the question, because it would also get what is typed in other applications.
- **On at first,** because whoever turns a mode on wants silence. Without the Accessibility permission nothing is known, and the row in the settings says so.

## 2027-01-01: Small repairs around numbers, the timer and quick texts

- **A typed number above the limit** gives the limit and no longer its first digits: 25 hours became 2. Below the smallest one the field waits until it is left, because 1 may become 15.
- **A timer that waits to be pressed** left after ten minutes and was lost in a restart. Now it waits as long as it is needed and says when the time was up. After a restart it comes without its sound, for a day at most.
- **A long quick text** stopped the program while it was typed, and two in a row mixed their letters. They are typed one after the other on a thread that exists only while there is something to type.
- **Rows of the menu under the icon** have an order and can be hidden. A row that a later version adds stands where it does by default.

## 2027-01-01: On Windows NimbTray replaces its own file, without an installer

- **Context:** the plan from 0.1.0 was to run the new installer silently. The maintainer has decided on the way of macOS instead.
- **Why:** NimbTray is one file on Windows, and the zip with it is already in the signed list. So the release stays as it is, no second program has to be allowed by Windows, and the way back is a move of one file that we control. With an installer it would depend on how far that one had come.
- **The price:** the version in the list of installed programs is corrected by NimbTray itself, and for a few milliseconds there is no program in its place.
- **Two of our own things are new beside the program:** the folder `.NimbTray-update` while an update runs, which the installer removes as well, and the value `DisplayVersion` in an entry that our installer has made.
- **It is on for everybody** since 2027-01-02. The plan was to wait for a tester with a real computer. The maintainer has decided that the tester looks at it in the releases, after all cases have worked on a machine of GitHub. [How it works](updates.md#windows).

## 2026-12-30: Faults found by reading the code before 0.4.2

- **The panel opened again right after it was closed.** The pointer over the panel counted as a reason to open it, also while it was still moving away after a press or Escape. Now that opens it only if it was closing because the pointer had left it, and the reason is looked at again when the time to open has come.
- **The island stayed "under the pointer"** when its window became smaller, because the system reports no exit then. A press outside did not close the panel after that. The window asks for itself now.
- **A press on the icon was lost** for half a second after any press outside. Only a press in the menu bar counts as the one that has closed the menu or the panel.
- **The search base was deleted for every error that was not known to be harmless,** which with a full disk would have cost hours of looking at pictures. It is the other way round now: only a file that is not a base, a damaged one and one of a newer version are begun again.
- **What was opened last on other disks is looked up on a thread,** as the shelf does, because a server that does not answer can take a minute.
- **Reminders are compared in seconds** and not by the wall clock, which is another one after a flight. An order to store an event is given once until it is answered.
- **"Ease load" took helpers of macOS for its own.** A child of a program that was held back keeps the background class, also after its parent has ended, and is looked for under `launchd` then. But the system starts helpers there that it puts into the same class itself: 30 of them were running on the Mac of the trial, most of them extensions of the settings. One that had started while something was held back would have been taken out of the background at the end. Now a process under `launchd` that leads its own group and is in a folder of the system or in an extension is left alone. On the same Mac none of the 30 counts as ours any more. Not tried: whether macOS would have allowed the change.
- **The log cannot end the program:** `eprintln` panics when the terminal is gone. A run without a last word is an error only on macOS, because on the other systems nobody tells the program that the user signs out.

## 2026-12-30: A panel gets its spaces again each time it is shown

- **What happened:** with version 0.4.1 the panel stopped opening, over a browser in full screen and on the desktop, until the next start of the program. The program itself was well: the menu of the icon opened, and it asked the system eleven times to show the panel.
- **The cause,** from the log of macOS: when an application leaves the full screen, the Dock takes hidden windows from their spaces. The panel is hidden then. This time it lost all five, so it belonged to no space any more. In a trial later it lost only those of the applications in full screen. The system shows such a window without an error, and nobody sees it. The island is always visible and keeps its spaces.
- **Decision:** whenever a window that was hidden is shown, it stops being a window of all spaces for 50 ms and then becomes one again. It is the same way in two steps that already changes the rule about the full screen, and both use it now. In a trial with a window that was on another space only, this brought it to the user at once and to all spaces 50 ms later. Without the pause it did nothing.
- **It is done every time,** not only when `isOnActiveSpace` says no, because on the desktop it says yes while the other spaces are missing.
- **The same for the marks of the presenter mode,** which hide and come back in the same way.
- `cargo run -p nimb-shell --example full_screen -- leave` repeats it with a real full screen. **Tried on 2026-12-30 on macOS 27** with three other applications in full screen. After the window had left, the system took the hidden point from their three spaces and left it on the desktop, with the old way and with the new one. When the point was shown again, the old way left it there, and the new one brought it back to all three within 50 ms. Only the log of the system tells the difference, because the desktop is in front at that moment.

## 2026-12-30: The program writes down what happens to it

- **Context:** the panel did not open, and the program had nothing to say about it. Everything it reported went to a terminal that is not there when it is started from the Finder.
- **Decision:** a file `nimbtray.log` in the data folder, and `nimbtray.old.log` with what was before it. Each holds 1 MB at most. No library: about 350 lines in `nimb-core::log`, which every crate can use. No thread and no timer: a line is written when something happens, and straight to the file, so that a crash does not lose it.
- **What is in it:** the start with the version and the system, how the run ended, a crash with its place in the code, every error, and what helps to understand one: presses on the island and the menu bar, shortcuts, when the panel, the menu, the search and the settings open and close, another space, displays, sleep.
- **Two errors that no system reports:** a panel that was open and never on the display, and an event loop that did not answer for more than a second.
- **What is never in it:** anything typed, copied, searched for or received, and names of files. Errors can repeat what they were given, so only their first line is kept, without anything in quotation marks and without the folder of the user.
- **The user decides,** on the page "About" of the settings: off, only errors, or also what happened before them, which is what it does after the installation. The row says how many errors there were today and when the last one was, and the log can be copied for a message, shown in its folder and cleared. There is no viewer, because whoever wants to read it has a text editor.

## 2026-12-30: An automatic update waits for more, and two seconds longer

- **What happened:** found by reading the code. An update that was ready installed itself in the moment the panel closed. What had been pressed in the panel was still on its way then: the keys that paste an entry, the cross for a picture, the cleaning mode. The presenter mode and a speed test ended in the middle.
- **Decision:** it waits for the end of all of these, and starts two seconds after the panel or the settings have closed. A press on "Install" still installs at once.
- **A version that waits is thrown away when a newer one is out,** and nothing installs itself after the user has switched that off.

## 2026-12-30: npm gets the programs first and the command last

- **What happened:** for some minutes after 0.4.0 the package `nimbtray` was there and its programs were not. npm answers "not found" for up to five minutes more once somebody has asked too early.
- **Decision:** the workflow publishes the packages with the programs, waits until each can be downloaded, and only then publishes `nimbtray`.

## 2026-12-30: The panel opens over every application in full screen

- **What happened:** the user turned "Hide in full screen apps" off, saw the island over a browser in full screen, pressed it, and no panel came. After a new start of the program it did.
- **The cause:** macOS keeps the spaces that a window had when it was first shown. The change from "never over full screen" to "also there" did nothing for a window that had been shown before, also after it was hidden and shown again. The other way round it was the same, so the switch did nothing in either direction until the next start. A shortcut and a press on the icon had the same fault.
- **Decision:** the window stops belonging to all spaces for 50 ms and then gets the new rule. In a trial on macOS 27.2 with five spaces a small window was then on all five or only on the desktop, as asked, both when it was hidden and when it was shown. Without the pause the system does not notice the first step. `cargo run -p nimb-shell --example full_screen` repeats the trial with the code of the program.
- **The panel itself has no such rule any more.** It comes only when it is asked for, so it may open everywhere. The switch is only about the island.

## 2026-12-30: On Windows the island never takes the keyboard

- **What happened:** the panel closed by itself after a few presses. Windows shows a program no presses outside its windows, so the panel closes when it loses the keyboard. A press on the island gave the keyboard to the island, and its loss there looked like a press outside.
- **Decision:** the island and the notifications answer to a press without taking the keyboard. When the keyboard goes to the panel itself, nothing closes. A second press on the island within 0.4 seconds belongs to the first one, on every system.
- **The window procedure is replaced with the functions of `user32`.** The newer helpers of `comctl32` are missing under their names in the library that a program without a manifest gets, and then it would not start at all.
- **A trial on a real Windows machine:** [windows-trial.yml](../.github/workflows/windows-trial.yml) presses and types like a person and keeps pictures of the screen. It is started by hand, also for a published version.

## 2026-12-29: A description finds pictures and videos, with a model that is downloaded

- **Context:** the user wants to find a picture or a second of a video by what is on it, "a person in a red coat by the sea", on macOS and on Windows. The system knows single things only, and Windows not even those.
- **Decision:** SigLIP 2 by Google, base with patches of 32 and pictures of 256 points, run by `rten`. It understands Russian and English in one model, and its licence is the Apache License 2.0. No particular people are looked for.
- **Made smaller:** four bits for a weight, and only the pieces of words that Russian and English need. 119 MB to download, 151 MB on the disk instead of 1.5 GB. In a trial with 38 descriptions 31 were right and 2 false.
- **It comes only after a press,** from a release of this repository, and its sums are compiled into the program. The settings remove it again, with everything it has said.
- **The program never opens it.** The process that looks at pictures does, and one for phrases that lives with the search window. So nothing of it is in memory otherwise.
- **Each person is looked at alone** on macOS, because a small red coat is lost in a wide picture. Windows has nothing that finds people, so there the whole picture has to do.
- **Two groups:** what is surely meant, and "Weaker matches" below everything else. What is below both limits is not shown at all, because a random picture is worse than none.
- **`rten` and not ONNX Runtime:** it is Rust, so there is no library of 20 MB for each system, and it adds about 5 MB for each processor. It takes 116 ms for a picture with two threads.

## 2026-12-29: The field and the list of the search are two places

- **What happened:** Command and Y for a preview was not found by the user. The space bar is the usual key for it, but the cursor stayed in the text, so it wrote a space.
- **Decision:** the arrow down leads into the list, and there nothing can be typed. The space bar shows a file and hides it again, and the arrows go on while it is shown.
- **The first arrow down stays on the first row.** It is only a suggestion for Return until then, and has a fainter ground. Otherwise the best answer could be previewed only by going down and up again.
- **Space closes a video too,** and K stops it. One key that sometimes closes and sometimes plays would be a trap on the way through mixed files.

## 2026-12-29: The presenter mode listens and never blocks

- **Decision:** an event tap that only listens on macOS, low-level hooks that pass everything on in Windows. If NimbTray hangs, typing goes on. The permission is the one it has already.
- **The marks of the mouse are layers of the system** in a window that lets every click through. It exists only while there is something to see.
- **What is typed on another display is hidden** if one display is chosen, because notes for the teacher are not for the class.
- **Off after a restart.** A mode that shows every key must not come back unasked.

## 2026-12-29: Programs can be ended by force, after two presses

- **Decision:** this replaces the rule that nothing is ever forced to end. The user asked for it, for sessions and helpers without a window that nothing else can close.
- **One press is never enough,** and the question stands where the button was. The process is compared with its start time right before it is ended.
- **A relief at a press** is the same as auto relief without the wait. It frees no memory, so beside it stand the programs that use the most.

## 2026-12-29: What the first evening with 0.3.0 changed

- **A new version is a dot in the halo.** The icon of the menu bar keeps its shape, the halo opens at its upper right end and a dot of the accent stands in the gap. It can be told apart without its colour. It needs a look once a day in a program that runs for weeks, so there is a timer of one hour that compares the clock and nothing else.
- **A text from the screen comes in paragraphs.** Lines of one paragraph are joined at first, because most texts are pasted into a message or a document. One line, and every line as on screen, can be chosen. The old switch `breaks` is not taken over: whoever had it on had only seen the old default.
- **Icons are white everywhere.** They were grey until the pointer came, which looked like something that is off. Grey is left for what is off, missing or at rest.
- **Neighbours keep a gap of one point.** In sizes other than 100% Slint clears whole pixels, but draws only what touches the changed part before it is rounded. Of two things that share an edge, one then lost a line of pixels. A test now moves the pointer over every page and looks for what stays. One thing is left to Slint 1.19: where two changed parts overlap it draws an icon twice, and its soft edges are a little heavier until the next time.

## 2026-12-29: macOS may not end the application on its own

- **What happened:** on macOS 27.2 the application was gone half a minute after the user had taken a text from the screen. There was no crash. The log of the system shows `linkd`, the service behind Siri and Shortcuts: it had looked up the running application on its own account, let go of it, and after 30 s sent it the event "quit", as it does with applications that it has opened itself in the background.
- **Decision:** the application asks who has sent the event. A program from `/usr/libexec` is refused, because only services of the system live there. The user, a script, the settings of macOS, a restart and a signal end it as before.
- **Checked** with a tool that sends the same event: refused from a folder that stood for that of the services, obeyed from another one, and `kill` works. A real request of `linkd` cannot be provoked, so that one was not seen.

## 2026-12-29: Reading a text gets ready before it is needed

- **What happened:** the first reading took about a minute, and the user took it for broken. Vision builds four models for the chip and keeps them in the caches of the program, until the next version of macOS. Some are built only when a picture needs them, so the wait came back with a later one.
- **Tried:** the graphics processor, the processor alone and the live text of VisionKit. The first two still build the models for the Neural Engine. The third keeps them in a process of the system, but was as slow at its first time and needs a part in Swift.
- **Decision:** 20 s after the start a process reads two tiny pictures that need all four. This replaces the rule that nothing is prepared before somebody uses it: one minute of one core for each version of macOS is a fair price for a function that answers at once. While the user draws the rectangle, another process loads the models, so only the reading itself is left.
- **It can hang:** twice in nine such first readings Vision waited for itself and never came back. The process that asks gives the picture to another one then.

## 2026-12-29: Languages can be downloaded, with the models of Firefox

- **Context:** macOS 26 translates between 27 languages, older versions of macOS and Windows not at all, and nothing should cost money or need an account.
- **Decision:** the models of Firefox Translations, run by `fxtranslate` in a second process. 57 languages, each one downloaded only after a press. The trial is described in the entry below.
- **The system comes first** where it can do it, for each half of the way through English. Its words are a little better, and nothing has to be downloaded.
- **The files lie in a release of this repository,** not on the servers of Mozilla, which are meant for Firefox. Their sums are compiled into the program, so another file is refused wherever it comes from.
- **Packed with gzip** and not with zstd as Mozilla does, because gzip needs no other library. They get 2 to 20% larger.
- **Left out:** a choice between models, a folder for them, a limit for the speed, and Linux, where the search window has not been tried yet.

## 2026-12-29: Translations come from macOS, through a small Swift program

- **Context:** the search window should answer "translate hello to Thai" without a key, an account or a cost. macOS has a translator on the computer, and since version 26 it works without a window, but only Swift can call it.
- **Decision:** a helper in Swift of about 200 lines. It starts with the first translation of a search window and ends with the window.
- **A program and not a library:** with the hardened runtime macOS refused our library in a trial, because it takes only those of Apple or of the same registered developer. The entitlement that switches this check off would open the whole program to foreign code.
- **Which language it is:** the system says what it thinks of the letters. Alone, it took "привет" for Bulgarian, so the language of the interface and the ones used last count more. Its own hints do that too, but with 80 languages they gave another answer in one of five starts, so NimbTray does the weighing.
- **Without a translator in the system** a row opens Google Translate, DeepL, Yandex or an own address. Nothing goes there without a press.
- **For the other languages** see the entry above. NLLB is not an option, because its licence forbids commercial use.
- **Trial of the models of Firefox, 2026-12-29, Apple M2.** `fxtranslate` 0.5.1 (MPL-2.0) runs them in Rust, so the C++ engine is not needed.
  - Its `portable` feature is the one to take. The fast one needs C++, does not ask the processor what it can do (the M1 lacks the instructions it uses), and did not compile without the AVX2 flag, which the compiler of Microsoft spells differently.
  - Russian to Greek through English, portable: 3 to 4 ms a word, 24 ms for two short sentences, 23 MB of memory without the word lists. The fast one is about twice as fast and takes 2.6 to 4 times the memory.
  - 30 common words: Greek to English 29 right, Russian to English 28, where the translator of macOS had 29. The word lists that belong to the models made single words worse, so they are left out.
  - Text has to be cut into sentences with a limit, because the time grows faster than the length. Unknown letters come out as codes such as `<0xF0>` and have to be joined again.
  - Two directions of a language take 25 to 88 MB to download, all 57 languages 2.4 GB. The servers of Mozilla are meant for Firefox, so the files would need a place of our own.

## 2026-12-28: The cleaning mode blocks with a tap and darkens with a window

- **Decision:** an event tap on macOS and two low-level hooks on Windows take everything that is pressed, only while the mode is on. The system removes both with the process, so a crash gives the keyboard back.
- **Black windows, not the brightness and not a sleeping display.** A brightness of zero would stay after a crash, and a display that sleeps comes back with a lock. On macOS the black is one layer in one colour, so it needs no picture as large as the display, and the system itself does the fade.
- **NimbTray takes the front** for that time. Only the application in front may hide the pointer and keep macOS from switching to another one, and a field for a password hides its keys from a tap.
- **Presses and releases stay together:** what went down before goes up for the program that has seen it, and what was taken is let go before the mode ends.
- **Five presses with at most a second between them,** and a key that is held counts once. A cloth presses many keys at a time and slowly.
- **It ends by itself** after 10 minutes, on the lock and after sleep, so nobody has to know the way out.
- **No new permission, library or private function.**

## 2026-12-28: Programs can be held back

- **Context:** a computer with little memory hung during long builds, and a person who works beside a build has nothing to slow it down with. macOS shows who is to blame, and offers only to end it.
- **Decision:** NimbTray may change the priority of other programs, after a press or while "Auto relief" is on. It never ends or fully pauses one, and everything can be taken back.
- **How:** `setpriority` with the background class of macOS, and EcoQoS on Windows. Apple describes the class for other processes only for the command `taskpolicy`, which stays in reserve and is not used now. On small programs of our own a calculation took 5 to 15 times as long, and a small build about 4 times.
- **A percentage** is kept with `SIGSTOP` and `SIGCONT`, ten times a second. Two processes that should get 100% of a core together got 98%. A program from a terminal is left out: after a pause the shell took the terminal away, and the trial failed.
- **A second process** holds the limits, because a program that is paused when we crash would hang. After `kill -9` of the owner, a paused process went on after 3 ms.
- **Children** that were born while their parent was held back keep the class when the parent is given back. macOS marks such processes, so each of them is found and given back too.
- **Not on by default:** changing other programs is a decision of the user.
- **When it begins,** measured on a MacBook with 8 GB. During a build the processor was at 94 to 100% for 25 s, so its load is enough. In a jam of the memory it was at 36 to 60% only, 160 to 280 MB a second went to the disk and back, and the system called the memory short for moments. So a lot of swapping counts alone. Short peaks up to 115 MB a second also happen in daily work, and are over at the second look.
- **Not checked:** auto relief itself in such a jam. It was not switched on, because it would have held back the programs of the user.

## 2026-12-28: The speed test of macOS, and grades instead of megabits

- **Decision:** the built-in `networkQuality`. It needs no service, no account and no library. Apple sees the IP address, as with every download.
- **Live numbers** go only to a terminal, so NimbTray gives it one of its own. The result comes as a file.
- **Grades** say what the line is enough for, because few people know what 24 Mbit/s mean. The limits and where they come from are in the [specification](functional-spec.md#internet-speed-test-03-macos).
- **Expensive networks:** the Network library of macOS tells about them, about a VPN and about a change of the network, without a permission. The name of a Wi-Fi network would need the permission for the location, so only the kind is kept.
- **Windows and Linux:** Cloudflare is the first choice. Its module is open, but nothing says whether other programs may use its servers. NimbTray asks before it connects. M-Lab publishes the full IP address of everybody for ever, so it is out. The service of Ookla is licensed for personal use only.

## 2026-12-28: The search asks macOS what is on a picture

- **Decision:** the things and the text on pictures and in videos come from Vision, which is a part of macOS. NimbTray brings only the Russian names for its 1303 things.
- **Reason:** nothing has to be downloaded, and in our own trial it found a pineapple in a video at the right seconds. A model that understands whole sentences would be 135 to 215 MB. It can come later, also for Windows, as a download that the user asks for.
- **Six parts and the whole:** a small thing is lost in a large picture. Looking at six parts as well takes 45 ms, not 16.
- **A second process** looks at them, with the lowest priority. Its memory goes back with it, and a broken file ends only that process. The file is then skipped.
- **When:** on the charger, while nobody is there, and only after "Start". One single-shot timer waits for that, and only while something is unseen. The computer stays awake for it on the charger, which can be switched off.
- **Dependencies:** `objc2-av-foundation`, `objc2-core-media`, `objc2-core-services`, `objc2-pdf-kit` and `objc2-quick-look-ui`, the bindings of the same family that we have for the rest of macOS, and `rust-stemmers`, so that "pineapples" finds "pineapple".

## 2026-12-28: Two sources for files

- **Context:** the index of macOS knows the text of documents, but a new file only after 7 to 10 minutes. It says nothing about folders that are closed to us, not even that they are.
- **Decision:** the names in the chosen folders are kept in a base of our own, and the text and everything else comes from the index. The rows show which folders are closed.
- **No timer and no watching:** the dates of the folders are compared when the window opens. 11,200 folders take 12 to 15 ms.
- **Not used:** the journal of changes of macOS. Reading one day of it takes longer than 15 seconds.

## 2026-12-28: The search takes its keys for itself alone

- **Context:** Option and Space are the usual keys of several other applications. macOS gives them to everybody who asks, so one press opens two windows, and nobody is told.
- **Decision:** NimbTray asks for the keys of the search exclusively. Then only it hears them. If another application has done the same, macOS refuses, and the settings say so. All other shortcuts stay as they were.
- **The space that does not break a line** is typed with Option and Space. It stays on Option, Shift and Space.
- **Windows:** Control, Alt and Space, because Alt and Space open the menu of a window there.

## 2026-12-28: Questions go to Wikipedia, without a key

- **Decision:** facts come from Wikidata, everything else is the beginning of an article. The question is taken apart by our own list of Russian and English words, because Wikipedia does not understand whole questions.
- **When:** after Return. Only the words and the name of the program with the address of this repository go out, the same for everybody.
- **Not chosen:** a paid search needs a key. The model of macOS does not speak Russian. A small model of our own makes numbers up.
- **For the rest** there are two rows that open the browser. Duck.ai is the first assistant because it needs no account.

## 2026-12-28: The readings stay as they are while the menu bar is away

- **Context:** in full screen the readings folded up one after the other and unfolded slowly when the bar came down. NimbTray took "cannot be seen" for "has too little room".
- **Decision:** an item that cannot be seen counts as too wide only while the menu bar itself is down on that display, and only at the second look. Otherwise the readings keep their number, and with the first sign of the bar they are up to date again.
- **How the bar is known to be away:** behind an application in full screen there is no desktop, neither the window of Finder with the icons nor the one of the system behind the bar. The list of windows tells that without any permission. When the user lets the bar always hide, or in full screen, it counts as down while the pointer is at the upper edge.
- **A game** can take the bar away without the full screen of the system. macOS tells that by itself.
- **What tells nothing,** seen on macOS 27.2: the window of the bar stays in the list, and `currentSystemPresentationOptions` knows of full screen only in the application itself.
- **More readings are tried again only with more room.** Before, every move of a neighbour was a reason to try, and one that changes its width all the time would have made the readings come and go.
- **Nothing is drawn meanwhile:** the picture in the bar is most of what the readings cost, because the system draws it several times for every change.

## 2026-12-28: Full screen is quiet, and the island leaves

- **Context:** a trial with a window of our own showed that two switches, on from the start, did nothing on macOS 27.2. The island stayed over an application in full screen, hidden beside a camera and in the way everywhere else, and notifications did not wait.
- **Decision:** a window that has to stay away gets `NSWindowCollectionBehaviorFullScreenNone`. Notifications wait when there is no desktop on the main display, as described above.
- **Checked** with small windows of seven kinds side by side: only those with that behaviour, or bound to one desktop, left.

## 2026-12-28: What was turned off or not saved survives a new start

- **Context:** a search for bugs found places where a rare error cost something without a word. The microphones stayed off after an update, and the new version did not know that it was NimbTray. A settings file that could not be read for a moment was overwritten by the defaults. The shelf forgot what it could not store.
- **Decision:** a file with one line remembers the microphones, as others do for keep awake and the timer. Settings are read up to five times within a quarter of a second, and a file that nobody has read is put aside before the first save. The shelf tells what it does not take.
- **Not all of it was tried live:** a full disk and a file held by another program are only in the tests.

## 2026-12-28: What was asked for by hand comes over full screen

- **Context:** a press on the icon in the menu bar did nothing over an application in full screen, because the menu opened on the desktop behind it.
- **Decision:** the switch for full screen is about what comes by itself: the island and a panel that opens under the pointer. A press on the icon and a shortcut are a wish, so the menu and the panel come there.

## 2026-12-28: The memory allocator of macOS runs in its thrifty mode

- **Context:** after the panel and the settings were closed, NimbTray needed 15 to 20 MB and held 36 MB. The rest was free memory that the allocator keeps for later.
- **Decision:** `MallocSpaceEfficient` in the environment that `Info.plist` gives the program. Every start goes through the system, also after an update, so nothing else is needed.
- **Measured** on an M2 with macOS 27.2, two copies of 0.2.0 side by side doing the same: 28 MB instead of 48 with the panel open and 30 instead of 51 after going through its pages, with no more processor time. A few seconds after the panel is closed the difference is only 2 MB. Whether it stays small after hours of use has not been measured yet.
- **Tried before:** asking for the free memory back with `malloc_zone_pressure_relief`. On macOS 27 it returns nothing.
- **Risk:** Apple does not document the name. A system that does not know it ignores it, and everything is as before.

## 2026-12-28: The sound of every program on one page

- **Wish:** a level for each program, a program in the headphones and another one on the loudspeakers, and a louder microphone, all of it divided as one likes.
- **Decision:** one page for all of it. On the left how loud, on the right where. It takes the place of the list of outputs, so there is no second page about the sound.
- **How on macOS:** process taps of Core Audio. The other way is a driver, which needs an administrator, and a mistake in it leaves the whole computer without sound. With a tap, a crash of ours gives the sound back at once. Tried by ending the trial program twice.
- **What it costs:** the permission "System Audio Recording" and a purple dot of macOS while a changed program plays. The user has agreed to both. The text of the question says that nothing is kept.
- **One private function,** `responsibility_get_pid_responsible_for_pid`, finds the program for which a process of the system plays. Safari has no line without it.
- **One private device for each program** instead of one for all on the same output: then a change of one program is not heard in the others.
- **Devices with a microphone of their own are left out.** A private device that contains one would listen as well, with an orange dot, and wireless headphones would change to the sound of a telephone.
- **In a call nothing is touched,** unless the user wants it. Other projects report that echo cancelling breaks when somebody else plays the sound of the program.
- **Lost headphones mean silence.** Sound that jumps to the loudspeakers in front of others cannot be taken back.
- **No driver for the microphone.** So it cannot be louder than it is. In its place there is the level of the system, and "Hold the level" for programs that turn it down.
- **Windows** has a level for each program and keeps it, and that is what we change. The device goes through `IAudioPolicyConfigFactory`, which Microsoft does not describe. Its own volume mixer uses it, and other open programs do too. It has changed once, with Windows 11. If it is missing, a button opens the mixer.
- **Signature:** the hardened runtime needs an entitlement for the microphone and none for the sound of programs. The trial program had this runtime and was asked about like any other, and the service of macOS 27.2 that decides about it names no such entitlement.
- **Measured** with a trial program on an M2: see [performance.md](performance.md#allowed-background-timers).
- **Heard in NimbTray** on 2026-12-28, by a person, on an M2 with macOS 27.2 and in a package of its own with the hardened runtime: a program at 20% and at 200%, both clean. Speech at 50% in wireless headphones, with lips that fit. One program on the loudspeakers while the rest stayed in the headphones. The end of NimbTray while a program was at 20%: as loud as before at once.
- **Not seen yet:** a video stopped by itself when the headphones went into their case, so nobody knows how the silence after lost headphones works live. No call was made. Safari, sleep and a refused permission were not tried.

## 2026-12-28: Windows is no longer a beta

- **Context:** the label was there until somebody had tried NimbTray on real hardware. A version before 0.2.0 was tested by hand on a Windows 11 computer, and it works.
- **Decision:** the label goes from the README, npm and the releases. What the test brought up, such as a second display, is in 0.2.0.
- **Not checked:** Windows 10, what is new in 0.2.0, and the update from inside the program, which stays switched off on Windows.

## 2026-12-28: Readings beside the icon in the menu bar

- **Decision:** one status item with the icon and all readings in one picture that we draw ourselves. Every reading as an item of its own would be put into an order by macOS, could leave the bar without the others and would cost a window of the system each.
- **The icon stays:** macOS hides the whole item when it is too wide for the room beside the camera, and says nothing about how much room there is. So after a change of the width we look whether the item can be seen, and take readings away from the end until it can.
- **One timer:** it waits for the next measurement or for the next change of a clock, whatever comes first. Every 2 seconds, not every second: a load over one second jumps, and half of the wakeups are saved. The battery, the timer, "Keep awake" and the limits come with their events.
- **Nothing is measured** for a reading that is off, and nothing at all while the display sleeps or is locked. The picture is drawn again only when a text or a colour has changed.
- **Orange after 10 seconds** for the processor and the temperature, because every start of a program is a short peak. For the battery it is the time that is left, not the percent.
- **Limits of AI plans** are asked for when the reading is switched on, after an answer of the tool and after a limit has started over, at most every 15 minutes. An older number stays until then: without work it does not change.
- **Slint's own icon** stays for Windows. It has no place for text, and a menu bar item of Slint cannot tell where it was pressed.
- **Windows:** left out. The notification area shows only small square icons.

## 2026-12-28: The calculator is our own, and its rates come once a day

- **Decision:** the reading of what was typed, the tables of units and the names of the currencies are our own code in `nimb-core`, without a new dependency.
- **Reason:** the ready libraries read English only, or bring more than the whole page needs. Words in Russian have cases, and one word can be several things: "м" is a metre, a million or a minute.
- **Exact numbers:** fractions of two whole numbers with 128 bits. `0.1 + 0.2` is `0.3`. When they are too small for a result, the usual floating point takes over.
- **Rates:** the open address of Exchange Rate API. It needs no key and has 166 currencies with the baht and the ruble, which the European Central Bank does not publish. It changes once a day and asks for a link, which is on the settings page.
- **When they are loaded:** only when an amount of money is calculated or typed into the converter, and the stored rates are older than a day. After a failure the next try waits for a minute. Opening the page alone loads nothing.
- **What goes out:** the address, the same for everybody. What is calculated stays on the computer.
- **In memory** the tables, the rates and the history are only while the page is in front.

## 2026-12-28: A calendar page on top of the calendars of the system

- **Decision:** the events come from EventKit, so every account that works in the calendar application of macOS works here, and there is no sign-in of our own. The new dependency is `objc2-event-kit` from the family that the project already uses. The program grows by 0.04 MB.
- **Permission:** full access to the calendars, asked for only by the button "Allow". macOS has a weaker one that can only add events, but then nothing could be shown.
- **Found on the way:** the hardened runtime needs an entitlement for this. Without it macOS refuses without a question, and only a signed package shows that.
- **Holidays** come from the public files of Google, because macOS gives its own holidays only as calendars that the user has subscribed to, and a table in the program would be wrong after a year. The names of the files were asked for once and are a table of 245 countries. No country is chosen at first, so nothing is loaded without a choice.
- **One alarm:** the reminder has one timer for the next event. When the system says that something has changed, the next event is looked for again.
- **No double reminder:** the calendar application of macOS reminds too, and its banner is caught by us. Within two minutes only one stays, and ours goes first only when it has the button "Join". New events get no reminder of the system, because ours comes anyway.
- **The line that is typed** is read by a small parser of our own for Russian and English. What the user has corrected by hand stays, whatever is typed afterwards. In the other languages of the interface the example in the field stays English, because that is what the line understands. The names of countries and holidays are English there too.
- **Not on Windows and Linux yet:** the calendars there need a package identity or a service that not every desktop has. The page with holidays and own days works without them.
- **Not checked:** real calendars. Everything was tried with invented ones, because the permission is the user's to give. The memory that an open store of EventKit takes is not measured either.

## 2026-12-28: The microphone moves into a row of quick buttons

- **What happened:** the button of the microphone stood between the volume and the outputs, without a word, and its state was hard to read.
- **Decision:** a row of its own on Home, with captions, for everything that takes one press. The microphone is the first button. Order, number in a row, captions and every button are up to the user.
- **One list of actions:** a quick button is a button of the radial menu, so an action is written once and both have it.
- **Details in the place of the row** and not in a window, because the panel closes when the pointer leaves it.
- **Whoever had switched the old button off** does not get the new one.
- **One trait for all functions of the system.** Whoever carries one out says whether it is there, and a missing function has no button.

## 2026-12-28: Three quick buttons use private functions of macOS

- **Which:** the light of the keys (`KeyboardBrightnessClient`) and Night Shift (`CBBlueLightClient`), both in CoreBrightness, and the dark look (`SLSSetAppearanceThemeLegacy` in SkyLight). macOS has no public interface for them. The user has allowed them for these buttons and for nothing else.
- **When one is missing:** they are looked up when they are first needed, together with the types that they take and return. One that is gone or has changed takes only its own button away.
- **Cost:** the first question takes 20 to 30 ms, so it is asked once after the start and not when the panel opens. After that it is 0.1 ms, and only for buttons that are in the row.

## 2026-12-28: The lock and the screenshot use what macOS offers on its keys

- **Decision:** the screenshot presses the keys of the system, and the lock chooses the entry in the menu with the apple. Both need only Accessibility, which the app has already.
- **Alternatives:** Screen Recording for pictures of our own, and a private function for the lock. Both ask for more than the button is worth.
- **Keys that are different or off:** the ones for pictures are read from `com.apple.symbolichotkeys` before every press. The entry for the lock is found by its name for programs, so neither its keys nor the language matter.
- **A window:** after the keys the space bar changes from an area to a window. It is pressed only when the program of macOS that takes pictures runs, so it never ends up in a text.

## 2026-12-28: The switch of a tab is the switch of its function

- **Decision:** the tabs have an order of their own, and no second switch beside the one of the function. A page that is not wanted should not work in the background either.
- **Cost:** a function that should go on without its tab, such as the clipboard history, cannot do that. Nobody has asked for it.

## 2026-12-28: A Focus mode is seen in the menu bar, and only as on or off

- **Wish:** our own notification when "Do not disturb" or "Sleep" changes, and not the plate of macOS.
- **What was found on macOS 27.2.1, by reading only:** while a mode is on, the menu bar has an item for it, and Accessibility can see that. The item does not say which mode it is or when it ends. The files with the modes are closed to other programs. The plate is drawn by the program behind the menu bar, and no window of its own was seen for it, so there is nothing to move away.
- **Decision:** a notification that says on or off, off at first because the plate of macOS stays.
- **A question once a second instead of an observer:** an observer for that program also gets the events of other applications, with the titles of their windows and the text that is typed. NimbTray must not receive that, so this way is closed for good.
- **The name of the mode** is in the log of the system. Reading it takes 10 seconds and 260 MB each time, and the mode has long been seen by then. So it is left out.
- **Switching a mode:** macOS has an entry "Turn Do Not Disturb on/off" for keys, without any at first. The quick button presses them once the user has chosen some. There is no way to another mode without a new permission.

## 2026-12-28: World time reads the time zone files of the system

- **Decision:** the zones come from `/usr/share/zoneinfo`, read by our own small reader in `nimb-core`. It uses the rule at the end of each file, so summer time is right for dates after the last entry. No library was added, and an update of the system also updates the zones.
- **Windows has no such files,** but its library ICU knows the same zones by the same names, and an update of the system also updates them. The user chose it over a database inside the program, which would grow with it and get old. `icu.dll` is there since Windows 10 1903 and is loaded when the page is opened for the first time. Changes after the year 2100 are not asked for. Windows itself names a zone after one city for many countries, so the country of the user picks the city.
- **Places are two tables.** `places.txt` is written by hand: 244 countries and 673 main cities, which stand for their zones and are named on the map. `cities.txt` is generated from [GeoNames](https://www.geonames.org) (CC BY 4.0) and adds every other city with 100,000 people or more. Positions and zones of the first table were compared with GeoNames too: none is off by more than 0.35°.
- **Russian names of the second table are chosen by rules,** because GeoNames does not say which language a name belongs to. The rules follow the usual transcriptions, and `xtask/places/corrections.txt` has what they got wrong. Where no name can be trusted, the English one is shown.
- **To make the tables again,** unpack `cities15000.zip` of GeoNames and `ne_110m_land.zip` of Natural Earth, then run `python3 -I xtask/places/cities.py <folder>` and `python3 -I xtask/places/land.py <folder>`. Both need only Python 3.9 or later.
- **The map is drawn from the outlines of [Natural Earth](https://www.naturalearthdata.com)** (public domain) as dots. The zone of a dot is that of the nearest known place, not a real border. Smaller cities of GeoNames that this would put into another time add points without a name, so most cities lie right, but in empty land near a border a dot can still show the neighbour's time. Real borders would need a data set of several megabytes.
- **Phone codes are a table too,** compared on 2026-12-28 with the public lists of country calling codes and of the North American area codes on Wikipedia, and with its pages about the numbers of Canada, the United Kingdom, France, Morocco and Åland. The codes of the countries also agree with those of GeoNames. Less certain are the Vatican (`+39 06 698`), Svalbard (`+47 79`) and which of the islands a `+590` number belongs to, so all of them are shown there.

## 2026-12-28: Text of pictures, read by the system

- **Decision:** a button on a picture in the clipboard history and on the shelf copies its text. The reading is done by Vision, which is a part of macOS, through `objc2-vision` (Zlib, Apache-2.0 or MIT, the same project as the other bindings).
- **Why not a library of our own:** its models are tens of megabytes to download, and it reads worse. Vision knows 29 languages and works without the network.
- **A process of its own:** Vision keeps 40 to 75 MB in the memory of the process that uses it, also when it has nothing to do. So a copy of the program reads one picture and ends. The picture goes there through a pipe and never into a file.
- **The first time** macOS prepares its models for this program. That took 88 s on a MacBook Air M2, once, and a new version of the program does not need it again. After that a picture takes about a second. Running on the processor alone did not avoid it. A notification says so while it lasts, and nothing is prepared before somebody uses it (since 2026-12-29 it is prepared after the start).
- **Lines:** what stands side by side becomes one line, as in a table. With "Join into paragraphs" a gap, another size of the letters or a mark of a list begins a new paragraph, and a word that was divided is put together.
- **Text from the screen:** the user draws a rectangle with the cross of macOS, which NimbTray starts by pressing the keys of the system for "Copy picture of selected area". So it needs no permission to record the screen, only the one for keys. The picture comes over the clipboard, does not enter the history, and what was there before is brought back before the reading begins.
- **What the system does not tell:** nobody hears that the user has pressed Escape. So while the cross is there, NimbTray looks at the clipboard, the mouse button and the Escape key every 50 ms. It stops with the picture, with Escape, 3 s after a release without a picture, and after 60 s without a press.
- **Not on Windows and Linux yet.** Windows has a reader of its own, which needs a tester.

## 2026-12-28: An island on every display

- **What happened:** there was one island, and it always preferred the display with the camera. With a second display the user had to go back to the first one for everything.
- **Decision:** every display has an island at first. One is real and goes to the display with the pointer. The others are small windows that show the same values and know nothing else.
- **Why not a full island on each:** the panel, the glass, the details and the notifications would exist several times for one user with one pointer. A picture costs one small window without a timer of its own, except for the bars of the music.
- **Names of displays:** the system gives numbers that change after a restart. The settings keep the maker, the model and the serial number, and a count for displays that are equal in all of that.
- **Settings of 0.1.2:** the choice "main display" was the first one there and is read as "on all", because it was hardly ever picked on purpose. The new choice "Main" has a name of its own in the file.
- **Not checked:** two real displays. The computer of the project has one.

## 2026-12-28: Every disk counts, but not every volume is a disk

- **Decision:** the page shows what a person calls a disk: the one of the system, others inside, plugged in ones and servers. Helper volumes of the system, disk images and simulators stay out, because nobody can do anything about their room.
- **Servers** are asked by a thread of their own, never two at once. A server that has gone holds the question for up to a minute, and the panel would stand still for as long.
- **Taking out** goes through the file manager's own way, which refuses while a file is open. Nothing is forced.
- **Limits:** the number of gigabytes that the user has chosen is meant for the system disk. A stick of 16 GB can never have 25 GB free, so the others are full at a tenth of their size at most.
- **Not checked:** a real plugged in disk, a real server, and Windows.

## 2026-12-28: Twelve more languages

- **Decision:** German, Spanish, French, Italian, Polish, Brazilian Portuguese, Turkish, Ukrainian, Thai, Simplified Chinese, Japanese and Korean join English and Russian. Each stands in the list under its own name, so it is found in any language.
- **"Same as system"** takes the closest one: every kind of Portuguese gets the Brazilian texts. Traditional Chinese gets English, because the simplified characters are no stand-in for it.
- **Cost:** the texts are a few hundred kilobytes in the program and nothing in memory that was not there before.
- **What stays in English or Russian:** what is new in a version, and the words that find an emoji.
- **Quality:** the texts were compared with the English and the Russian ones and measured in the layout. Nobody who speaks these languages every day has read them in the program yet. Corrections are welcome and need only a change in one `.po` file.
- **Tests:** every language has every text and every placeholder, and nothing overflows in any of them.

## 2026-12-28: The keys for pasting belong to the shelf only under the pointer

- **Decision:** ⌘V is taken from the other applications only while the panel is open on the shelf and the pointer is over it, or while the panel has the keyboard.
- **Reason:** a panel that opens by hover does not take the keyboard, so the keys would go to the application behind it. Taking them for good would break pasting everywhere else.
- **Pictures:** what has no file gets one in a folder of the shelf. Everything else on the shelf stays a reference to the file of the user.

## 2026-12-28: The interface is compiled once for the tests

- **What happened:** one small unit test made the compiler build the generated interface twice at the same time, with 3.3 GB each. A computer with 8 GB spent its time on swapping.
- **Decision:** `nimb-ui` has no unit tests. All of them are in its `tests` folder.

## 2026-12-28: A microphone without a switch counts only while somebody listens to it

- **What happened:** an iPhone nearby is a microphone of the Mac, and it has neither a switch nor a volume. The rule "all of them are off" could never be met, so the microphone of the Mac was silent while the button said that it was on, and the next press turned it on again.
- **Decision:** such a microphone counts as off while no program records with it. As soon as one does, the sign goes, the button turns orange and a notification names it.
- **If the system itself has chosen it,** the microphone of the Mac takes its place while everything is off, and gives it back afterwards. A choice that the user makes in between stays.
- **Where nothing can be silenced** the app never says "off".
- **Not checked:** a call that really uses the microphone of an iPhone.

## 2026-12-28: Keeping awake without an end leaves the values where they are

- **What happened:** "Keep awake" stood last in the order, and that was how the island knew not to take the place of time and battery for it. A new kind of event was added behind it, and the values were gone.
- **Decision:** the place in the order no longer matters for that. It is only the cup beside the values. The time that is left is shown only where it has an end and stands before something else that goes on.
- **New kinds of events** go into a stored order behind their usual neighbour, not to the end.
- **Found on the way:** without a camera the island stayed empty after the start until something else was drawn, because values that come after the first picture did not ask for a new one. Now they do.

## 2026-12-27: What is new comes in three blocks

- **Decision:** every version shows what was added, then what was removed, then what was fixed, with a green plus, a red minus and a yellow wrench. A block without lines is left out.
- **Why with colours,** when the accent is the only colour everywhere else: here the colour is the meaning, and the sign and the heading say the same for everybody who does not see it.
- **Where it comes from:** headings of the third level in `CHANGELOG.md` and in the Russian file. The release on GitHub has the same blocks.

## 2026-12-27: Emoji have a window of our own

- **What happened:** the button for emoji pressed the keys of the system for its window. On a Mac where the user had given that menu entry other keys, nothing came. The window of the system also takes a moment to open.
- **Decision:** a window of our own in the place of the menu, with a search, the last ones and skin tones. The emoji are drawn with the font of the system, only those in sight and on a thread that ends with the window. Closed, it leaves nothing behind.
- **Data:** the list and the English and Russian names come from Unicode and are built into the program. No new dependency.

## 2026-12-27: Every user brings an own key for GIFs and pictures

- **Decision:** Giphy and Pexels are asked with a key that the user gets there without paying. NimbTray has no key of its own. The search is off until it is turned on, for each service by itself.
- **Reason:** a key in a public repository belongs to everybody, and its limit would be shared by all users. A server of ours would see what people look for.
- **Limits:** a new key of Giphy allows 100 searches in an hour, one of Pexels 200. A search starts only after a pause in the typing, and the next page only near the end of the list.
- **How it asks:** through the `curl` of the system, like the updates, so there is no new library for the network. The key goes to `curl` through its input, where other programs cannot see it.

## 2026-12-27: Pictures go over the clipboard and give it back

- **Decision:** a picture is copied, the keys for pasting are pressed, and 1.5 s later the clipboard gets back what it held.
- **Reason:** there is no other way into the applications of others. Losing what somebody has copied would be a bad surprise.
- **Limits:** more than 32 MB, or something that another application only makes when it is asked, is not kept.

## 2026-12-27: Stickers are folders of the user

- **Decision:** a set is a folder with pictures. Nothing is written about them anywhere else, so sets can be made, renamed and filled in the Finder as well.
- **Reason:** macOS has no public way to its own stickers, and reading its private files could break with every update. Dragging them into a set works without that.

## 2026-12-27: Folders on the radial menu are one level deep

- **Decision:** a folder opens in the place of the menu, and the middle goes back. A folder holds no other folder.
- **Reason:** two movements reach a hundred buttons. With more levels nobody remembers where something is.

## 2026-12-27: Icons to choose from are Phosphor Icons

- **Decision:** the filled icons of Phosphor under the MIT licence, only as outlines and with Russian words for the search. An emoji or a picture of the user works as well.
- **Reason:** one large set in one style. The outlines take about 0.6 MB in the program before it is packed, and nothing is read until somebody chooses an icon.

## 2026-12-27: The notifications of all applications come out of the island

- **Decision:** on macOS NimbTray shows what other applications tell, in the place and the look of its own notifications, and keeps a list below the island. The system keeps its own list. A choice brings back what hung there before.
- **How:** macOS has no public way to receive the notifications of others. With the Accessibility permission, which NimbTray has already for the volume keys, a program may read the window that shows them and move it beside the display. The notification ends there by itself, a press on it opens the right place, and the list of the system stays complete. Nothing is read from the database of the system, and that would need access to the whole disk.
- **Not chosen:** switching the banners off in the system settings of every application. Then nothing could be read, and the user would have to do it for each of them.
- **The sound** can only be silenced through the volume of all alerts. So the sound of the system stays until the user chooses another one, and the volume from before is kept in a file and comes back even after a crash.
- **What can end this:** from macOS 27.3 on, the user can restrict which programs may be read through Accessibility. What that means for the program that shows notifications was not tried, because 27.3 is not out yet. If the window changes its structure, nothing is caught and the system shows its banners as always.

## 2026-12-27: A low battery pauses "Keep awake"

- **What happened:** the battery fell below 20 % while it was on without an end. It stopped, which was right, and stayed off after that, also with power. Whoever had turned it on found it off.
- **Decision:** a low battery is a pause. The switch stays on, the row says why nothing holds the computer awake, and it goes on by itself when there is power or another level is chosen, also after a restart. Turning the switch off ends the pause.
- **Costs nothing:** the system tells about the battery, no timer runs for it.

## 2026-12-27: The panel comes out while its look is changed

- **Decision:** the transparency of the glass and the size of the panel are sliders. While one is held, the real panel comes out and changes with the hand, and two seconds after the hand has let go it leaves again. A number can still be typed beside each slider.
- **Reason:** nobody knows how 35 % or 110 % looks. A small picture in the settings would only be a guess, because the glass depends on what is behind it.
- **In front of what:** the panel covers the settings, unless it would cover the slider. Then the settings come to the front for that time.
- **Cost:** nothing is written to the disk while the hand moves, only when it lets go.

## 2026-12-27: The size is a zoom of the whole panel

- **Decision:** the size goes from 70 to 150 % and scales the panel with its texts and its corners. The island keeps its size, because the camera of a MacBook does not grow.
- **Reason:** a wider panel with the same small letters would not help anybody who asked for a larger one.

## 2026-12-27: The user decides what is more important in the island

- **Decision:** the order was fixed in the code, now it is a list in the settings: volume and brightness, the charger, the timer, the AI tools, music, keep awake. What stands higher takes the place of what is below it.
- **Keep awake as the last one** has only its cup, as before. Higher up it also shows how long it still lasts.
- **The charger is new:** the charge is shown for four seconds after the cable was plugged in. The system tells about the cable, so nothing runs for it.

## 2026-12-27: Hours without notifications end with an alarm

- **Decision:** a notification that comes in the quiet hours or over an application in full screen waits. At the end of the hours one alarm on the wall clock lets it go on. The alarm exists only while something waits.
- **What was asked for by hand comes at once,** such as an example or the answer to a key.

## 2026-12-27: The settings can be saved in a file

- **Decision:** the file is the same `settings.toml` that the app uses, without anything that belongs to one computer. Paths of programs in such a file are never taken over, because a file from somebody else could start a program that way.
- **Back to the start** keeps the history, the notes, the shelf and the quick texts. They are work and not settings.

## 2026-12-27: Warnings of the computer cost one look in ten minutes

- **Decision:** a full disk is told by default, heat and memory only on request. All three share one timer: every 10 minutes for the disk alone, every 30 seconds with one of the others.
- **Reason:** a disk fills up slowly, and one question to the system in ten minutes cannot be measured. Heat and memory change fast, and a look every half a minute is only worth it to somebody who asked for it.
- **Not a nuisance:** heat and memory have to be there twice in a row, and heat is told again only after the processor was 10 °C cooler. The disk is told at the limit and once more at a fifth of it.

## 2026-12-27: A press on an entry can paste it

- **Decision:** the entry is copied, the panel leaves, and then the keys for pasting go to the application in front. Copying stays the first choice.
- **Reason:** it is what a history is opened for. Typing the text instead would lose pictures, files and line breaks.
- **Permission:** the same one as for the quick texts. Until it is given a press only copies, and the settings show the button for it.

## 2026-12-27: The shelf forgets when somebody looks

- **Decision:** items older than the chosen number of days go when the shelf is opened or something is put on it.
- **Reason:** nobody can see an old item on a closed shelf, so a timer would wake the computer for nothing.

## 2026-12-27: File windows of Windows have their own thread

- **Decision:** the windows for choosing and saving a file run on a thread that exists only while they are open.
- **Reason:** they need their own way of talking to the system, which the thread of the interface has set up differently. Linux has no such window without a new dependency: a program is typed, and saved notes go to the folder for downloads.
- **Not checked:** nobody has run this on Windows yet.

## 2026-12-27: A new note and an open history take the first letters

- **Decision:** the key for a new note opens the panel and gives it the keyboard at once, and the field takes the cursor as soon as it is there. Letters typed during the animation are kept.
- **Answers to keys do not wait.** A notification about a key that was just pressed replaces the one in front.

## 2026-12-27: Keep awake can have a reason instead of a time

- **Decision:** three reasons turn it on without a press: an AI tool that works, a second display and open applications. All are off until the user asks for them.
- **Off is off.** Turning it off by hand sets aside the reasons of this moment. A function that comes back on after the user has turned it off would not be trusted.
- **It is no module any more.** The switch of the module only hid the row, and next to the real switch nobody could tell them apart. Who had it off keeps a home page without the row.
- **Cost:** nothing runs for them. The logs of the AI tools are followed as for the island, the system tells about displays, and two notifications of the system tell about applications, only while there is a list.

## 2026-12-27: The island follows the pointer without a timer

- **Decision:** with "With the pointer" the app listens to movements of the pointer, but only with two displays. After one event it stops listening for 250 ms, looks once and listens again.
- **Reason:** the system has no event for "the pointer is on another display". Listening without a pause would wake the app up to a hundred times a second.
- **Not checked:** the computer of the project has one display.

## 2026-12-27: A key for the microphone turns all of them off

- **Decision:** every input device is silenced by its switch or its volume, not only the one that the system prefers.
- **Reason:** a call can use another microphone than the system does. A sign that says "off" while somebody listens would be the worst fault this app could have. So the sign is there only if all of them are off, and one that cannot be silenced is named.
- **While it is off** the app waits for events of these devices. While it is on nothing is watched.

## 2026-12-27: The sign is a halo and nothing else

- **Decision:** the icon is one large tilted halo out of divisions, white with an orange front. In the menu bar it is one plain ring. The bar below it is gone.
- **Reason:** a ring above a bar looked like something from a bathroom. The divisions, the tilt and the two colours keep it apart from signs that are a letter O.

## 2026-12-27: Keep awake means also with the lid closed

- **What happened:** "Keep awake" was on, the lid was closed, and the Mac slept 12 seconds later with "Clamshell Sleep" in its log. A line in the interface had said so, but a line does not keep a computer awake.
- **Decision:** `pmset -a disablesleep` goes on and off together with the function. It is the only thing on macOS that is stronger than the lid.
- **Permission:** asked for once, in the system's own window, so NimbTray never sees the password. A file in `/etc/sudoers.d` allows this user two commands with fixed arguments and nothing else. `visudo` checks it before it counts. Asking for the password every time, or a service that runs as root, would both be worse.
- **A second process** holds the setting, because it would outlive a crash, and a computer that cannot sleep gets hot in a bag. It is our own program, waits on a pipe and never wakes up. 30 seconds of patience after a sudden end let a new version go on without a gap.
- **Removing it:** `sudo rm /etc/sudoers.d/nimbtray-$(id -u)`.
- **Replaces** the rule that a closed lid is a limit to be stated.

## 2026-12-27: What runs survives, and an update does not wait for it

- **Decision:** the timer, the pomodoro and the stopwatch are written down like keep awake and go on after a restart. An automatic update no longer waits until keep awake and the timer are off. Only a countdown that has just finished is still waited for.
- **Why:** with keep awake on for days, the update would never have come.
- **An end during the restart** is announced at the next launch if it is less than 10 minutes old.

## 2026-12-27: A note in another encoding stays readable

- **Decision:** a note file that is not UTF-8 is shown as well as possible instead of hiding all notes. UTF-16 is read exactly. For anything else a copy named `.txt.original` stays beside the note before the first change.

## 2026-12-27: Keep awake survives a restart of the app

- **What happened:** "until turned off" was on, the app was replaced by a new version, and two hours later the display went dark. The new version had started with it off, and nothing said so.
- **Decision:** the running session is written to a small file of its own and goes on at the next launch, with the same end. Turning it off, its end and switching the function off remove the file.
- **Replaces** the rule that it is off after every launch. That rule was meant to save the battery, and the battery has its own limit.
- **Not in the settings:** it is a state and not a choice, and it changes without the user.

## 2026-12-27: A row, a page and a window for every function

- **Decision:** the menu under the icon lists the functions with their state. A press opens the choices of every day in the same menu, and a gear there opens the page with everything. The settings window has one page per function, and the page with ten bare switches is gone.
- **Why:** two switches and five links told nothing and led nowhere. Whoever sees a switch wants to know what it does and to change it there.
- **Replaces** the rule of one panel without a second menu, and the limit of five options per module.
- **How it stays light:** the menu exists only while it is open. The modules write their state into the panel as before and say that something has changed, and only an open menu copies it. Nothing new runs while it is closed.

## 2026-12-26: Fingers on the trackpad through public events

- **Decision:** the tap with four fingers comes from gesture events of the system, through a listening event tap. NimbTray has the permission for it already, because of the keys for the volume.
- **Alternative:** the private framework for the trackpad. It can change with any version of macOS, and nobody promises that it stays.
- **Cost:** the app wakes up while a finger is on the trackpad, see [performance.md](performance.md#radial-menu). It listens only until it is clear that no tap will come, and again 100 ms later. That cut the cost to less than a half.
- **Learned:** the system gives the numbers of fingers again, and sends events without fingers in the middle of a touch. Only the phase of a finger says that it has just come down. Without the tap in the settings, or without the module, nothing listens.

## 2026-12-26: The radial menu types, it does not paste

- **Decision:** a quick text goes to the application in front as typed characters. A line break is Shift and Return.
- **Why not the clipboard:** it would replace what the user has copied, and the history would fill up with the same texts.
- **Not in the way:** the menu never takes the keyboard after a tap, so the cursor stays where it was. Opened with a shortcut it takes the keyboard for the arrows and gives it back before it types.

## 2026-12-26: Our own menu under the icon on macOS

- **Decision:** a small window with the glass of the panel instead of the menu of the system. Windows keeps the menu of the system for now.
- **Why:** switches show their state at a glance, and it looks like the rest of the app.
- **Cost:** keys and closing are our own work. The window exists only while it is open.

## 2026-12-26: Ready values are never the only choice

- **Decision:** wherever a number can be picked, there is a field for another one.
- **The clipboard is careful:** a number counts when the field is left. On the way to "14" there is a "1", and that would delete everything older than a day.

## 2026-12-26: GitHub updates the Homebrew tap after a release

- **Decision:** a workflow here writes the new version and checksum into `homebrew-tap`, with a deploy key that can write only to that repository.
- **Why a key:** the token that GitHub gives a workflow is for its own repository only. A personal token would open all repositories of the account.
- **Why not a schedule in the tap:** it would need no key, but it runs hours later, and GitHub stops schedules in a repository without changes for 60 days.

## 2026-12-26: The npm package for Windows has a name of our account

- **Decision:** `@remdee1396/nimbtray-win32-x64` instead of `nimbtray-win32-x64`. The packages for macOS keep their names, because npm had taken them already.
- **Why:** npm refused the name as spam. A name below an account can only be used by that account.
- **For the user nothing changes:** the command is still `npm install --global nimbtray`.

## 2026-12-26: The first start after an update shows what is new

- **Decision:** the page "About" opens once, with the lines of the changelog for every version since the last one, below a large button for a donation. The same page shows both at any time.
- **Why no window of its own:** one page to draw and to test, and the user learns where to find it again.
- **Where the text comes from:** `CHANGELOG.md` and a Russian file beside the code, built into the program. Nothing is downloaded for it.
- **Not in the way:** never at the first start after an installation, and in full screen only afterwards.

## 2026-12-26: One installer for each system

- **macOS:** one disk image for Apple silicon and Intel together, so nobody has to know their processor. It is about twice as large as one for a single processor and stays far below the limit of 30 MB. The updater and npm take the smaller archives for one processor.
- **The window of the disk image** is written by our own task. The usual way controls Finder with a script, which needs a permission and a visible desktop, and fails on a build server.
- **Windows:** Inno Setup. It is free, it installs for one user without administrator rights, and the runners on GitHub include it. WiX makes packages for administrators and needs far more text for the same, NSIS would have to be downloaded for every build.
- **npm:** a small package with the command, and one package for each system as an optional dependency. Nothing is downloaded by a script during the installation, which many people switch off for good reasons.
- **Homebrew:** a cask in our own tap. The official one asks for notarization.
- **Origin:** GitHub attests every file of a release, so anybody can check that it was built from this repository.

## 2026-12-26: Updates are signed by us and installed by the old version

- **Decision:** at most one check a day when the panel opens, on by default, with a switch. One press installs. A copy from our DMG replaces itself, waits for a sign of the new version and swaps back without one. Homebrew, npm and Linux packages are left to their own tools. On Windows 0.1.0 only opens the release page. The design is in [Updates](updates.md).
- **Trust:** a minisign signature, checked with two keys inside the program, because an ad hoc signature proves nothing about the author. The private keys are not on GitHub. The check uses the crate `minisign-verify`, which has no dependencies.
- **On by default:** this replaces the earlier rule. A check that is off would not reach people when there is a security hole. The request names nobody and nothing, see [Privacy](privacy.md).
- **macOS identity:** a certificate of our own instead of ad hoc signing, from 0.1.0 on. In a trial a permission that the user had granted survived the change to another build, and with ad hoc signatures it was lost.
- **Cost:** what the updater of 0.1.0 cannot do, no later version can add for those who have it.

## 2026-12-26: Starting with the system is off, and only the system remembers it

- **Decision:** a switch in General, off at first. macOS: `SMAppService`. Windows: the `Run` key of the user. Linux: a file in the `autostart` folder.
- **No setting of our own.** The user can change it in the system as well, so the settings window asks the system every time it is shown. If macOS wants a confirmation, the switch becomes a button that opens the right page.
- **Not offered** by a copy that runs from a disk image or from the hidden folder where macOS puts new applications, because that place will be gone.
- **Uninstalling:** macOS forgets an application that is gone. The Windows installer removes the value. After removing the npm package on Windows the value stays and starts nothing.

## 2026-12-26: The volume and brightness keys belong to the island

- **Decision:** on macOS NimbTray takes these keys with an event tap and changes the level itself. The system never sees the key, so it does not draw its own display above the island.
- **Permission:** Accessibility, given by hand. Without it everything works as before, with two displays. NimbTray asks with one of its own notifications after the start, and once more at the first level that both displays show. The settings have the same button. Once the notification is answered or closed by hand, it does not come back. The first build had only the button in the settings, and nobody found it.
- **Noticing the permission:** `AXIsProcessTrusted`, once a second for 3 minutes after "Allow" was pressed. `CGPreflightPostEventAccess` asks the system only once and repeats that answer until the program ends, so the first build needed a restart. Measured on macOS 27.2: five calls, one request to the system. The tap asks for system-defined events only, so ordinary keys never reach the app.
- **Considered and refused:** stopping the process of the system that draws the display. It changes with every macOS version and leaves the system without a part of itself.
- **Left to the system:** full screen, outputs without a volume of their own, the keys for the keyboard light, and Option alone, which opens the system settings.

## 2026-12-26: Pages are switched at the lower edge

- **Decision:** a row of equal buttons at the lower edge, and the readings alone at the top. All pages are as high as Home, so the row does not move when the page changes.
- **Tried before:** the same signs at the top beside the readings, where they were crowded. Buttons drawn like the keys of a piano were too much.

## 2026-12-26: Notifications of our own, as a small drop of glass

- **Decision:** NimbTray draws its notifications itself. A drop of system glass leaves the island, opens into a banner 310 to 360 points wide and 50 high, and flows back.
- **Tried before:** a black banner that was a part of the island, with the words around the camera, and glass banners of 440 by 88, 372 by 74 and about 230 by 48 points. The large ones covered too much of a small laptop display, the last one was hard to read. Wide and low won.
- **Reason for our own:** the notifications of the system need a permission, look the same for every application, and appear in the corner. Ours need none.
- **How:** a movement is a pure function of time in `nimb-core`. The clock of the interface drives it, and it stops with the banner. The flowing glass is the public `NSGlassEffectContainerView`. Before macOS 26 there is a blurred shape without the flow.
- **Queue:** at most one notice of each source, so nobody has to click away a pile.
- **Quiet:** full screen, mirroring, sleep and lock are visible without a permission. A Focus and a shared screen are not, so they are not respected yet.
- **Other applications:** their notifications are not shown. macOS has no interface for reading them. The ways around that need a strong permission, and they are a separate decision.

## 2026-12-26: Protection of the repository

- **Decision:** GitHub refuses to delete or overwrite `main`, and to move or delete a tag that starts with `v`. Nobody is exempt, the owner included. Published releases cannot be changed. Checks of pull requests from outside start only after an approval. Workflow steps must be pinned to a full commit. Alerts for vulnerable dependencies are on.
- **Cost:** a wrong version tag cannot be reused. The fix is a new version.

## 2026-12-26: Levels in the island, sound without a track, an icon in the bar

- **Levels:** the island shows the volume and the brightness while they are changed, in the style of the limit gauges, so there is one way to draw an amount. Keys move the brightness by a sixteenth at once and the light sensor creeps, which is how they are told apart. Hiding the display of the system needs a permission, see the entry about the keys above.
- **Sound without a track:** many applications play sound and never say what. Core Audio tells which process does, so the user sees at least the application. Services of the system are left out, because they answer to every sound.
- **Icon:** a halo above the island, because a nimb is a halo. It is drawn in code from three shapes, white or black after the colour of the bar. The bar entry is the one that comes with Slint, on macOS and Windows only. It adds no library there. On Linux it would bring `ksni` and an executor for it, so that waits for a decision.

## 2026-12-26: The capsule can be moved where no camera holds it

- **Decision:** a long press of two seconds, then dragging. The place is stored in parts of the display, so it survives another resolution. The settings bring it back to the middle with one press.
- **Reason for the long press:** the capsule is pressed many times a day to open the panel, and nobody should move it by accident. While it can be moved, a short press therefore counts when it ends and not when it begins.
- **MacBooks:** the island belongs to the camera and stays there.
- **Testing:** `--no-camera` treats the display of a laptop as one without a camera.

## 2026-12-26: Frames are handed over in the byte order of Core Animation

- **Decision:** the macOS window draws blue, green, red and alpha instead of red first. Core Animation drew every frame into a new picture before showing it, and that was most of the work for a clock that changes once a second.

## 2026-12-26: The resting island shows what is going on

- **Decision:** one sign and one short value for a running countdown, a question that an AI tool works on, or music. When nothing goes on, one quiet value on each side that the user has picked. An earlier version showed the plan of the AI tool as a gauge and a percentage. That was too loud for something that is always there, and the limits do not change while one waits.
- **Seeing the work:** the system tells us that a file in the conversation folders of Claude Code, Codex or Antigravity has changed. macOS file events and Windows change notifications cost nothing while nobody writes.
- **Knowing its length:** only the new lines at the end of the changed logs are read, for the time of a question, the end of its answer and the counted tokens. Text is stepped over. Antigravity writes no such log, so there the work begins with the first change and ends after two quiet minutes, without tokens.
- **A question counts only once an answer begins,** because commands that the tools handle themselves look the same in the logs. Helpers that a session starts have logs of their own and are left out.
- **Limits** are asked for when somebody looks at the details, no longer while a tool works. A closed panel therefore starts no program.
- **The clock** moves once a second for an hour and then once a minute, because seconds say little about something that takes hours.
- **Loads and the network** are measured every 2 seconds, but only while they are shown. The time waits for the next full minute, the battery for its events.
- **Width:** it comes from the widest text of the kind, so nothing moves when a digit changes. The window is as large as the island and covers that part of the menu bar.

## 2026-12-26: Safer packages, links and files

- **Private folders:** a package is refused when a file in it contains the home folder, the folder of the repository or the folder of the user name. Before that only the home folder was replaced, so the rest of the path stayed readable in the program. A user name on its own is not searched for: on GitHub it is `runner`, an ordinary word.
- **Hardened runtime:** macOS packages have it although they are signed ad hoc. Without it any program of the user could load its code into NimbTray and use the permissions that were given to NimbTray. No entitlements are needed.
- **Links:** only `http` and `https` addresses are opened. Dropped addresses of other kinds, and those already on a shelf, become texts. Asking before opening was the other choice, but such addresses are rare on a shelf, and the question would have to explain what each kind can do.
- **History that is off:** its age limit is applied once at every start, without a timer. Entries can therefore get older than the limit while NimbTray keeps running with the history off. Switching it off deletes nothing by itself, because it may be switched on again and deleting cannot be undone. A button to delete appears instead.
- **Access:** the data folder gets the mode 0700 at every start, and settings, the lock and temporary files get 0600. The file helpers moved from `nimb-clipboard` to `nimb-core`, because the settings need them too.

## 2026-12-26: Timer, pomodoro and stopwatch share one page and one alarm

- **Decision:** a page of its own with everything, and a short row on Home. The row alone was not enough: nobody looks for the breaks of a pomodoro in the settings, and three signs without names have to be learned. One of the three modes runs at a time, and they give way to what runs, because nobody switches then. Several timers, laps and tenths of a second are left out.
- **A scale instead of buttons:** the first version had four fixed lengths and a field with plus and minus. A scale of minutes that moves under a mark does the work of both in the same line. A length on it is one press or one movement away, and the last one is already chosen.
- **Pomodoro:** its parts follow each other without a press. The length of a session is on the scale, the breaks and the number of sessions are fields below it.
- **End:** a moment of the wall clock and the same alarm of the system as for Keep awake. Nothing ticks while the panel is closed, not even for the stopwatch. The digits are refreshed only while Home or the page of the timer is in front.
- **Finished:** the row says so until it was on the screen once, or for 10 minutes. A computer that slept past the end counts them from waking up, so nobody misses it.
- **Sound:** an alert sound through the audio services of macOS and the user's sound scheme on Windows. The system plays it, at the volume and on the device for alerts, so our process keeps no audio thread and needs no sound file or dependency. It is short, so at the end it comes again until somebody looks, for 5 minutes at most.
- **Place:** below Keep awake, because both are about time and have the same shape. A wide sheet from 1420 points puts Keep awake, the timer and the limits side by side. A narrower one has the timer under Keep awake.

## 2026-12-26: Every corner is round

- **Decision:** the panel, the grown island and the capsule are rounded alike on all four corners. The open panel floats 6 points below the menu bar or the island, so the upper corners can be seen.
- **Reason:** square upper corners under a transparent menu bar looked like a mistake, not like something attached to it.

## 2026-12-26: The island grows under the pointer, and the panel grows out of it

- **Decision:** in the island style a small growth says that the island can be pressed. The panel then starts as wide as the island and widens on its way down. The other two styles have no island, so they stay still and slide down at full width.
- **How:** the window of the island is larger only while it is grown, so at rest it covers no menus and takes no presses beside the camera. The page is laid out once at its full width and only uncovered, so opening costs no extra layout.
- **Reduced motion:** both movements are switched off by the setting of the system.

## 2026-12-26: Keep awake ends by the wall clock

- **Decision:** the end is an alarm of the system, a dispatch timer on macOS and a thread pool timer on Windows, both set to a moment of the wall clock. It is not a timer of the interface.
- **Reason:** interface timers on macOS stand still while the computer sleeps. An hour that began before the lid was closed would end hours late, and the computer would stay awake with nobody asking for it.
- **Battery:** a running session follows the battery by itself, so the stop also works with the sound, brightness and battery module off. Nothing is followed while it is off.
- **Own time:** one end with two controls, how long and until when, instead of two modes or a text field. Both are always visible, nothing has to be typed, and the panel keeps its height.
- **Look:** the mark is a cup and not a dot, because a small orange dot at the top of a Mac means that the microphone is in use.
- **Camera cutout:** the resting island is exactly as large as the cutout, so a mark on it would be under the camera, although screenshots show it. While the mark is shown, the island is 30 points wider on each side and covers that much of the menu bar.

## 2026-12-26: Readings have a page, and orange there is rare

- **Decision:** processor, memory, disk, network and temperatures are on a page of their own. The row at the top keeps battery, processor and memory, and a press on it opens the page. The two scales, memory and disk, follow the choice between divisions and a line. Circles stay on the AI pages, here they are divisions.
- **Reason:** the row answers "is it busy", the page answers "with what".
- **Memory is orange only at the highest pressure** the system reports. The level below is common: on the 8 GB test Mac it came and went while programs were compiled, so it is only a word. Windows has one signal, sent when a few dozen megabytes are left, so there it counts as the highest.
- **A disk is orange below 10% and below 25 GB free,** both together. A tenth of a 4 TB disk is plenty, and 20 GB on a 64 GB disk is normal. 25 GB is our estimate of what a large system update and swap files need.
- **A temperature is orange from 95 °C.** Processors slow themselves down at about 100 °C. The same limit is used for the graphics.
- **Cost:** the page samples everything every 2 seconds while it is in front, see [performance](performance.md#system-page). On other pages only the processor and the memory are read. The graphs are gone when the panel closes.

## 2026-12-26: Packages are plain zip files, built by one command

- **Decision:** `cargo xtask package` builds what people download, on a developer's computer and on GitHub alike. Zip files without an installer: one for Apple silicon, one for Intel, one for Windows.
- **Reason:** one command can be tried without a push. Two macOS files instead of a universal one keep the download at half the size, and their builds run side by side.
- **macOS:** signed ad hoc, so an update may lose granted permissions until there is a stable certificate. The bundle identifier `io.github.remdee13.nimbtray` must not change, because macOS ties permissions to it.
- **Windows:** the C runtime is linked into the program, because Windows does not include it.
- **GitHub:** the workflows use Xcode 27, like development. An older SDK can change how macOS draws the glass. A version tag creates only a draft, a person publishes it.

## 2026-12-26: Our own list of licences instead of a new tool

- **Decision:** `cargo xtask third-party` writes `THIRD-PARTY.md` from `cargo tree` and the licence files of the crates, and refuses a licence that is not in its list.
- **Reason:** the list shows only what is compiled into the programs, and it needs no new dependency.
- **Cost:** licence texts that a crate leaves out are kept in `xtask/notices` by hand. Known vulnerabilities are not covered.

## 2026-12-26: The user picks how a limit is drawn

- **Decision:** three gauges in the settings: divisions (default), a line, circles. The choice covers the AI page and the short view on the home page.
- **Reason:** a limit is read many times a day, and people read a scale and a circle differently.
- **Cost:** every layout check of these two pages runs for all three. Circles have no pace mark, only the warning colour and the time.

## 2026-12-26: Light instead of colour

- **Decision:** the panel is smoked glass without a tint. What is on, chosen or left is lit: near white in the dark themes, near black in the light ones. Orange is the only colour, for work that runs now and for a limit that runs out early. No cards around content, no badges and no colour per AI service. This replaces the coral, mint and periwinkle of the first version.
- **Reason:** tinted cards and pastel colours looked like any generated dashboard, and three colours without a meaning competed with the one that has it.

## 2026-12-26: The panel opens by a press and closes by a press outside

- **Decision:** a press on the island is the default, hover is an option. The panel then stays until a press outside, a second press or `Esc`. While it is open, macOS tells us about presses in other applications.
- **Reason:** a panel that closes by itself is hard to read or scroll. The system asks for no permission, because only presses are watched and never keys.
- **Cost:** two event monitors while the panel is open, none while it is closed.

## 2026-12-26: AI usage is counted from local logs

- **Decision:** amounts, models, projects and activity come from the logs of Claude Code and Codex. This replaces the earlier rule against price estimates. The page says "at API prices", and a model without a known price has no amount.
- **Reason:** the limits say how much is left, and people also want to know where it went. The logs are already on the computer, so no sign-in and no network are needed.
- **Rules:** a thread with a low priority works only while the page is in front. Every byte is read once, and only sums are kept.
- **Cost:** the first count reads gigabytes, see [performance](performance.md#counting-ai-usage). The price table has to be updated by hand when prices or models change.

## 2026-12-26: AI limits are on by default and ask only an open panel

- **Decision:** the module is on, each service has its own switch. Tools start only while the panel is open, one after another. The page shows numbers and a few words, without explanations.
- **Reason:** it is the most wanted feature and keeps nothing private. A closed panel stays free of timers and helpers.
- **Cost:** the first opening after five minutes shows the old values for up to about 6 seconds, longer with Claude.

## 2026-12-26: Clipboard, shelf and notes storage

- **Decision:** history in SQLite, compiled into the program. Shelf and notes are plain files. The pages are tabs at the top of the panel.
- **Reason:** history needs search and limits without loading everything. Notes stay readable without NimbTray.
- **Cost:** a build needs a C compiler.

## 2026-12-26: The panel takes the keyboard only for text fields

- **Decision:** typing in the panel does not activate NimbTray. The user's application stays in front, and gets the keyboard back when the field is left.

## 2026-12-26: One press for a system permission

- **Decision:** the button makes the system ask, then opens the right page of the system settings. The user confirms there.
- **Reason:** an application appears in that list only after it has asked once.

## 2026-12-26: AI limits come from each service's own tool

- **Context:** plan limits for Claude, ChatGPT and Gemini are the most wanted feature.
- **Decision:** start the tool the user has already signed in to, read its answer and stop it. No credentials, no private web addresses, no scraping. Files saved by the Claude desktop app and by Codex are only fallbacks and are shown with their age.
- **Reason:** the documented tools gave exact values in trials for ChatGPT and Gemini. Reusing sign-in tokens would break Anthropic's rules and put accounts at risk.
- **Cost:** the user needs Claude Code, Codex or Antigravity CLI installed and signed in. Limits of the ordinary chat apps are not available this way.
- **Checked:** on 2026-12-26 the cards showed the same numbers as Claude Code, Codex and Antigravity on real accounts.

## 2026-12-26: Limits and keep awake move to 0.1, readings and speed test follow

- **Decision:** order of work is AI limits, keep awake, readings, speed test, then the rest. Scope is in the [functional specification](functional-spec.md).
- **Reason:** these are used every day, and the system layer for keep awake already exists.
- **Kept out of 1.0:** input remapping, app maintenance, fan control, media conversion.

## 2026-12-26: Speed test uses the system tool on macOS

- **Decision:** `networkQuality`, started only by the user, with a warning about data use.
- **Reason:** no new dependency and no server of our own. One trial moved about 830 MB in 12 s, so it can never run on a schedule.
- **Open:** provider for Windows and Linux.

## 2026-12-26: Themes and options live in a settings window

- **Decision:** the panel shows only everyday controls and one settings button. Theme, panel style, language, opening by hover or click, and modules are in a separate window.
- **Reason:** themes change rarely and took space from controls that are used every day. The window is dropped when closed, so it costs no memory.

## 2026-12-26: Translations built into Slint instead of Fluent

- **Decision:** gettext files compiled in by Slint. `lang/xx` is a test language with 40% longer texts for the layout matrix.
- **Reason:** Slint already supports this, so one dependency less and no strings passed by hand.

## 2026-12-26: Own macOS host for Slint

- **Decision:** our own Slint platform on macOS: a non-activating AppKit panel, system glass behind it and the software renderer drawing into a layer.
- **Reason:** glass, focus and window level need full control. The event loop sleeps until the system or a timer wakes it.
- **Cost:** text input methods and accessibility for this host are our work and are not done yet.

## 2026-12-26: Behaviour may be studied, code may not

- **Decision:** public descriptions, websites and screenshots of similar tools may inform which features we offer. Nobody working on NimbTray reads or translates their source code, or copies their texts, icons and pictures.
- **Reason:** the code, look and wording stay our own, whatever the licence of the other tool.

## 2026-12-26: Release macOS builds without an Apple Developer account

- **Context:** the $99 yearly membership is not planned now.
- **Decision:** publish without notarization. Sign with one stable self-signed certificate instead of ad-hoc signing, **if** M0 confirms this keeps permissions across updates.
- **Known:** ad-hoc signatures give macOS no stable identity, so granted permissions can be lost after an update.
- **Cost:** users must allow the first launch by hand. The official Homebrew cask repository requires passing Gatekeeper, so we use our own tap.

## 2026-12-26: macOS and Windows first, Linux in 0.5

- **Context:** no Windows machine is available. An external tester can try builds.
- **Decision:** develop both together and label Windows as beta until the [checklist](testing.md) passes on real hardware. Linux compiles in CI from the start.

## 2026-12-26: Slint with a software renderer

- **Context:** the top requirement is the lowest possible background load.
- **Decision:** Slint 1.19+, software renderer, native window layer. M0 must confirm it against the budgets.
- **Alternatives:** see [stack.md](stack.md#why-this-ui). Fallback order is in the [roadmap](roadmap.md#if-m0-misses-the-budgets).

## 2026-12-26: Three shell styles

- **Decision:** Island by default, Hidden and Wide as options, sharing the same pages.
- **Cost:** three times the layout checks, so the screenshot matrix is required from 0.1.

## 2026-12-26: GPL-3.0-or-later, original code only

- **Decision:** GPL-3.0-or-later instead of the MIT licence chosen at the start. All code is still written from scratch, using platform documentation and libraries.
- **Reason:** improvements to NimbTray stay open. It also lets us use Slint under its GPL-3.0 option, without the conditions of its royalty-free licence.
- **Cost:** the code cannot be used in closed-source products, and app stores with extra usage terms may not accept the app.

## 2026-12-26: English for the repository

- **Decision:** README, docs, code and commits in English. The app ships in English and Russian.
