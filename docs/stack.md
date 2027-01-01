# Stack and services

## Choice

| Layer | Choice | Reason |
|---|---|---|
| Language | Rust, stable | No garbage collector or runtime, one core for three systems |
| UI | [Slint](https://slint.dev) 1.19+ | Compiled UI, redraws only on change, partial repaint |
| Renderer | Slint software renderer first | No GPU context held at idle. Confirmed or replaced by the M0 measurements |
| Window layer | Our own thin crate per OS | Top-edge panels need window levels, no-activate behaviour and layer-shell |
| macOS | `objc2` crates with `block2`, `dispatch2`, `libc` | Direct system framework access |
| Windows | `windows` crate with `windows-core`, `windows-future` | Official Microsoft bindings |
| Linux | `x11rb`, `zbus`, `libc`, later PipeWire and Wayland clients | windows, D-Bus, alarms, later audio and layer shell, see the [plan](linux.md) |
| Settings | TOML file, `serde` and `toml` | Readable, easy to keep in dotfiles |
| Media helper messages (macOS) | `serde_json`, `base64` | The helper sends JSON with encoded artwork |
| Translation (macOS) | A Swift program of about 200 lines, `serde_json` | Apple offers its translator only to Swift |
| Downloaded languages | `fxtranslate` with its `portable` feature, models of Firefox Translations | Rust, on the computer, no key and no account |
| Pictures by a description | `rten`, SigLIP 2 by Google in a smaller form | Rust, one model for Russian and English, no library for each system |
| Clipboard storage | SQLite through `rusqlite`, `png` for pictures | Search and retention without loading history into memory |
| Localization | Translations built into Slint, gettext `.po` files | No extra dependency, handles Russian plurals, compiled into the program |

Slint 1.19.1 requires Rust 1.95 or newer; that sets our minimum version.

## Why this UI

| Option | Verdict |
|---|---|
| Slint | **Chosen.** One UI, small runtime, a CPU renderer that avoids the GPU driver's memory |
| Fully native UI on each OS | Potentially lowest footprint, but the interface is written and tested three times |
| egui, iced | Good toolkits, but typically GPU-backed, which adds driver memory for a mostly static panel |
| Own renderer | Would mean building text input, accessibility and layout ourselves |
| Electron, Tauri | A web engine is out of proportion for a tray utility |

We found no controlled benchmark that compares these toolkits at idle. The choice is a reasoned hypothesis, and M0 tests it against the [budgets](performance.md).

Known renderer limits: the software renderer has no backdrop blur, so any blur must come from the OS window. Large animated areas cost CPU, so M0 measures animation at 2x scale.

## Dependency rules

- Prefer the standard library or a small direct binding over a large crate.
- Turn default features off and enable only what is used.
- Allowed licences: anything compatible with GPL-3.0, such as MIT, Apache-2.0, BSD, BSL-1.0, ISC, Zlib, Unicode, MPL-2.0, LGPL and GPL-3.0. Not allowed: GPL-2.0-only and source-available licences.
- Libraries only. Do not copy or translate code from other applications, whatever their licence.
- After every change of dependencies run `cargo xtask third-party`. It writes [THIRD-PARTY.md](../THIRD-PARTY.md) and stops at a licence that is not in its list. CI fails when the file is out of date.
- Known vulnerabilities are not checked yet. `cargo-deny` is planned for that.

## Licences that need an action

| Component | Licence | What we must do |
|---|---|---|
| Slint | GPL-3.0 option | Publish the source of every released build. Credit Slint in `THIRD-PARTY.md` |
| MediaRemote adapter (macOS) | BSD-3-Clause | Ship its copyright notice in `THIRD-PARTY.md` |
| GeoNames, the cities of the world time page | CC BY 4.0 | Name it with a link in `THIRD-PARTY.md` and on the "About" page of the settings, and say that we changed the data |
| All other crates | MIT, BSD, Zlib, Unicode and similar | Ship their texts. Every package contains `THIRD-PARTY.md` and `LICENSE` |
| Microsoft C runtime (Windows) | Microsoft's own | Nothing. It is part of the compiler, a system library as defined in section 1 of the GPL |

## External services

| Service | Purpose | Paid | Key |
|---|---|---|---|
| GitHub Actions and Releases | CI, downloads | Free for public repositories | none |
| Claude Code, Codex, Antigravity CLI | [AI plan limits](ai-limits.md), read through the user's own installed tool | The user's plan | none, NimbTray never sees the sign-in |
| Apple `networkQuality` | Speed test on macOS | no | none |
| Homebrew tap (own) | macOS install | no | none |
| winget | Windows install | no | later |
| Apple Developer Program | Signing and notarization | $99 per year | **not used for now** |

## Supported systems

| OS | Minimum | Notes |
|---|---|---|
| macOS | 14.0 | Apple Silicon is tested. Intel is built, not tested |
| Windows | 11 | Tested by hand. Windows 10 22H2 is best effort, not tried yet |
| Linux | KDE Plasma 6, wlroots compositors, X11 | GNOME Wayland does not support layer-shell, fallback planned |
