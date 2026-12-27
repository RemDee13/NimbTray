# Testing NimbTray on Windows

Thank you for trying it. NimbTray was tested on one Windows 11 computer so far. Yours is different, so everything you see is useful, most of all on Windows 10, with several displays and in a new version. Plan about 30 minutes. You need Windows 11, or Windows 10 22H2.

## 1. Download

There are two files: the installer `NimbTray-<version>-windows-x64-setup.exe` and the archive `NimbTray-<version>-windows-x64.zip`, which needs no installation. Please try the installer, and the archive if the installer does not work. Both are in the same places:

- **A test build:** open [Packages](https://github.com/RemDee13/NimbTray/actions/workflows/packages.yml), then the newest run with a green mark, and scroll down to **Artifacts**. GitHub shows downloads there only to people who are signed in. Files are deleted after 30 days.
- **From the maintainer,** if you have no GitHub account.
- **A release** on the [releases page](https://github.com/RemDee13/NimbTray/releases).

The file `SHA256SUMS`, in a test build `SHA256SUMS-windows.txt`, holds the checksums. To compare them, open the folder in Terminal and run this command:

```powershell
Get-FileHash .\NimbTray-*-windows-x64*
```

## 2. Start

**Installer:** start it. It installs NimbTray only for you, must not ask for administrator rights, and offers to start NimbTray at the end. Later you find NimbTray in the Start menu.

**Archive:** right-click it, choose **Extract All**, and start `NimbTray.exe` in the new folder.

The program is not signed, because a certificate costs money. Windows may therefore warn you:

| Where | What you see | What to do |
|---|---|---|
| Browser | The file is not commonly downloaded | Open the menu of the download and choose **Keep** |
| SmartScreen | Windows protected your PC | **More info**, then **Run anyway** |
| Smart App Control | The app was blocked, without a button to go on | Stop here and tell us. Do not turn the protection off for NimbTray |
| Windows Security | A threat was found | Stop here. Send the name of the threat from **Protection history** |

Please do not switch off any protection and do not add exclusions.

Look for a small capsule at the top centre of the main display. A click on it opens the panel. NimbTray also has an icon next to the clock, perhaps behind the small arrow there. To quit, right-click that icon, or open the settings from the panel and choose **Quit NimbTray**.

**If nothing appears,** open the folder in Terminal, run the command below, wait a few seconds and send us `error.txt`. Look into the file first, because it can contain your user name.

```powershell
Start-Process .\NimbTray.exe -RedirectStandardError error.txt -Wait
```

## 3. Try it

Go through the [checklist](testing.md#windows-checklist-for-external-testers). Skip what your computer does not have, such as a second display.

With the installer, please also try: start it again while NimbTray runs. NimbTray should close, and your settings should still be there afterwards.

## 4. Send back

1. Name of the downloaded file and the number of the run, such as `#12`.
2. Windows version and build. Press `Win+R` and run `winver`.
3. Laptop or desktop, processor, and for every display its resolution and scaling.
4. For every item of the checklist: works, does not work, or not tried. A few words on what happened.
5. Screenshots of everything that looks wrong.

Hide private content in screenshots first: clipboard entries, notes, names of files and projects, account details. The easiest way to report is a [bug report](https://github.com/RemDee13/NimbTray/issues/new?template=bug_report.yml) for each problem. It is public. You can also send everything to the maintainer directly.

## 5. Remove

**Installed:** Settings → Apps → Installed apps → NimbTray → **Uninstall**. It asks whether to delete your settings and history as well. Tell us whether both answers did what they said.

**Archive:** quit NimbTray and delete the extracted folder. Settings are in `%APPDATA%\NimbTray`, clipboard history, shelf and notes in `%LOCALAPPDATA%\NimbTray`. Delete both folders if you do not need them.
