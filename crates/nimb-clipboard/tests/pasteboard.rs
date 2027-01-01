//! Checks the watcher and pasting against a real macOS pasteboard.
//!
//! Uses a private named pasteboard, so the user's clipboard is neither read nor changed. Like all
//! checks with real system calls it runs only on request:
//!
//! ```text
//! cargo test -p nimb-clipboard --test pasteboard -- --ignored
//! ```

fn main() {
    let requested = std::env::args().any(|arg| arg == "--ignored" || arg == "--include-ignored");
    if !requested {
        println!("skipped: needs a real pasteboard, run with -- --ignored");
        return;
    }
    #[cfg(target_os = "macos")]
    macos::run();
    #[cfg(not(target_os = "macos"))]
    println!("skipped: macOS only");
}

#[cfg(target_os = "macos")]
#[allow(clippy::unwrap_used)]
mod macos {
    use nimb_clipboard::{
        Board, Content, Error, Kind, Rich, RichKind, SourceApp, Text,
        paste::{self, Taken},
        privacy::ExcludedApps,
        watcher::{Event, Options, Watcher},
    };
    use objc2::{
        rc::{Retained, autoreleasepool},
        runtime::ProtocolObject,
    };
    use objc2_app_kit::{
        NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardWriting,
        NSRunningApplication, NSWorkspace, NSWorkspaceApplicationKey,
        NSWorkspaceDidActivateApplicationNotification,
    };
    use objc2_foundation::{NSArray, NSData, NSDate, NSDictionary, NSRunLoop, NSString};
    use std::{
        path::Path,
        sync::mpsc::{Receiver, channel},
        time::{Duration, Instant},
    };

    const TEXT: &str = "public.utf8-plain-text";
    // Two apps that always run.
    const FINDER: &str = "com.apple.finder";
    const DOCK: &str = "com.apple.dock";
    /// Longest regular pause between checks plus the settle time, with room for a busy machine.
    const PATIENCE: Duration = Duration::from_millis(4000);
    /// Time for a check that was started by hand to finish.
    const QUIET: Duration = Duration::from_millis(400);

    struct Setup {
        board: Board,
        pasteboard: Retained<NSPasteboard>,
        events: Receiver<Event>,
        watcher: Option<Watcher>,
    }

    pub fn run() {
        let name = format!("nimb-clipboard-test-{}", std::process::id());
        let pasteboard = NSPasteboard::pasteboardWithName(&NSString::from_str(&name));
        write(&pasteboard, &[&[(TEXT, b"from before the start")]]);

        let board = Board::Private(name);
        let mut setup = Setup { board, pasteboard, events: channel().1, watcher: None };
        setup.restart(setup.options());

        for (name, check) in [
            ("ignores contents from before the start", ignores_old as fn(&mut Setup)),
            ("reports text with formatting and source", reports_text),
            ("credits the app that was in front", credits_app_in_front),
            ("ignores private entries", ignores_private),
            ("ignores excluded apps and oversized contents", ignores_excluded_and_large),
            ("reports files", reports_files),
            ("reports PNG and TIFF images", reports_images),
            ("leaves images out if they are not wanted", leaves_images_out),
            ("leaves files out if they are not wanted", leaves_files_out),
            ("begins with the next copy", begins_with_the_next_copy),
            ("notices contents that arrive late", notices_late_contents),
            ("does not report own writes", ignores_own_writes),
            ("writes every kind", writes_every_kind),
            ("gives back what was there before", gives_back),
            ("is read once when the user asks for it", is_taken),
            ("works only on the main thread", needs_main_thread),
            ("reports nothing after drop", stops_on_drop),
        ] {
            check(&mut setup);
            println!("ok: {name}");
        }
        setup.pasteboard.clearContents();
    }

    fn is_taken(setup: &mut Setup) {
        let board = setup.board.clone();
        let taken = || paste::take(&board).unwrap();
        // Our own copies count here, and the watcher does not hear about it.
        paste::put(&board, &Content::text("from the history")).unwrap();
        assert!(taken() == Taken::Content(Content::text("from the history")));
        let mark = "org.nspasteboard.ConcealedType";
        write(&setup.pasteboard, &[&[(TEXT, b"a password"), (mark, b"")]]);
        assert!(taken() == Taken::Refused);
        setup.pasteboard.clearContents();
        assert!(taken() == Taken::Nothing);
        setup.expect_nothing();
    }

    fn ignores_old(setup: &mut Setup) {
        setup.expect_nothing();
    }

