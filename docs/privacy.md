# Privacy

These are design rules for every module.

- No account, analytics, telemetry or crash upload.
- Network access happens only in these cases:
  - Update check, **off by default**. It only asks GitHub for the latest version number.
  - Internet speed test, only when you press the button. On macOS Apple's built-in tool runs it.
  - AI plan limits, only while that module is on. NimbTray starts the service's own tool, and that tool contacts its service with its own sign-in.
- NimbTray never reads passwords, tokens or cookies of AI services. It keeps only plan, percentages and reset times, in memory.
- The name of the Claude plan comes from `claude auth status`. Its answer also holds the email address and the organisation. They are dropped at once, never shown, stored or logged.
- If Codex gives no answer, limits are taken from the end of its latest local session file. That file also contains conversation text, which is skipped, never shown, stored or logged.
- AI usage is counted from the logs that Claude Code and Codex keep on this computer. They hold conversations. NimbTray takes only times, models, token counts and the name of the project folder, and never shows, stores or logs the text. The sums are in `ai-usage.bin`, which only the current user can read. Nothing is sent anywhere. The part has a switch, and switching it or the whole module off deletes the file.
- To know that an AI tool works and for how long, NimbTray lets the system report changes in the conversation folders of Claude Code, Codex and Antigravity. From the new lines of the Claude Code and Codex logs it takes the same as for the usage, and whether a question was asked, answered or stopped. This stays in memory only. Files of Antigravity are not opened.
- Clipboard history is off until enabled. It is stored locally in a file only the current user can read. It is not encrypted, and the settings page says so.
- Entries marked as concealed or transient by password managers are never stored. Apps can be excluded in the settings file. An app is recognised by being in front at the moment of copying.
- Clipboard history has limits by count, size and age, plus a "clear all" button. Pinned entries stay until they are deleted.
- Switching the history off keeps what is stored, and the settings then offer to delete it. The age limit still holds: it is applied every time NimbTray starts.
- The data folder and the files in it can be read only by the current user. Windows gives this access to the folders of a user by itself.
- The shelf opens only `http` and `https` addresses. Any other address is kept as text with its full form visible, because opening it could start a program or change a setting. A press copies it.
- Logs contain no clipboard text, file names, window titles, track names or account details.
- Permissions are requested when a feature is first used, with a plain explanation. Refusing one disables only that feature.

## Why macOS may ask

| Permission | Used by |
|---|---|
| Paste from Other Apps | Clipboard history, only while it is on |
| Accessibility | Window layouts, paste as plain text |
| Screen Recording | Screenshots |
| System Audio Recording | Per-app volume. Audio is processed in memory and never saved |
| Notifications | Timer |
