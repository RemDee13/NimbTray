//! Uses a finished program on Windows as a person would: presses, types, and looks at which windows
//! are there. It takes the mouse and the keyboard for some minutes.
//!
//! `cargo run -p nimb-shell --example windows_trial -- nimbtray.exe FOLDER` leaves pictures of the
//! screen in the folder, and fails if something did not go as it should.

#[cfg(windows)]
fn main() {
    let mut arguments = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    let (Some(program), Some(folder)) = (arguments.next(), arguments.next()) else {
        eprintln!("windows_trial PROGRAM FOLDER");
        std::process::exit(2);
    };
    let failed = trial::run(&program, &folder).expect("the trial can begin");
    if failed > 0 {
        eprintln!("{failed} did not go as they should");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("only for Windows");
}

#[cfg(windows)]
mod trial {
    use std::{
        fs, io,
        path::Path,
        process::{Child, Command, ExitStatus},
        thread::sleep,
        time::{Duration, Instant},
    };

    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, RECT},
            Graphics::Gdi::{
                BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
                CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits,
                ReleaseDC, SRCCOPY, SelectObject,
            },
            UI::{
                Input::KeyboardAndMouse::{
                    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
                    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN,
                    MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_1, VK_A, VK_B,
                    VK_CONTROL, VK_E, VK_ESCAPE, VK_K, VK_LEFT, VK_LWIN, VK_MENU, VK_OEM_PERIOD,
                    VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_W, VK_Z,
                },
                WindowsAndMessaging::{
                    EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
                    GetWindowThreadProcessId, IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
                    SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetCursorPos,
                    SystemParametersInfoW,
                },
            },
        },
        core::BOOL,
    };

    type Point = (i32, i32);

    fn wait(millis: u64) {
        sleep(Duration::from_millis(millis));
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Seen {
        window: HWND,
        place: RECT,
    }

    impl Seen {
        fn width(&self) -> i32 {
            self.place.right - self.place.left
        }

        fn height(&self) -> i32 {
            self.place.bottom - self.place.top
        }

        fn at(&self, right: i32, down: i32) -> Point {
            (self.place.left + right, self.place.top + down)
        }

        fn middle(&self) -> Point {
            self.at(self.width() / 2, self.height() / 2)
        }
    }

    /// The windows of this process that can be seen.
    fn windows_of(process: u32) -> Vec<Seen> {
        struct Search {
            process: u32,
            found: Vec<Seen>,
        }
        unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
            // SAFETY: the caller passes a `Search` that lives longer than the call.
            let search = unsafe { &mut *(search.0 as *mut Search) };
            let (mut process, mut place) = (0, RECT::default());
            // SAFETY: the system passes a window, and the results are written to local variables.
            let is_seen = unsafe {
                GetWindowThreadProcessId(window, Some(&raw mut process));
                IsWindowVisible(window).as_bool() && GetWindowRect(window, &raw mut place).is_ok()
            };
            // The library for windows has a small one of its own that nobody sees.
            let is_ours = process == search.process && place.right > place.left + 16;
            if is_seen && is_ours {
                search.found.push(Seen { window, place });
            }
            true.into()
        }
        let mut search = Search { process, found: Vec::new() };
        // SAFETY: the function above fits, and what it gets lives until the end of the call.
        let _ = unsafe { EnumWindows(Some(look), LPARAM((&raw mut search) as isize)) };
        search.found
    }

    /// What the task bar leaves free.
    fn room() -> RECT {
        let mut room = RECT::default();
        let (to, flags) = (&raw mut room, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        // SAFETY: the result has the kind that this question needs.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(to.cast()), flags) }
            .expect("the display has room for windows");
        room
    }

    fn send(input: INPUT) {
        // SAFETY: the structure is complete and tells its size.
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    }

    fn button(flags: MOUSE_EVENT_FLAGS) {
        let mi = MOUSEINPUT { dwFlags: flags, ..MOUSEINPUT::default() };
        send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
    }

    fn move_to((x, y): Point) {
        // SAFETY: there are no conditions.
        let _ = unsafe { SetCursorPos(x, y) };
    }

    fn press(place: Point) {
        move_to(place);
        wait(60);
        button(MOUSEEVENTF_LEFTDOWN);
        wait(50);
        button(MOUSEEVENTF_LEFTUP);
    }

    fn key(key: VIRTUAL_KEY, unit: u16, flags: KEYBD_EVENT_FLAGS) {
        let ki = KEYBDINPUT { wVk: key, wScan: unit, dwFlags: flags, ..KEYBDINPUT::default() };
        send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
        wait(15);
    }

    fn keys(keys: &[VIRTUAL_KEY]) {
        keys.iter().for_each(|it| key(*it, 0, KEYBD_EVENT_FLAGS(0)));
        // Nobody lets go of a shortcut at once.
        wait(if keys.len() > 1 { 150 } else { 0 });
        keys.iter().rev().for_each(|it| key(*it, 0, KEYEVENTF_KEYUP));
    }

    fn type_text(text: &str) {
        for unit in text.encode_utf16() {
            key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE);
            key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
    }

    /// Shortcuts for the windows that have none at first, and the search may look for files.
    const SETTINGS: &str = r#"version = 1
language = "LANGUAGE"
[wheel]
shortcut = "ctrl+alt+W"
[picker]
shortcut = "ctrl+alt+E"
[presenting]
shortcut = "ctrl+alt+K"
[search.files]
choice = "on"
asked = true
[layouts.keys]
left-half = "ctrl+alt+shift+Left"
right-half = "ctrl+alt+shift+Right"
top-left = "ctrl+alt+shift+1"
full = "ctrl+alt+shift+Return"
before = "ctrl+alt+shift+Z"
"#;

    const PAGES: [&str; 14] = [
        "home",
        "limits",
        "system",
        "timer",
        "clipboard",
        "shelf",
        "notes",
        "calendar",
        "calculator",
        "world",
        "sound",
        "load",
        "speed",
        "windows",
    ];

    const SETTINGS_PAGES: [&str; 30] = [
        "general",
        "appearance",
        "panel",
        "quick",
        "capsule",
        "bar",
        "notices",
        "search",
        "files",
        "translation",
        "shortcuts",
        "permissions",
        "awake",
        "sound",
        "music",
        "system",
        "windows",
        "cleaning",
        "presenting",
        "limits",
        "timer",
        "wheel",
        "emoji",
        "clipboard",
        "shelf",
        "notes",
        "world",
        "calendar",
        "calculator",
        "about",
    ];

    struct Trial<'a> {
        path: &'a Path,
        folder: &'a Path,
        program: Option<Child>,
        display: Point,
        failed: usize,
        pictures: usize,
    }

    impl Drop for Trial<'_> {
        fn drop(&mut self) {
            self.stop();
        }
    }

    pub fn run(path: &Path, folder: &Path) -> io::Result<usize> {
        // SAFETY: there are no conditions.
        let display = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        println!("display {display:?}");
        let mut trial = Trial { path, folder, program: None, display, failed: 0, pictures: 0 };
        trial.start("english", &[])?;
        if trial.begin() {
            trial.panel();
            trial.go_on()?;
            trial.search();
            trial.go_on()?;
            trial.others();
            trial.go_on()?;
            trial.layouts()?;
        }
        trial.look_around()?;
        Ok(trial.failed)
    }

    impl Trial<'_> {
        fn start(&mut self, language: &str, arguments: &[&str]) -> io::Result<()> {
            self.stop();
            let data = self.folder.join("data").join(language);
            fs::create_dir_all(&data)?;
            fs::write(data.join("settings.toml"), SETTINGS.replace("LANGUAGE", language))?;
            let mut program = Command::new(self.path);
            program.arg("--allow-multiple").arg("--data-dir").arg(&data).args(arguments);
            self.program = Some(program.spawn()?);
            Ok(())
        }

        /// The status of a program that has ended by itself, which it never should.
        fn ended(&mut self) -> Option<ExitStatus> {
            self.program.as_mut()?.try_wait().ok()?
        }

        /// The next part can be right although the program did not get through the one before.
        fn go_on(&mut self) -> io::Result<()> {
            if self.ended().is_some() {
                self.start("english", &[])?;
                self.begin();
            }
            Ok(())
        }

        fn stop(&mut self) {
            if let Some(mut program) = self.program.take() {
                // It may have ended by itself.
                let _ = program.kill();
                let _ = program.wait();
            }
        }

        fn begin(&mut self) -> bool {
            let begun = Instant::now();
            let island = loop {
                let found = self.windows().into_iter().find(|seen| seen.place.top < 60);
                if found.is_some() || begun.elapsed() > Duration::from_secs(40) {
                    break found;
                }
                wait(200);
            };
            // Everything else begins a moment after the first window.
            wait(4000);
            self.picture("start");
            self.check("the island is there", island.is_some())
        }

        fn windows(&self) -> Vec<Seen> {
            self.program.as_ref().map_or_else(Vec::new, |program| windows_of(program.id()))
        }

        /// The small window at the upper edge. It changes its size with what it shows.
        fn island(&self) -> Option<Seen> {
            self.windows().into_iter().min_by_key(|seen| seen.place.top)
        }

        /// The window below the island.
        fn open(&self) -> Option<Seen> {
            let island = self.island()?;
            let windows = self.windows().into_iter();
            windows.filter(|seen| seen.window != island.window).max_by_key(Seen::height)
        }

        fn check(&mut self, what: &str, is_right: bool) -> bool {
            // SAFETY: there are no conditions.
            let front = unsafe { GetForegroundWindow() };
            let windows: Vec<_> =
                self.windows().iter().map(|seen| (seen.window, seen.place)).collect();
            println!("{} {what}", if is_right { "ok    " } else { "FAILED" });
            println!("         in front {front:?}, windows {windows:?}");
            if let Some(status) = self.ended() {
                println!("         the program has ended, {status}");
            }
            self.failed += usize::from(!is_right);
            is_right
        }

        fn press_island(&self, hover: u64) {
            if let Some(island) = self.island() {
                move_to(island.at(island.width() / 2, 10));
                wait(hover);
                press(island.at(island.width() / 2, 10));
            }
        }

        fn press_outside(&self) {
            press((self.display.0 / 8, self.display.1 * 3 / 4));
            wait(1200);
        }

        fn panel(&mut self) {
            for (round, hover) in [(1, 60), (2, 900)] {
                self.press_island(hover);
                wait(900);
                self.picture("panel");
                let open = self.open();
                if self.check(
                    &format!("{round}: a press on the island opens the panel"),
                    open.is_some(),
                ) && let Some(panel) = open
                {
                    // The empty edges, so that nothing else happens.
                    let (right, low) = (panel.width() - 14, panel.height() - 8);
                    for place in [(14, low), (right, low), (14, low / 2), (right, low / 2)] {
                        press(panel.at(place.0, place.1));
                        wait(700);
                        let stays = self.open().is_some();
                        self.check(&format!("{round}: it stays after a press at {place:?}"), stays);
                    }
                }
                self.press_outside();
                let away = self.open().is_none();
                self.check(&format!("{round}: a press outside closes it"), away);
            }

            self.press_island(60);
            wait(70);
            self.press_island(0);
            wait(1200);
            let stays = self.open().is_some();
            self.check("a double press opens it too", stays);
            self.press_island(60);
            wait(1200);
            let away = self.open().is_none();
            self.check("the next press closes it", away);

            // As fast as a person can.
            self.press_island(60);
            wait(250);
            if let Some(panel) = self.open() {
                press(panel.at(14, panel.height() - 8));
            }
            wait(1200);
            let stays = self.open().is_some();
            self.check("it stays after a quick press into it", stays);
            self.press_outside();
            let away = self.open().is_none();
            self.check("a press outside closes it again", away);
        }

        fn search(&mut self) {
            keys(&[VK_CONTROL, VK_MENU, VK_SPACE]);
            wait(1500);
            self.picture("search");
            let open = self.open();
            let is_line = |seen: &Seen| seen.width() > 600 && (50..80).contains(&seen.height());
            self.check("the search is one line", open.as_ref().is_some_and(is_line));
            type_text("note");
            wait(3000);
            self.picture("search");
            let open = self.open();
            let has_rows = |seen: &Seen| seen.width() > 600 && seen.height() > 120;
            self.check("it grows with what it finds", open.as_ref().is_some_and(has_rows));
            if let Some(search) = open {
                press((search.middle().0, search.place.top + 28));
                wait(700);
                let stays = self.open().is_some();
                self.check("it stays after a press into it", stays);
            }
            type_text("zzzzqq");
            wait(1500);
            self.picture("search");
            self.ask("trial");
            self.ask("120 usd in eur");
            keys(&[VK_ESCAPE]);
            wait(400);
            keys(&[VK_ESCAPE]);
            wait(900);
            let away = self.open().is_none();
            self.check("Escape closes it", away);
        }

        fn ask(&mut self, question: &str) {
            keys(&[VK_CONTROL, VK_A]);
            type_text(question);
            wait(3000);
            self.picture("search");
        }

        fn others(&mut self) {
            move_to((self.display.0 / 2, self.display.1 / 2));
            keys(&[VK_CONTROL, VK_MENU, VK_W]);
            wait(1500);
            self.picture("wheel");
            let open = self.open().is_some();
            self.check("the shortcut opens the wheel", open);
            keys(&[VK_ESCAPE]);
            wait(900);
            let away = self.open().is_none();
            self.check("Escape closes the wheel", away);

            // The window for emoji belongs to the system, which loses the first press on a new
            // machine. Its own keys come before ours, and show what there is to see here.
            let own: &[VIRTUAL_KEY] = &[VK_LWIN, VK_OEM_PERIOD];
            let ours: &[VIRTUAL_KEY] = &[VK_CONTROL, VK_MENU, VK_E];
            keys(own);
            wait(5000);
            keys(&[VK_ESCAPE]);
            wait(1500);
            for (name, shortcut) in [("the system", own), ("the program", ours)] {
                let before = self.picture("no-emoji");
                keys(shortcut);
                wait(5000);
                let after = self.picture("emoji");
                let changed = before.chunks(4).zip(after.chunks(4)).filter(|(a, b)| a != b).count();
                let share = changed * 400 / before.len();
                let text = format!("the shortcut of {name} opens the emoji, {share}% are new");
                self.check(&text, share >= 5);
                keys(&[VK_ESCAPE]);
                wait(1500);
            }

            keys(&[VK_CONTROL, VK_MENU, VK_K]);
            wait(1200);
            keys(&[VK_CONTROL, VK_B]);
            press((self.display.0 / 3, self.display.1 / 2));
            wait(150);
            self.picture("presenter");
            keys(&[VK_CONTROL, VK_MENU, VK_K]);
            wait(2500);
            self.picture("presenter-off");
            let lives = self.ended().is_none();
            self.check("the program got through all of it", lives);
        }

        /// Moves the window of an editor, by shortcuts and then from the panel.
        fn layouts(&mut self) -> io::Result<()> {
            let text = self.folder.join("layouts.txt");
            fs::write(&text, "A window for the trial")?;
            let mut editor = Command::new("notepad.exe").arg(&text).spawn()?;
            wait(4000);
            let begin = windows_of(editor.id()).into_iter().max_by_key(Seen::width);
            if self.check("the editor has a window", begin.is_some())
                && let Some(begin) = begin
            {
                self.places(&begin, editor.id())?;
            }
            // It may have ended by itself.
            let _ = editor.kill();
            editor.wait().map(drop)
        }

        fn places(&mut self, begin: &Seen, editor: u32) -> io::Result<()> {
            let room = room();
            let (wide, high) = (room.right - room.left, room.bottom - room.top);
            // In twelfths of the room: from the left, from above, the width and the height.
            let part = |[x, y, width, height]: [i32; 4]| {
                let (left, top) = (room.left + wide * x / 12, room.top + high * y / 12);
                let (right, bottom) = (left + wide * width / 12, top + high * height / 12);
                RECT { left, top, right, bottom }
            };
            // The borders that nobody sees are 7 wide.
            let is_near = |is: RECT, wanted: RECT| {
                let sides = [
                    (is.left, wanted.left),
                    (is.top, wanted.top),
                    (is.right, wanted.right),
                    (is.bottom, wanted.bottom),
                ];
                sides.iter().all(|(is, wanted)| (is - wanted).abs() <= 10)
            };
            let now = || windows_of(editor).into_iter().find(|seen| seen.window == begin.window);
            let steps = [
                ("the left half", VK_LEFT, part([0, 0, 6, 12])),
                ("again, two thirds", VK_LEFT, part([0, 0, 8, 12])),
                ("again, one third", VK_LEFT, part([0, 0, 4, 12])),
                ("the right half", VK_RIGHT, part([6, 0, 6, 12])),
                ("the upper left quarter", VK_1, part([0, 0, 6, 6])),
                ("the whole screen", VK_RETURN, part([0, 0, 12, 12])),
                ("as before", VK_Z, begin.place),
            ];
            for (name, last, wanted) in steps {
                keys(&[VK_CONTROL, VK_MENU, VK_SHIFT, last]);
                wait(1200);
                self.picture("place");
                let is = now().map(|seen| seen.place);
                let text = format!("{name}: wanted {wanted:?}, is {is:?}");
                self.check(&text, is.is_some_and(|is| is_near(is, wanted)));
            }
            // The search has the keyboard then, and still means the window behind it.
            keys(&[VK_CONTROL, VK_MENU, VK_SPACE]);
            wait(1500);
            self.ask("right two thirds");
            keys(&[VK_RETURN]);
            wait(1500);
            self.picture("place");
            let is = now().map(|seen| seen.place);
            let moved = is.is_some_and(|is| is_near(is, part([4, 0, 8, 12])));
            self.check(&format!("a place from the search moves the editor, is {is:?}"), moved);

            self.start("russian", &["--open", "--page", "windows"])?;
            wait(6000);
            self.picture("places");
            let open = self.open();
            self.check("the page with the places opens", open.is_some());
            if let Some(panel) = open {
                // The first picture of the page.
                press(panel.at(80, 150));
                wait(1500);
                self.picture("places");
                let is = now().map(|seen| seen.place);
                let moved = is.is_some_and(|is| is_near(is, part([0, 0, 6, 12])));
                self.check(&format!("a press on the page moves the editor, is {is:?}"), moved);
                let stays = self.open().is_some();
                self.check("the panel stays open for another place", stays);
            }
            Ok(())
        }

        /// Pictures of everything, in the longer language.
        fn look_around(&mut self) -> io::Result<()> {
            move_to((self.display.0 / 8, self.display.1 - 90));
            let pages = PAGES.map(|page| (vec!["--open", "--page", page], page));
            let settings = SETTINGS_PAGES.map(|page| (vec!["--settings", page], page));
            for (arguments, page) in pages.into_iter().chain(settings) {
                self.start("russian", &arguments)?;
                let begun = Instant::now();
                while self.open().is_none() && begun.elapsed() < Duration::from_secs(15) {
                    wait(100);
                }
                wait(2500);
                self.picture(&format!("{}-{page}", arguments[0].trim_start_matches('-')));
                let open = self.open().is_some();
                self.check(&format!("{arguments:?} opens a window"), open);
            }
            self.stop();
            Ok(())
        }

        /// The whole screen, as a file that needs no library.
        fn picture(&mut self, name: &str) -> Vec<u8> {
            let (width, height) = self.display;
            let mut points = vec![0_u8; width as usize * height as usize * 4];
            let header = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: height,
                biPlanes: 1,
                biBitCount: 32,
                ..BITMAPINFOHEADER::default()
            };
            let mut info = BITMAPINFO { bmiHeader: header, ..BITMAPINFO::default() };
            // SAFETY: every object is made here and given back here, and there is room for all rows
            // with four bytes per pixel, as the structure says.
            unsafe {
                let screen = GetDC(None);
                let copy = CreateCompatibleDC(Some(screen));
                let bitmap = CreateCompatibleBitmap(screen, width, height);
                let before = SelectObject(copy, bitmap.into());
                let _ = BitBlt(copy, 0, 0, width, height, Some(screen), 0, 0, SRCCOPY | CAPTUREBLT);
                SelectObject(copy, before);
                let to = Some(points.as_mut_ptr().cast());
                GetDIBits(copy, bitmap, 0, height as u32, to, &raw mut info, DIB_RGB_COLORS);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(copy);
                ReleaseDC(None, screen);
            }
            self.pictures += 1;
            let mut file = b"BM".to_vec();
            file.extend((54 + points.len() as u32).to_le_bytes());
            file.extend([0; 4]);
            file.extend(54_u32.to_le_bytes());
            file.extend(40_u32.to_le_bytes());
            file.extend(width.to_le_bytes());
            file.extend(height.to_le_bytes());
            file.extend(1_u16.to_le_bytes());
            file.extend(32_u16.to_le_bytes());
            file.extend([0; 24]);
            file.extend(&points);
            let path = self.folder.join(format!("{:02}-{name}.bmp", self.pictures));
            if let Err(error) = fs::write(path, file) {
                eprintln!("cannot keep the picture: {error}");
            }
            points
        }
    }
}
