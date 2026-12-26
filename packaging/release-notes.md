
## Which file

| Your computer | File |
|---|---|
| Mac, macOS 14 or newer | `NimbTray-{version}-macos-universal.dmg` |
| Windows 10 22H2 or 11, 64-bit | `NimbTray-{version}-windows-x64-setup.exe` |
| Windows without installing | `NimbTray-{version}-windows-x64.zip` |

The two macOS archives are for updates and package managers.

**First start.** NimbTray is not registered with Apple or Microsoft, because that costs money every year. Both systems therefore ask once:

- **macOS:** open NimbTray, close the message, then choose **System Settings → Privacy & Security → Open Anyway**.
- **Windows:** in the SmartScreen window choose **More info**, then **Run anyway**.

**Check a file:** its SHA-256 is in `SHA256SUMS`. `gh attestation verify <file> --repo RemDee13/NimbTray` shows that GitHub built it from this repository.
