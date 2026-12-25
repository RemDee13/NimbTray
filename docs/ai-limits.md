# AI plan limits

Shows how much of a Claude, ChatGPT or Gemini plan is left and when it resets. Works on macOS for ChatGPT and Gemini. Claude's exact report is written to its documentation and still has to be seen on a signed-in account. Not run on Windows or Linux.

## What the user sees

- One card per service: name, plan if known, one bar per limit window, percentage left, time until reset.
- The age of the reading, such as "3 min ago". An old value is never shown as current.
- On the home page, the tightest limit of each service. Readings older than an hour are left out there, because that row has no room for the age.
- A pace mark on each bar: where use would be if spread evenly over the window. Next to it, "lasts until the reset" or an estimated time when it runs out.
- A refresh button.
- Later: the tightest limit on the resting island, and one alert when a chosen threshold is passed.

Cards hold numbers and at most a few words. Where a value comes from is written here, not on the card. Service names are plain text. We do not use the companies' logos.

## Sources

NimbTray asks the tool the user already has and is signed in to. It never reads, stores or sends passwords, tokens or cookies, and never calls a service's private web address itself.

| Service | Source | Gives | Tried on 2026-12-26 |
|---|---|---|---|
| Claude, main | `claude -p "/usage" --output-format stream-json --verbose`, field `usage_report.rate_limits` | Every limit row, percentage used, reset time | **Partly.** 2.1.358 returned a report with no model call and zero cost. The limits were empty, because the command-line tool was not signed in. 2.1.116 has no such report. According to the documentation it starts with Agent SDK 0.3.273, which we take as Claude Code 2.1.273 |
| Claude, fallback | `plan-usage-history.json`, saved by the Claude desktop app | 5-hour and weekly percentage used. No reset time | **Yes**, but updates were a median of 9 hours apart |
| ChatGPT plan | `codex app-server`, request `account/rateLimits/read` | Percentage used, window length, reset time for each limit | **Yes.** 1.3 s, about 98 MB resident while it runs |
| ChatGPT plan, fallback | Last `rate_limits` record in the newest file under `~/.codex/sessions` | Percentage used, window length, reset time, plan | **Yes**, the fields were present in both files checked. Only as fresh as the last Codex turn on this computer |
| Gemini | `agy usage --json` from Antigravity CLI 1.5.22 or newer | Fraction left and reset time for each model group | **Yes**, 1.5.32. 3 to 4 s, about 200 MB resident while it runs, zero tokens |

Documentation: [Claude usage report](https://code.claude.com/docs/en/agent-sdk/typescript), [Codex app-server](https://learn.chatgpt.com/docs/app-server), [Antigravity usage](https://antigravity.google/docs/cli/commands/usage/).

### Limits of these sources

- **Claude:** the report format is marked experimental. Signing in to the desktop app does not sign in the command-line tool, so the user signs in once with `claude auth login`. The desktop file is undocumented and can change without notice. NimbTray started as its own application read it on macOS 27.2, and the system asked no question.
- **ChatGPT:** these are the Codex limits of a ChatGPT plan. We found no local source for message limits in ChatGPT chats. Treat the session file format as unstable. These files also hold conversations and can be large, 92 MB in one case, so read only the end of the newest file and take only the limit record.
- **Gemini:** these are the Antigravity limits of a Google account. We found no local source for the Gemini chat app. [Gemini CLI stopped serving personal accounts](https://developers.googleblog.com/en/an-important-update-transitioning-gemini-cli-to-antigravity-cli/) on 2026-06-18, so it is not used. The command does not work with a Gemini API key. Our trial returned only a weekly window, other accounts also report a 5-hour one. A reset time in 1970 is reported for groups that were never used: show no reset time.
- **Terms:** Anthropic does not let other products handle Claude sign-in or credentials, see its [rules](https://code.claude.com/docs/en/legal-and-compliance). Our approach stays away from both. Read the terms of all three services again before the first release.

### Later

- **Own file:** the user picks a local JSON file with a name and limit windows, and any script can fill it. This covers every other service without code for each. Local files only, no web addresses.
- **Several accounts:** grouped by service, one compact row each.
- **GitHub Copilot, Cursor and other tools**, once each has a source that needs no credentials.
- Claude Code can also push limits to a [status line command](https://code.claude.com/docs/en/statusline) without an extra process, but that means changing the user's Claude Code settings.

## Reading rules

1. Read when the panel has been open for half a second and the last reading is older than 5 minutes, or when the user presses refresh. While the panel stays open, look again every 30 seconds with the same rule.
2. Background reading, every 15 minutes, will run only if the user turns on the island value or alerts. Neither exists yet.
3. One helper at a time. It is stopped after its answer or a timeout: 10 s for Codex and Antigravity, 30 s for Claude. The Claude report took 1 s signed out and 18 s in a signed-in session.
4. The previous values stay visible while a reading runs. The panel never waits.
5. After a failure, wait 5, 15, then 60 minutes. The refresh button always works.
6. Once a reset time has passed, hide the old percentage until the next reading.

### Starting a helper

- Look in known install folders and app bundles, because an app started from Finder does not get the terminal's `PATH`. The user can set a path by hand. Codex can also be inside ChatGPT.app: `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`.
- Start the program directly, never through a shell, with a minimal environment and an empty working folder.
- For Claude, ask for `--version` first. An older version could take `/usage` for a question to the model and spend the plan.
- For Claude, also pass `--no-session-persistence`, `--strict-mcp-config` and settings that disable hooks, so nothing from the user's projects runs.
- Keep only plan, percentages and times. Drop the rest of the answer, including any email address, and never log it.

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

| State | Card says | Button |
|---|---|---|
| Not installed | No Claude Code | Set up: opens the settings, where a path can be set or the service switched off |
| Signed out | Sign in to Claude Code | Copy the command |
| Too old | Update Claude Code | none |
| Failed | No answer | Try again |

Last known values stay above the text, with their age. From a saved file, only limits that still count are shown.

## Done when

- All three services show the same numbers as their own tools on a real account.
- Unplugged network, missing tool, signed-out tool and unknown fields each give a clear state.
- With the island value and alerts off, a closed panel starts no helper and has no timer.
- No credential file is opened, checked with a file activity trace. Not done yet.
