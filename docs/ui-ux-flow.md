# UI and UX

## Three shell styles

The user picks one in settings. All three use the same pages.

| Style | At rest | Open |
|---|---|---|
| **Island** (default) | Small capsule, top centre. Wraps the camera cutout on MacBooks. A sign and a short value for what is going on: a countdown, an AI question, music. The volume or the brightness for a moment after a key. Otherwise a chosen value on each side. Without a camera it can be moved with a long press | Grows into a panel |
| **Hidden** | Nothing visible | Panel slides down from the top edge |
| **Wide** | Nothing, or a thin handle | Sheet across most of the screen with widgets side by side |

Triggers: click by default, hover with a short delay as an option, and a shortcut that the user sets. Closing: a click outside, a second click or `Esc`. A panel opened by hover also closes when the pointer leaves, and the user can choose the same, or the opposite, for both ways. A pin button keeps the panel open.

The island hides over full-screen apps, and the panel does not open there by itself, unless allowed in settings. What the user asks for by hand comes there as well: the menu after a press on the icon in the menu bar, and the panel after its shortcut.

## Pages

| Page | Contents |
|---|---|
| Home | Now playing, volume, brightness, quick buttons, keep awake, timer, battery, short view of AI limits |
| Limits | One column per AI service: gauges, reset time, pace, age of the reading. Below, what Claude Code and Codex used |
| Sound | Volume, output device. Opens from Home and has no tab. Later: per-app levels |
| System | CPU, memory, disk, network, temperatures where available, speed test |
| Timer | Timer, pomodoro, stopwatch |
| Clipboard | Search, pinned, recent |
| Shelf | Files, links and text dropped in |
| Notes | Tabs, autosave |
| Calendar | A month, the events of the chosen day, holidays, a line to type a new event |
| Calculator | A field for sums and conversions, the answer in favourite currencies, a converter with two fields, last calculations |
| World time | Map of the zones, search by city, country or phone code, two clocks, favourites |
| Search | Apps, commands |
| Windows | The application in front, its places as small pictures, other display, as before, a form for an own place |
| Tools | Screenshot |

Settings open in a normal window from the gear in the panel, and from the gear on a page of the [menu under the icon](functional-spec.md#rows-of-the-menu) at the page of the same function. Every function has [one page](functional-spec.md#settings-window).

Working pages: Home with music, volume, brightness, quick buttons, keep awake, battery, processor, memory and the short view of AI limits, then Limits, System without the speed test, Clipboard, Shelf, Notes, Calendar, Calculator, World time and Windows. A row of equal buttons at the lower edge switches between them, in the order of the user. So do the arrow keys. Every page is as high as Home, so the buttons stay where they are. Only the map of World time needs more. The other pages are planned.

Texts are short: a name, a number, a few words, one button. Explanations belong in the documentation.

The menu of the icon and the radial menu are windows of their own. They have the glass of the panel and exist only while they are open. The menu is 340 points wide. Its rows are 48 points high: a sign, a name, a line about the state, one control and an arrow. The menu changes its height with the page.

## First launch

1. Pick a shell style on a live preview.
2. Choose modules. Core is preselected.
3. Done. Permissions are requested later, when a feature needs them.

## Visual direction

- Four themes: Night glass (default), Day glass, Ink and Paper. The glass themes use the system glass with our own tint, so text stays readable on any background. Without system glass they become opaque.
- Smoked glass without a tint. What is on, chosen or left is lit: near white in dark themes, near black in light ones.
- One orange accent, only for what runs right now and for a limit that runs out early.
- No boxes around content in the panel and in the menu, no badges, no colour without a meaning. In the settings window lines that belong together share one quiet surface.
- Around a camera cutout the island is pure black, so the hardware blends in.
- Notifications are clearer glass than the panel, with a light edge. They are about as wide as the island and never larger.
- System font on each OS. Tabular digits for changing numbers.
- Motion is 200 ms for small things and 320 ms for the opening panel, and can be interrupted. The panel grows out of the island. Reduced-motion settings switch it off.

## Responsive layout

Sizes are in logical pixels and come from the **usable width of the current display**, never from fixed screen assumptions.

| Class | Usable width | Island panel | Wide sheet |
|---|---|---|---|
| Compact | < 1100 | `min(560, width - 32)`, one column | one row, scrolls horizontally |
| Regular | 1100 to 1799 | 640, two columns | up to 3 widgets |
| Large | ≥ 1800 | 720, two columns | up to 5 widgets, sheet no wider than 1600 |

Rules:

- Height is at most 70% of the usable height. Content scrolls inside, the header stays.
- Text never sets the window width. Long titles are cut with an ellipsis and show in full on hover.
- Layouts must tolerate strings 40% longer than English, since Russian often runs longer.
- Click targets are at least 28 px.
- The cutout is a reserved area. No content goes under it.
- Display changes, such as resolution, scale, plugging or rotation, recompute placement before the next frame.

### Test matrix

Every page and shell style is rendered to an image and compared with a saved reference:

| Dimension | Values |
|---|---|
| Size | 1024×768, 1280×720, 1470×956 with cutout, 1920×1080, 2560×1440, 3440×1440, 1080×1920 portrait |
| Scale | 100%, 125%, 150%, 200%, 300% |
| Language | English, Russian, artificially long strings. The other languages at three sizes |
| Theme | light, dark |
| Content | empty, typical, overflowing |

Pull requests run a reduced set. The full matrix runs before a release. Automatic checks also fail on clipped text, overlapping controls or anything outside the window.

## States

Every page defines empty, loading, unavailable, permission needed and error states. Each says what happened and offers one next step.

## Accessibility

Full keyboard navigation, visible focus, screen reader labels, contrast of at least 4.5:1, system reduced-motion and contrast settings.
