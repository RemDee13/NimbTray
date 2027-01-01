# Architecture

## Overview

```mermaid
flowchart TD
    OS[OS events: media, audio, power, clipboard] --> M[Module crates]
    M -->|new values, sent to the UI thread| A[nimb-app: wiring]
    A -->|properties| U[nimb-ui: Slint]
    U -->|callbacks| A
    A -->|commands| M
    S[nimb-shell: windows, glass, events] <--> U
    A <--> D[(settings.toml)]
```

One process and one UI thread. Module crates may own background threads that sleep until the system reports a change. On macOS the music module also runs one helper process. The search window starts one or two with the first translation and ends them when it closes. AI limits start short-lived helpers and stop them after the answer, and count usage on a thread that lives only while the page is in front, and the speed test will do the same.

## Workspace

```text
crates/
  nimb-app/        binary: startup, wiring, settings window, single instance
  nimb-core/       settings, themes, layout rules, calculator, private files, time zones and phone codes; no OS calls
  nimb-shell/      windows: placement, glass, pointer and keyboard, event loop
  nimb-ui/         .slint files, translations, layout matrix test
  nimb-media/      now playing and playback commands
  nimb-controls/   volume, outputs, sound of single programs, microphone, brightness, battery, keep awake, the lid
  nimb-system/     processor, memory, disk, network, temperatures, files of the time zones
  nimb-clipboard/  clipboard history, shelf and notes storage
  nimb-pictures/   search for GIFs and pictures, exchange rates, through the curl of the system
  nimb-search/     names of files, the index of the system, what is on pictures and videos, questions to Wikipedia
  nimb-describe/   pictures and phrases as numbers that can be compared, with a model that can be downloaded
  nimb-extras/     downloads with checked sums for the languages and the model, and helper processes that answer line by line
  nimb-translate/  translations and voices of the system through a small Swift program, languages that can be downloaded
  nimb-calendar/   calendars of the system behind a trait, invented ones for tests, holidays
  nimb-limits/     AI plan limits, one file per service, and usage from local logs
  nimb-update/     signed updates: check, download, replacing the app, way back
xtask/             developer tasks: measuring idle cost, packages, installers, signing a release, licence list, the tables of cities and land
```

Every crate reports errors with `nimb_core::log_error!` and events with `log_event!`, never with `eprintln!`. Without a data folder, as in tests, errors go to the terminal only. `nimb-core` never depends on an OS crate. `nimb-ui` never calls the OS directly. `unsafe` code lives in `nimb-shell` and the module crates, and every block has a `SAFETY` comment.

## Module crates

Each capability is a crate with one implementation file per OS. A handle such as `AudioControl`, `Brightness`, `PowerMonitor`, `MediaService` or `Sampler` subscribes when it is created and releases everything when it is dropped.

`support()` returns `Full`, `Limited(reason)` or `Unavailable(reason)`. The app uses it to hide or explain a control, so the interface has no checks for the OS.

## Module lifecycle

```text
Disabled -> Idle (subscribed) -> Visible (sampling) -> Idle -> Disabled
```

- **Disabled:** no resources at all.
- **Idle:** OS event subscriptions only.
- **Visible:** may sample on a timer while the panel is open. The timer stops when the panel closes.

`nimb-app/src/modules.rs` applies this: switching a module off drops its handle.

## Window layer

The panel must stay above other windows, not steal focus, follow the active display and respect the camera cutout.

| OS | Approach |
|---|---|
| macOS | Non-activating panel above the menu bar, on all Spaces. Geometry from the screen's safe area and auxiliary top areas |
| Windows | Topmost tool window with no-activate style, per-monitor DPI v2 |
| Linux | X11 dock window, on Wayland through XWayland. Later `zwlr_layer_shell_v1` where the desktop has it, see the [plan](linux.md) |

On macOS we host Slint ourselves, see the [decision](decision-log.md). The app has four kinds of window:

- **Rest:** as large as the camera cutout or the capsule. It is always on screen and receives the pointer.
- **Panel:** opens below the menu bar and is hidden when closed.
- **Banner:** one notification. Created with the first one and dropped 20 seconds after the last. It is behind the island, so that it can come out from there.
- **Settings:** an ordinary window that takes focus, created on demand and dropped when closed.

The icon in the menu bar of macOS and the readings beside it are one status item. The shell draws them into one picture and tells which part was pressed. On Windows, Slint hands the icon and its menu to the system.

A window appears only after AppKit reports that launch has finished. Earlier than that, AppKit makes the app active and takes focus from the user.

Other systems use Slint's winit backend for now. That code is type-checked for Windows but has not been run.

## Notifications of other applications

Only on macOS. `nimb_shell::MessageWatch` has a thread of its own that listens to the program that shows them, through the Accessibility API:

1. A window with a banner appears. It is moved beside the displays at once, and its texts are read.
2. The message goes to the interface thread. `nimb-app/src/messages.rs` looks at the rules of the application, keeps it in the list below the island and hands it to the banner.
3. A press is sent back as a press on the original. If that one has left already, it is found in the list of the system, which opens beside the displays for this moment.

The window that the user opens with a press on the clock is recognised by its contents and stays where it is. When NimbTray ends, a window that stands beside the displays goes back, also after a signal such as the one of `kill`. After a crash the system does not always do that by itself, for example not while there is a widget on the desktop. So the next start looks where the window is, even if the notifications are switched off. If it is on no display, the center opens for a moment, because an empty window cannot be moved, and the window goes back.

## Calendars

