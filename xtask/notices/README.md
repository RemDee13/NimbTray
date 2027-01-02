# Licence texts that crates leave out

Some crates name their licence but do not ship its text, or ship a template without the copyright line. `cargo xtask third-party` then takes the text from the folder here that is named after the crate's repository. All files of the folder are used.

The files are copies from the commits below. When a new crate needs an entry, the command stops and names it.

| Folder | Source | Commit |
|---|---|---|
| `accesskit` | <https://github.com/AccessKit/accesskit> | `6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8` |
| `appimage` | <https://github.com/AppImage/type2-runtime> and what it is built from: libfuse 3.15.0, squashfuse 0.5.2, zstd 1.5.6, zlib 1.3.1, mimalloc 2.1.7, musl 1.2.5 | `dd6cebedcbddde9c82f89b011e8e1d40b6e43868` |
| `clipboard-win` | <https://github.com/DoumanAsh/clipboard-win> | `f5c82a7986ab40b61fc11969cdc10a243e73c175` |
| `lyon` | <https://github.com/nical/lyon> | `56219c95c658d4f39de7b190d98e57d5773ba241` |
| `objc2` | <https://github.com/madsmtm/objc2> | `7ae07cf7fd238026137ace8e62f94a43cab4870a` |
| `phosphor` | <https://github.com/phosphor-icons/core>, for the icons in `crates/nimb-core/data/icons.txt` | `2b75f3ad12b420c9504ef05df8d2564a28f8500e` |
| `rten` | <https://github.com/robertknight/rten> | `1ddeef816013990326969511c998236de76b2fc1` |
| `rust` | <https://github.com/rust-lang/rust>, for the standard library | `4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25` |
| `slint` | <https://github.com/slint-ui/slint>, the MIT template with the copyright line of its source files | version 1.19.1 |
| `taffy` | <https://github.com/DioxusLabs/taffy> | `0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a` |
| `unicode` | <https://www.unicode.org/license.txt>, for the emoji and names in `crates/nimb-core/data/emoji.txt` | 27 December 2026 |