    fn reports_text(setup: &mut Setup) {
        let item: &[(&str, &[u8])] = &[
            (TEXT, "привет".as_bytes()),
            ("public.html", b"<b>x</b>"),
            ("org.nspasteboard.source", b"com.example.editor"),
        ];
        write(&setup.pasteboard, &[item]);
        let rich = vec![Rich { kind: RichKind::Html, data: b"<b>x</b>".to_vec() }];
        let (content, source) = setup.next();
        assert!(content == Content::Text(Text { plain: "привет".into(), rich }));
        assert!(source == Some(SourceApp { id: "com.example.editor".into() }));
        setup.expect_nothing();
    }

    fn credits_app_in_front(setup: &mut Setup) {
        // The user copies in one app and switches to another before the next regular check.
        switch_to(FINDER);
        write(&setup.pasteboard, &[&[(TEXT, b"copied in Finder")]]);
        switch_to(DOCK);
        assert!(setup.next().1 == Some(SourceApp { id: FINDER.into() }));
        write(&setup.pasteboard, &[&[(TEXT, b"copied in Dock")]]);
        assert!(setup.next().1 == Some(SourceApp { id: DOCK.into() }));
    }

    fn ignores_private(setup: &mut Setup) {
        for mark in ["ConcealedType", "TransientType", "AutoGeneratedType"] {
            let mark = format!("org.nspasteboard.{mark}");
            write(&setup.pasteboard, &[&[(TEXT, b"hidden"), (&mark, b"")]]);
            setup.expect_nothing();
            // The mark may sit on any item.
            write(&setup.pasteboard, &[&[(TEXT, b"hidden")], &[(TEXT, b"x"), (&mark, b"1")]]);
            setup.expect_nothing();
        }
        // The mark may also come a moment later than the text.
        write(&setup.pasteboard, &[&[(TEXT, b"hidden")]]);
        pump(Duration::from_millis(20));
        let mark = NSString::from_str("org.nspasteboard.ConcealedType");
        // SAFETY: There is no owner object that would have to answer calls.
        unsafe { setup.pasteboard.addTypes_owner(&NSArray::from_retained_slice(&[mark]), None) };
        setup.expect_nothing();
    }

    fn ignores_excluded_and_large(setup: &mut Setup) {
        let source = ("org.nspasteboard.source", b"com.example.Vault".as_slice());
        write(&setup.pasteboard, &[&[(TEXT, b"hidden"), source]]);
        setup.expect_nothing();
        write(&setup.pasteboard, &[&[(TEXT, &b"x".repeat(1_000_001))]]);
        setup.expect_nothing();
    }

    fn reports_files(setup: &mut Setup) {
        let first = b"file:///tmp/%D0%BE%D1%82%D1%87%D1%91%D1%82%201.txt".as_slice();
        let items: [&[(&str, &[u8])]; 2] = [
            &[("public.file-url", first), (TEXT, "отчёт 1.txt".as_bytes())],
            &[("public.file-url", b"file:///Applications/")],
        ];
        write(&setup.pasteboard, &items);
        let expected = Content::Files(vec!["/tmp/отчёт 1.txt".into(), "/Applications".into()]);
        assert!(setup.next().0 == expected);
    }

