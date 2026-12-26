# AI plan limits

Shows how much of a Claude, ChatGPT or Gemini plan is left and when it resets. Works on macOS for all three, checked on real accounts. Not run on Windows or Linux.

## What the user sees

- One column per service: name, plan if known, and its limits. A limit has its length, the time until its reset, the percentage and a gauge.
- Three gauges to choose from in the settings: a thin scale of divisions, a line, or circles.
- Which services are shown at all, also in the settings. A service that is off is never asked.
- A limit of a single model carries the name of that model.
- The age of a reading older than 5 minutes, such as "20 min ago". An old value is never shown as current.
- What is left or what is used. A press on a limit switches between them, and the settings have the same choice.
- On the home page, the tightest limit of each service. Readings older than an hour are left out there, because that row has no room for the age.
- A pace mark on the scale and the line: where use would be if spread evenly over the window. When the plan would run out before the reset, the gauge turns orange and says in how long. Circles have no mark, only the warning.
- A refresh button next to the settings.
- Later: one alert when a chosen threshold is passed.

The page holds numbers and at most a few words. Where a value comes from is written here, not there. Service names are plain text. We do not use the companies' logos.

### Usage

Under the limits, what Claude Code and Codex used on this computer:

- One choice of period for everything: today, 7 days or 30 days.
- The amount at API prices, split by service, the number of tokens and the share that came from the cache. This is not a bill: a plan costs the same whatever it says.
- Now: the project, the model, how long the work goes on, the tokens written and the amount. When nothing runs, the last work of each service and its age.
- Bars by hour or by day, the largest models and projects. Pointing at a bar shows its amount.
- Activity of 13 weeks: a dot for each day, larger for more work, the total, the busiest day, active days and days in a row.

The part is hidden when neither tool has logs here, and it has a switch of its own.

## Sources

NimbTray asks the tool the user already has and is signed in to. It never reads, stores or sends passwords, tokens or cookies, and never calls a service's private web address itself.

| Service | Source | Gives | Tried on 2026-12-26 |
|---|---|---|---|
| Claude, main | `claude -p "/usage" --output-format stream-json --verbose`, field `usage_report.rate_limits` | Every limit row, percentage used, reset time | **Yes**, 2.1.358. 5 to 8 s, about 176 MB resident while it runs, no model call and zero cost. 2.1.116 has no such report. According to the documentation it starts with Agent SDK 0.3.273, which we take as Claude Code 2.1.273 |
| Claude, fallback | `plan-usage-history.json`, saved by the Claude desktop app | 5-hour and weekly percentage used. No reset time | **Yes**, but updates were a median of 9 hours apart |
| ChatGPT plan | `codex app-server`, request `account/rateLimits/read` | Percentage used, window length, reset time for each limit | **Yes.** 1.3 s, about 98 MB resident while it runs |
| ChatGPT plan, fallback | Last `rate_limits` record in the newest file under `~/.codex/sessions` | Percentage used, window length, reset time, plan | **Yes**, the fields were present in both files checked. Only as fresh as the last Codex turn on this computer |
| Gemini | `agy usage --json` from Antigravity CLI 1.5.22 or newer | Fraction left and reset time for each model group | **Yes**, 1.5.32. 3 to 4 s, about 200 MB resident while it runs, zero tokens |

