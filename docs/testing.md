# Testing

## Layers

| Layer | What | Where |
|---|---|---|
| Unit | `nimb-core`: state, settings migration, retention, search ranking | every pull request and push to `main`, macOS and Windows |
| Fake platform | Module logic against fake implementations of the platform traits | same |
| Layout images | [Matrix](ui-ux-flow.md#test-matrix) of styles, sizes, scales and languages | same |
| Package | `cargo xtask package`, then the program has to start and keep running | every run of the [Packages](../.github/workflows/packages.yml) workflow |
| Platform smoke | Real OS calls, ignored by default | by hand on a real machine |
| Budgets | [Performance](performance.md) | by hand before release |

The [Checks](../.github/workflows/checks.yml) workflow also runs the formatter, Clippy, the licence check, a release build and a compile check for Linux. Its jobs run in parallel, and a normal pull request should finish in a few minutes.

Before a push, the same checks run locally:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --tests --locked
cargo xtask third-party --check
cargo xtask package
```

## Windows checklist for external testers

The [guide for testers](windows-testing.md) explains the download, the warnings of Windows and what to send back.

1. App starts, and the island appears at the top centre of the main display.
2. A click on the island opens the panel. A click outside, a second click and `Esc` close it. With "On hover" in the settings, the pointer alone opens it, and leaving closes it.
3. While typing in another app, opening the panel does not steal the cursor.
4. Title-bar buttons of maximized windows still work.
5. Hidden and Wide styles work. Nothing is cut off or overlapping.
6. Change display scaling to 100%, 125% and 150%. The panel stays sharp and centred.
7. With a second display, best with different scaling: move the panel, unplug the display, plug it in again.
8. Play music in a browser and in Spotify. Title, cover and buttons work.
9. Volume follows the keyboard keys and the system slider.
10. Brightness works on a laptop, or is reported as unavailable.
11. The panel stays out of full-screen games, video and a browser in full-screen mode.
12. Sleep and wake. Everything still works.
13. In Task Manager, after 5 minutes with the panel closed: note CPU and memory.
14. Quit from the settings window. No process remains.
15. Windows Security, Protection history: nothing from NimbTray was blocked.

Report: item number, what happened, screenshot. Hide private content first.

## macOS checklist additions

Package downloaded with a browser: first launch through Open Anyway, then music control. Cutout and external display, several Spaces, full-screen apps, menu bar auto-hide, permission refused, permission revoked while running, update over an older version.
