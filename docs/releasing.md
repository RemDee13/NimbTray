# Releasing

Versions follow SemVer. Tags look like `v0.1.0`.

## Packages

| OS | Package | First-launch note |
|---|---|---|
| macOS | `.zip` for Apple silicon and for Intel first, `.dmg` and own Homebrew tap later | Not notarized. After the blocked first launch: System Settings → Privacy & Security → Open Anyway |
| Windows | `.zip` first, installer later | SmartScreen may warn: More info → Run anyway |
| Linux (0.5) | AppImage, `.deb` | none |

`cargo xtask package [target]` builds a package into `dist/`, together with a file that holds its checksum. Every package contains `LICENSE.txt` and `THIRD-PARTY.md`. macOS packages are signed ad hoc for now.

The [Packages](../.github/workflows/packages.yml) workflow runs it on GitHub for every system. Started by hand, it keeps the packages for 30 days for [testers](windows-testing.md). For a version tag it prepares a draft release.

Each release includes `SHA256SUMS`. We never ask users to turn off Gatekeeper or SmartScreen for the whole system.

Antivirus programs can flag unsigned builds by mistake. Scan every Windows build before publishing, report false alarms to Microsoft, and do not tell users to add exclusions.

## Steps

1. Changelog and version updated.
2. CI green, full layout matrix passed.
3. Budgets measured and written to [performance.md](performance.md).
4. macOS checklist passed. Windows checklist passed by a tester, or the build is marked beta.
5. Tag pushed by the maintainer. It must match the version in `Cargo.toml`. CI builds the packages into a **draft** release and never publishes it.
6. Maintainer installs from the draft, then publishes it.

Once there is a macOS signing certificate, it lives in GitHub Actions secrets, with an offline backup. Losing it would reset users' permissions.
