# Testing

## Layers

| Layer | What | Where |
|---|---|---|
| Unit | `nimb-core`: state, settings migration, retention, search ranking | every push, three systems |
| Fake platform | Module logic against fake implementations of the platform traits | every push |
| Layout images | [Matrix](ui-ux-flow.md#test-matrix) of styles, sizes, scales and languages | reduced on pull requests, full before release |
| Platform smoke | Real OS calls, ignored by default | by hand on a real machine |
| Budgets | [Performance](performance.md) | by hand before release |

Test jobs run in parallel, and a normal pull request should finish in a few minutes.

## Windows checklist for external testers

Send the tester the zip from a GitHub release or CI run and this list. Windows may show a SmartScreen warning because the build is unsigned.

Ask for: Windows version and build number, laptop or desktop, number of displays and their scaling.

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
14. Quit from the tray. No process remains.
15. Windows Security, Protection history: nothing from NimbTray was blocked.

Report: item number, what happened, screenshot. Hide private content first.

## macOS checklist additions

Cutout and external display, several Spaces, full-screen apps, menu bar auto-hide, permission refused, permission revoked while running, update over an older version.