    fn reports_images(setup: &mut Setup) {
        let png = include_bytes!("pixel.png");
        write(&setup.pasteboard, &[&[("public.png", png)]]);
        assert!(setup.next().0 == Content::Image(png.to_vec()));

        let bitmap = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(png)).unwrap();
        let tiff = bitmap.TIFFRepresentation().unwrap().to_vec();
        write(&setup.pasteboard, &[&[("public.tiff", &tiff)]]);
        let Content::Image(converted) = setup.next().0 else { panic!("expected an image") };
        assert!(converted.starts_with(b"\x89PNG"));
    }

    fn leaves_images_out(setup: &mut Setup) {
        setup.restart(Options { pictures: false, ..setup.options() });
        write(&setup.pasteboard, &[&[("public.png", include_bytes!("pixel.png"))]]);
        setup.expect_nothing();
        // A text with a picture of it is still a text.
        let both: &[(&str, &[u8])] =
            &[(TEXT, b"cells"), ("public.png", include_bytes!("pixel.png"))];
        write(&setup.pasteboard, &[both]);
        assert!(setup.next().0 == Content::text("cells"));
        setup.restart(setup.options());
    }

    fn leaves_files_out(setup: &mut Setup) {
        setup.restart(Options { files: false, ..setup.options() });
        // Its name lies there as a text as well, and that is no text that somebody has copied.
        let file: &[(&str, &[u8])] =
            &[("public.file-url", b"file:///Applications/"), (TEXT, b"Applications")];
        write(&setup.pasteboard, &[file]);
        setup.expect_nothing();
        write(&setup.pasteboard, &[&[(TEXT, b"words")]]);
        assert!(setup.next().0 == Content::text("words"));
        setup.restart(setup.options());
    }

    fn begins_with_the_next_copy(setup: &mut Setup) {
        write(&setup.pasteboard, &[&[(TEXT, b"copied before")]]);
        setup.restart(setup.options());
        setup.expect_nothing();
    }

    fn notices_late_contents(setup: &mut Setup) {
        setup.pasteboard.clearContents();
        pump(Duration::from_millis(300));
        // Adding to a cleared pasteboard does not change its counter.
        let (text, kind) = (NSString::from_str("late"), NSString::from_str(TEXT));
        assert!(setup.pasteboard.setString_forType(&text, &kind));
        assert!(setup.next().0 == Content::text("late"));
    }

    fn ignores_own_writes(setup: &mut Setup) {
        paste::put(&setup.board, &Content::text("own")).unwrap();
        setup.expect_nothing();
        write(&setup.pasteboard, &[&[(TEXT, b"foreign")]]);
        assert!(setup.next().0 == Content::text("foreign"));
    }

    fn writes_every_kind(setup: &mut Setup) {
        let string = |name: &str| {
            let text = setup.pasteboard.stringForType(&NSString::from_str(name));
            text.map(|text| text.to_string())
        };
        let data = |name: &str| {
            setup.pasteboard.dataForType(&NSString::from_str(name)).map(|data| data.to_vec())
        };

        let rich = vec![
            Rich { kind: RichKind::Html, data: b"<i>a</i>".to_vec() },
            Rich { kind: RichKind::Rtf, data: b"{\\rtf1 a}".to_vec() },
        ];
        let text = Content::Text(Text { plain: "a".into(), rich });
        paste::put(&setup.board, &text).unwrap();
        assert_eq!(string(TEXT).as_deref(), Some("a"));
        assert_eq!(data("public.html").as_deref(), Some(b"<i>a</i>".as_slice()));
        assert_eq!(data("public.rtf").as_deref(), Some(b"{\\rtf1 a}".as_slice()));

        paste::put_plain(&setup.board, &text).unwrap();
        assert_eq!(string(TEXT).as_deref(), Some("a"));
        assert_eq!(data("public.html"), None);

        let png = include_bytes!("pixel.png").to_vec();
        paste::put(&setup.board, &Content::Image(png.clone())).unwrap();
        assert!(data("public.png") == Some(png.clone()));
        assert!(data("public.tiff").is_some(), "macOS converts for apps that only know TIFF");
        let refused = paste::put_plain(&setup.board, &Content::Image(png));
        assert!(matches!(refused, Err(Error::NoPlainText)));

        let files = Content::Files(vec!["/tmp/a b.txt".into(), "/Applications".into()]);
        paste::put(&setup.board, &files).unwrap();
        let items = setup.pasteboard.pasteboardItems().unwrap().to_vec();
        let kind = NSString::from_str("public.file-url");
        let urls: Vec<_> =
            items.iter().map(|item| item.stringForType(&kind).unwrap().to_string()).collect();
        assert!(Path::new("/Applications").is_dir());
        assert_eq!(urls, ["file:///tmp/a%20b.txt", "file:///Applications/"]);
        paste::put_plain(&setup.board, &files).unwrap();
        assert_eq!(string(TEXT).as_deref(), Some("/tmp/a b.txt\n/Applications"));
        setup.expect_nothing();
    }

    fn gives_back(setup: &mut Setup) {
        let string = |setup: &Setup, name: &str| {
            let text = setup.pasteboard.stringForType(&NSString::from_str(name));
            text.map(|text| text.to_string())
        };
        // Also what only the other application understands, on every item.
        let own = "com.example.editor.private";
        let before: [&[(&str, &[u8])]; 2] = [&[(TEXT, b"before"), (own, b"7")], &[(TEXT, b"two")]];
        write(&setup.pasteboard, &before);
        assert_eq!(setup.next().0.kind(), Kind::Text);
        // The system may put the texts of all items together.
        let text = string(setup, TEXT);
        assert!(text.as_deref().is_some_and(|text| text.starts_with("before")));
        let lent = paste::lend(&setup.board, &Content::text("sticker")).unwrap();
        assert_eq!(string(setup, TEXT).as_deref(), Some("sticker"));
        assert!(lent.give_back(&setup.board).unwrap());
        assert_eq!(string(setup, TEXT), text);
        assert_eq!(string(setup, own).as_deref(), Some("7"));
        assert_eq!(setup.pasteboard.pasteboardItems().unwrap().len(), 2);
        setup.expect_nothing();

        // What was copied meanwhile stays.
        let lent = paste::lend(&setup.board, &Content::text("sticker")).unwrap();
        write(&setup.pasteboard, &[&[(TEXT, b"newer")]]);
        assert!(!lent.give_back(&setup.board).unwrap());
        assert!(setup.next().0 == Content::text("newer"));
        setup.pasteboard.clearContents();
        let lent = paste::lend(&setup.board, &Content::text("sticker")).unwrap();
        assert!(!lent.give_back(&setup.board).unwrap(), "there was nothing");
        setup.expect_nothing();

        // A picture of the screen comes from the system, and what was there before comes back.
        write(&setup.pasteboard, &[&[(TEXT, b"before")]]);
        assert!(setup.next().0 == Content::text("before"));
        let (held, count) = (paste::hold(&setup.board), paste::count(&setup.board));
        write(&setup.pasteboard, &[&[(TEXT, b"of the system")]]);
        assert_ne!(paste::count(&setup.board), count);
        assert!(held.give_back(&setup.board).unwrap());
        assert_eq!(string(setup, TEXT).as_deref(), Some("before"));
        setup.expect_nothing();
    }

    fn needs_main_thread(setup: &mut Setup) {
        let board = setup.board.clone();
        let result = std::thread::spawn(move || {
            let write = paste::put(&board, &Content::text("a"));
            let watch = Watcher::start(Options { board, ..Options::default() }, |_| ());
            (write, watch.err())
        });
        let (write, watch) = result.join().unwrap();
        assert!(matches!(write, Err(Error::NotMainThread)));
        assert!(matches!(watch, Some(Error::NotMainThread)));
    }

    fn stops_on_drop(setup: &mut Setup) {
        write(&setup.pasteboard, &[&[(TEXT, b"last")]]);
        assert_eq!(setup.next().0.kind(), Kind::Text);
        // Dropped in the middle of the settle time.
        write(&setup.pasteboard, &[&[(TEXT, b"never seen")]]);
        switch_to(FINDER);
        setup.watcher = None;
        pump(QUIET);
        // The callback owned the only sender, so it is gone as well.
        assert!(matches!(
            setup.events.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
    }

    impl Setup {
        fn options(&self) -> Options {
            Options {
                board: self.board.clone(),
                excluded: ExcludedApps::new(["com.example.vault"]),
                max_bytes: 1_000_000,
                ..Options::default()
            }
        }

        fn restart(&mut self, options: Options) {
            self.watcher = None;
            let (sender, events) = channel();
            let watcher = Watcher::start(options, move |event| sender.send(event).unwrap());
            (self.watcher, self.events) = (Some(watcher.unwrap()), events);
        }

        fn next(&self) -> (Content, Option<SourceApp>) {
            let start = Instant::now();
            while start.elapsed() < PATIENCE {
                pump(Duration::from_millis(20));
                match self.events.try_recv() {
                    Ok(Event::Copied { content, source }) => return (content, source),
                    Ok(Event::AccessNeeded) => panic!("private pasteboards need no permission"),
                    Err(_) => {}
                }
            }
            panic!("no event in time");
        }

        fn expect_nothing(&self) {
            // Starts a check now instead of waiting for the timer.
            switch_to(FINDER);
            pump(QUIET);
            assert!(self.events.try_recv().is_err(), "unexpected event");
        }
    }

    /// Lets the main run loop work, like an app that waits for input.
    fn pump(duration: Duration) {
        let end = Instant::now() + duration;
        while Instant::now() < end {
            autoreleasepool(|_| {
                let step = NSDate::dateWithTimeIntervalSinceNow(0.01);
                NSRunLoop::mainRunLoop().runUntilDate(&step);
            });
        }
    }

    /// Announces an app switch inside this process only. Nothing changes on the screen.
    fn switch_to(app: &str) {
        let running =
            NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(app));
        let app = running.to_vec().remove(0);
        // SAFETY: Both names are constants of the system library.
        let (name, key) =
            unsafe { (NSWorkspaceDidActivateApplicationNotification, NSWorkspaceApplicationKey) };
        let info = NSDictionary::from_retained_objects(&[key], &[Retained::into_super(app)]);
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: The dictionary has the key and the type that receivers of this name expect.
        unsafe {
            center.postNotificationName_object_userInfo(name, None, Some(info.cast_unchecked()))
        };
    }

    /// Writes like another app would.
    fn write(pasteboard: &NSPasteboard, items: &[&[(&str, &[u8])]]) {
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = items
            .iter()
            .map(|types| {
                let item = NSPasteboardItem::new();
                for (name, data) in *types {
                    let name = NSString::from_str(name);
                    assert!(item.setData_forType(&NSData::with_bytes(data), &name));
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        pasteboard.clearContents();
        assert!(pasteboard.writeObjects(&NSArray::from_retained_slice(&items)));
    }
}
