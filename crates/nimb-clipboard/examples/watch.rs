//! Prints the type and size of everything that is copied, never the contents.
//!
//! ```text
//! cargo run -p nimb-clipboard --example watch
//! cargo run -p nimb-clipboard --example watch -- --board some-name
//! ```
//!
//! With `--board` it watches a named pasteboard instead of the system one. macOS only.

use nimb_clipboard::{
    Board,
    watcher::{self, Event, Options, Watcher},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let board = match (args.next().as_deref(), args.next()) {
        (None, _) => Board::System,
        (Some("--board"), Some(name)) => Board::Private(name),
        _ => return Err("usage: watch [--board <name>]".into()),
    };
    println!("support: {:?}", watcher::support());

    let _watcher = Watcher::start(Options { board, ..Options::default() }, |event| match event {
        Event::Copied { content, .. } => {
            println!("{:?}, {} bytes", content.kind(), content.size());
        }
        Event::AccessNeeded => println!("access needed, nothing was read"),
    })?;
    println!("watching, press Ctrl+C to stop");
    wait()
}

#[cfg(target_os = "macos")]
fn wait() -> ! {
    loop {
        objc2_foundation::NSRunLoop::mainRunLoop().run();
    }
}

#[cfg(not(target_os = "macos"))]
fn wait() -> ! {
    loop {
        std::thread::park();
    }
}
