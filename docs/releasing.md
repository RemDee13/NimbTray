# Releasing

Versions follow SemVer. Tags look like `v0.1.0`.

## Packages

| OS | Package | First-launch note |
|---|---|---|
| macOS | `.dmg`, own Homebrew tap | Not notarized. After the blocked first launch: System Settings → Privacy & Security → Open Anyway |
| Windows | `.zip` first, installer later | SmartScreen may warn: More info → Run anyway |
| Linux (0.5) | AppImage, `.deb` | none |

Each release includes `SHA256SUMS`. We never ask users to turn off Gatekeeper or SmartScreen for the whole system.

Antivirus programs can flag unsigned builds by mistake. Scan every Windows build before publishing, report false alarms to Microsoft, and do not tell users to add exclusions.

## Steps

1. Changelog and version updated.
2. CI green, full layout matrix passed.
3. Budgets measured and written to [performance.md](performance.md).
4. macOS checklist passed. Windows checklist passed by a tester, or the build is marked beta.
5. Tag pushed by the maintainer. CI builds the packages into a **draft** release.
6. Maintainer installs from the draft, then publishes it.

The macOS signing certificate lives in GitHub Actions secrets, with an offline backup. Losing it would reset users' permissions.