`nimb-core::calendar` has everything that needs no system: the month, events, the line that is typed, addresses of calls, the reader for iCal files and the holidays. `nimb-calendar` has the trait `System` with one implementation for EventKit and one with invented events. Tests, `--demo` and `--sample-calendar` use the second one, so they never see a real calendar.

- The store of EventKit belongs to one thread, which gets orders and sends answers. The interface never waits for it.
- macOS says that something has changed, but not what. The days that are shown and the next event are then read again.
- The permission is asked for by one function, `Calendar::ask`, which only the two buttons "Allow" call.
- The signature has the entitlement for the calendars, see [releasing](releasing.md).

## Opening without polling

- Island: the visible window receives normal pointer-enter events.
- Hidden: a transparent strip a few pixels tall at the top edge receives them. It is centred, not full width, so it does not block menus or window controls.
- A press on the island opens the panel. The user can choose opening by hover instead.
- A panel opened by a press stays until a press outside, a second press or `Esc`. One opened by hover also closes when the pointer leaves.
- Presses outside are watched only while the panel is open, and pointer movement is never watched. macOS reports them without a permission. Other systems show them only as a loss of the keyboard, so there a panel opened by a press takes the keyboard. That part has not been run.

## macOS media

Since macOS 15.4, regular apps cannot read "now playing" data directly. We use the BSD-licensed [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter), which streams updates from a helper hosted by the system Perl binary. Consequences:

- It is a separate process and counts towards our memory budget.
- It relies on a private framework, so a macOS update can break it. The module then reports that it is unavailable.
- It runs only while the music module is on, and exits when the app closes its pipe.
- Access that is closed and "nothing is playing" look the same, so support is `Limited` until the first track is seen.
- The library of the helper must lie beside the program or in `Contents/Frameworks`. Without it the module only writes one line to the log, so a copied program shows no music.

Applications that never report a track are found with Core Audio: it lists the processes that use sound and announces when one starts or stops. This needs no permission and no polling. Only the path of the application is read, and nothing is stored.

## Pictures by a description

`nimb-describe` turns pictures and phrases into 768 numbers each, and `nimb-core::search::alike` compares them. The model runs with `rten` on the processor, never in the main process:

- `nimbtray --look` opens the half for pictures and describes them in groups of eight. `nimb-search` keeps the numbers beside what the system has seen. Neighbours of a video that look alike share one line.
- `nimbtray --describe-lines` opens the half for phrases with the first one of a search window, answers one line for each line, and ends with the window.
- `nimb-app/src/describing.rs` downloads the model with `nimb-extras`, which the languages use too, and knows whether it is here.
- `packaging/model/model.py` made the files. They have a release of their own, see [releasing.md](releasing.md).

## Downloaded languages

Greek, and everything on Windows and older versions of macOS, is translated by models that the user downloads. They run in a second process of NimbTray while the search window is open. See [translation.md](translation.md).

## macOS translation

Apple offers its translator only to Swift, and since macOS 26 also without a window. `nimb-translate/helper/translate.swift` is a program of its own that is built with the crate by `xcrun swiftc` for both processors and lies in `Contents/Helpers`. NimbTray writes one line of JSON for each wish and reads one line as the answer. Consequences:

- A library would not do: macOS lets a program with the hardened runtime load only libraries that Apple or the same registered developer has signed, and we are not registered.
- The program itself has no Swift in it and still runs on macOS 14.
- The helper starts with the first translation and ends with the window. Its memory goes with it, and it also ends when NimbTray does, because its input closes.
- What a phrase means is read by `nimb-core::search::translate`, which knows no system. `nimb-app/src/search/translator.rs` keeps the state: what is wanted, what is on its way and what has come.
- A build on macOS needs the SDK of macOS 26 or newer.

## Sound of single programs

`nimb-core::mixer` decides what every program should sound like: the stored choices, calls, devices that have gone, and the order of the list. It knows no system. `nimb_controls::audio::ProgramMixer` tells which programs there are and gets a list of wishes: level, silence and device. `nimb-app/src/mixer.rs` connects both with the page and the settings.

- **macOS:** the processes of one application are one program. For each changed program there is one muted process tap and one private aggregate device with the output, whose callback applies the level and a limiter. A program that is as usual or in a call has neither of them. While a changed one is silent, both wait and the callback does not run, so that its first moment is not heard at the wrong level. Core Audio runs the callback on its own thread, which allocates nothing and takes no lock.
- The first use asks for the permission with a tap that mutes nothing, on a queue of its own, because the call waits for the answer of the user. A program is muted only after that.
- If our process ends in any way, macOS drops the taps, and every program is heard as usual.
- When a device, its rate or the processes of a program change, the tap is built again.
- **Windows:** the level belongs to the audio session, and the device to a policy of the system. Both stay without us. What changes elsewhere comes back as an event.

## Data

| File | macOS | Windows | Linux |
|---|---|---|---|
| Settings | `~/Library/Application Support/NimbTray/` | `%APPDATA%\NimbTray\` | `$XDG_CONFIG_HOME/nimbtray/` |
| `history.db`, `history-images/`, `notes/`, `holidays/`, `shelf.txt`, `shelf/`, `ai-usage.bin`, `calculations.txt`, `rates.json` | same folder | `%LOCALAPPDATA%\NimbTray\` | `$XDG_DATA_HOME/nimbtray/` |

Settings carry a `version` field and migrate forward. Files are written to a temporary file and renamed, so a crash cannot leave half a file.

## Errors

A failing module is shown as unavailable with a reason, and the rest of the app keeps working. Module restarts use increasing delays and stop after three attempts. Library crates do not use `unwrap` outside tests.
