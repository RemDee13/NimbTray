# Releasing

Versions follow SemVer. Tags look like `v0.1.0`.

## Packages

| OS | Package | First-launch note |
|---|---|---|
| macOS | `.zip` for Apple silicon and for Intel first, `.dmg` and own Homebrew tap later | Not notarized. After the blocked first launch: System Settings → Privacy & Security → Open Anyway |
| Windows | `.zip` first, installer later | SmartScreen may warn: More info → Run anyway |
| Linux (0.5) | AppImage, `.deb` | none |

`cargo xtask package [target]` builds a package into `dist/`, together with a file that holds its checksum. Every package contains `LICENSE.txt` and `THIRD-PARTY.md`.

- **No private folders:** a compiler writes the paths of source files into a program. The task replaces the home folder and the folder of the repository, then searches every file of the package for both and for the folder of the user name. If anything is found, there is no package.
- **macOS signature:** ad hoc for now, with the hardened runtime. macOS then refuses to load foreign code into the program, for example through `DYLD_INSERT_LIBRARIES`. The program needs no entitlements. A new feature may need one, for example for the microphone or for controlling other apps, so try new features in a package and not only in a development build.

The [Packages](../.github/workflows/packages.yml) workflow runs it on GitHub for every system. Started by hand, it keeps the packages for 30 days for [testers](windows-testing.md). For a version tag it prepares a draft release.

Each release includes `SHA256SUMS`. We never ask users to turn off Gatekeeper or SmartScreen for the whole system.

Antivirus programs can flag unsigned builds by mistake. Scan every Windows build before publishing, report false alarms to Microsoft, and do not tell users to add exclusions.

## Steps

1. Version updated, with a part of its own in [CHANGELOG.md](../CHANGELOG.md) and in the Russian [ru.md](../crates/nimb-app/news/ru.md). The app shows these lines after the update, so write them for users. A test compares both files and the version.
2. CI green, full layout matrix passed.
3. Budgets measured and written to [performance.md](performance.md).
4. macOS checklist passed. Windows checklist passed by a tester, or the build is marked beta.
5. Tag pushed by the maintainer. It must match the version in `Cargo.toml`. CI builds the packages into a **draft** release and never publishes it.
6. Maintainer installs from the draft, then publishes it.

Once there is a macOS signing certificate, it lives in GitHub Actions secrets, with an offline backup. Losing it would reset users' permissions.