Documentation: [Claude usage report](https://code.claude.com/docs/en/agent-sdk/typescript), [Codex app-server](https://learn.chatgpt.com/docs/app-server), [Antigravity usage](https://antigravity.google/docs/cli/commands/usage/).

### Limits of these sources

- **Claude:** the report format is marked experimental. The plan name comes from `claude auth status`. That answer also holds the email address and the organisation, and NimbTray drops them at once. Signing in to the desktop app does not sign in the command-line tool, so the user signs in once with `claude auth login`. The desktop file is undocumented and can change without notice. NimbTray started as its own application read it on macOS 27.2, and the system asked no question.
- **ChatGPT:** these are the Codex limits of a ChatGPT plan. We found no local source for message limits in ChatGPT chats. Treat the session file format as unstable. These files also hold conversations and can be large, 92 MB in one case, so read only the end of the newest file and take only the limit record.
- **Gemini:** these are the Antigravity limits of a Google account. We found no local source for the Gemini chat app. [Gemini CLI stopped serving personal accounts](https://developers.googleblog.com/en/an-important-update-transitioning-gemini-cli-to-antigravity-cli/) on 2026-06-18, so it is not used. The command does not work with a Gemini API key. Our trial returned only a weekly window, other accounts also report a 5-hour one. A reset time in 1970 is reported for groups that were never used: show no reset time.

### Terms

Read again on 2026-12-26. NimbTray handles no sign-in, password, token or cookie of any service. It only starts the program that the user has installed and signed in to.

| Service | What the documents say | What follows |
|---|---|---|
| Gemini | The [terms of Antigravity](https://antigravity.google/terms) allow the unmodified command-line tool without its window | Allowed |
| ChatGPT | [Codex app-server](https://learn.chatgpt.com/docs/app-server) documents the request for the limits. Local and open-source apps that use its sign-in may go on, commercial and hosted services may not. New local apps are not mentioned | Documented, with one open point |
| Claude | [`claude -p`](https://code.claude.com/docs/en/headless) is documented for scripts, and the usage report in the [Agent SDK](https://code.claude.com/docs/en/agent-sdk/typescript), marked experimental. The [rules](https://code.claude.com/docs/en/legal-and-compliance) forbid other products to handle Claude credentials. They do not mention a local app that starts the tool. The [consumer terms](https://www.anthropic.com/legal/consumer-terms) limit automated access that is not permitted | Documented, not expressly permitted |

The [status line](https://code.claude.com/docs/en/statusline) of Claude Code is the one place where Anthropic hands the 5-hour and the weekly limit to a program of the user by design. It needs a change in the user's Claude Code settings, there can be only one such command, and it brings numbers only while a session is open.

### Logs for usage

| Tool | Files | Taken from a line |
|---|---|---|
| Claude Code | `~/.claude/projects/**/*.jsonl`, also under `~/.config/claude` | Time, model, token counts, request number, working folder, whether the answer was the last one |
| Codex | `~/.codex/sessions/**/*.jsonl` and `archived_sessions` | The same, from `token_usage_record`. Older versions: differences between totals in `token_count` |

- **Nothing else is taken.** These files hold whole conversations. A line without token counts is skipped, and no text of a conversation is kept, shown or logged. Of the working folder only the last name is kept.
- **Repeated lines.** Claude Code writes one answer several times while it grows. A request counts once, with its largest number.
- **Projects.** A log belongs to the folder where it began.
- **Now** means that the last answer was not final and is less than 5 minutes old. A pause of 30 minutes begins a new piece of work.
- **Prices** are a table in `crates/nimb-limits/src/usage/prices.rs`, taken on 2026-12-26 from [Claude pricing](https://platform.claude.com/docs/en/about-claude/pricing) and the [OpenAI model pages](https://developers.openai.com/api/docs/models). It covers cache reads and writes, long prompts and fast mode. A model that is not there shows a dash instead of an amount, and its tokens still count.
- **Not covered:** work on other computers and in the cloud, web chats, Antigravity, and logs that the tool has already deleted. Extra charges such as web search are left out.

Checked on 2026-12-26 against a separate script that reads every line in full. Claude Code: 204,226 answers in 1,547 files, amounts for 7 and 30 days the same to the dollar. Codex: 415 requests in 2 files, amounts for 30 days and 13 weeks the same to the cent.

### Later

- **Own file:** the user picks a local JSON file with a name and limit windows, and any script can fill it. This covers every other service without code for each. Local files only, no web addresses.
- **Several accounts:** grouped by service, one compact row each.
- **GitHub Copilot, Cursor and other tools**, once each has a source that needs no credentials.
- **Status line of Claude Code** as a second source, only if the user switches it on and without replacing a status line that is already there.

## Reading rules

1. Read when the panel has been open for half a second and the last reading is older than 5 minutes, or when the user presses refresh. While the panel stays open, look again every 30 seconds with the same rule.
2. With the panel closed, nobody is asked. The details below the island count as open, because somebody looks at them.
3. One helper at a time. It is stopped after its answer or a timeout: 10 s for Codex and Antigravity, 30 s for Claude. The Claude report took 5 to 8 s signed in, and 18 s in one earlier trial.
4. The previous values stay visible while a reading runs. The panel never waits.
5. After a failure, wait 5, 15, then 60 minutes. The refresh button always works.
6. Once a reset time has passed, hide the old percentage until the next reading.

### Starting a helper

- Look in known install folders and app bundles, because an app started from Finder does not get the terminal's `PATH`. The user can set a path by hand. Codex can also be inside ChatGPT.app: `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`.
- Start the program directly, never through a shell, with a minimal environment and an empty working folder.
- For Claude, ask for `--version` first. An older version could take `/usage` for a question to the model and spend the plan.
- For Claude, also pass `--no-session-persistence`, `--strict-mcp-config` and settings that disable hooks, so nothing from the user's projects runs.
- Keep only plan, percentages and times. Drop the rest of the answer, including any email address, and never log it.

### Reading the logs

1. Read only while the page is in front. A thread with a low priority does it, and it ends with the page.
2. Newest files first, so today is ready before last month. The page shows the numbers as they grow.
3. Every byte is read once. The sums of half an hour and the places where reading stopped are kept in `ai-usage.bin`.
4. While the page stays in front, look every 5 seconds at logs that changed within an hour, and every 30 seconds at all folders.
5. Days older than 14 weeks are forgotten. Switching the part off deletes the file.

## Data model

```text
Provider  id, plan?, windows[], read_at, source, state
Window    name, used_percent, length?, resets_at?
State     Ready | Reading | NotInstalled | SignedOut | TooOld | Failed(reason)
```

Percentages are stored as used, 0 to 100. The interface shows what is left by default, with a setting for used. Services add and remove windows, so the list is drawn as received and never assumed to be "5 hours and a week".

### Pace

```text
elapsed   = length - (resets_at - now)
projected = used_percent / (elapsed / length)
```

Above 100, the plan runs out before the reset. Show nothing when the length or reset time is unknown, or when less than a tenth of the window has passed, because the estimate jumps around then.

## Answers that mean "signed out"

| Tool | Answer |
|---|---|
| Claude Code | Ends well, but the output has no `usage_report` |
| Codex | Error -32600, "codex account authentication required to read rate limits" |
| Antigravity | Ends with code 1 and "Please sign in to view account usage" in the error output |

## States

| State | Text | Button |
|---|---|---|
| Not installed | No Claude Code | Set up: opens the settings, where a path can be set or the service switched off |
| Signed out | Sign in to Claude Code | Copy the command |
| Too old | Update Claude Code | none |
| Failed | No answer | Try again |

Last known values stay above the text, with their age. From a saved file, only limits that still count are shown.

## Done when

- All three services show the same numbers as their own tools on a real account. Done on macOS on 2026-12-26.
- Unplugged network, missing tool, signed-out tool and unknown fields each give a clear state.
- A closed panel starts no helper while an AI tool works. After the answer it may start one for the service that worked, at most every 15 minutes, and only while the notification about a nearly used limit is on.
- No credential file is opened, checked with a file activity trace. Not done yet.
