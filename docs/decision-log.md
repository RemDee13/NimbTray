# Decision log

Newest first.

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
