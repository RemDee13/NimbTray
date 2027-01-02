# Releasing

Versions follow SemVer. Tags look like `v0.1.0`.

## Packages

| File of a release | For | First start |
|---|---|---|
| `NimbTray-…-macos-universal.dmg` | Everybody with a Mac | Not notarized. After the blocked first start: System Settings → Privacy & Security → Open Anyway |
| `NimbTray-…-windows-x64-setup.exe` | Windows | SmartScreen may warn: More info → Run anyway |
| `NimbTray-…-windows-x64.zip` | Windows without installing | The same |
| `NimbTray-…-macos-apple-silicon.zip`, `…-macos-intel.zip` | The [updater](updates.md) and npm | No question, because no browser downloaded them |
| `update.toml`, `update.toml.minisig` | The updater | |
| `SHA256SUMS` | Checking a download | |

For Linux there are `NimbTray-…-linux-x64.AppImage` and `NimbTray-…-linux-x64.deb`, see [Linux](linux.md#packages). The workflow makes them only when it is started by hand, and a release does not have them yet. `cargo xtask sign` takes the AppImage into `update.toml` if it is there. The names stay as they are: npm, Homebrew, the updater and software catalogues look for them, and they expect one installer for each system.

We never ask users to turn off Gatekeeper or SmartScreen for the whole system.

### How they are made

Every task writes into `dist/`, and nothing publishes anything.

| Task | Result |
|---|---|
| `cargo xtask package [target]` | One archive with a checksum. It contains `LICENSE.txt` and `THIRD-PARTY.md`, on macOS inside the app |
| `cargo xtask dmg` | The disk image. Two packages, for Apple silicon and Intel, become one universal app |
| `cargo xtask package x86_64-unknown-linux-gnu` | On Ubuntu 22.04: the AppImage and the `.deb`. Needs `mksquashfs` and `dpkg-deb`, and downloads the beginning of the AppImage once |
| `cargo xtask installer` | The Windows installer. Needs Inno Setup 6, which is a part of the runners on GitHub |
| `cargo xtask npm` | The npm packages: a small one with the command, and one with the program for each system |
| `cargo xtask cask` | The file for our Homebrew tap, with the checksum of the disk image |
| `cargo xtask sign FOLDER` | Signs the packages of a draft and writes `update.toml` |

- **No private folders:** a compiler writes the paths of source files into a program. The task replaces the home folder and the folder of the repository, then searches every file of the package for both and for the folder of the user name. If anything is found, there is no package.
- **macOS signature:** our [own certificate](updates.md#the-macos-certificate), so that granted permissions survive an update, and the hardened runtime. macOS then refuses to load foreign code into the program, for example through `DYLD_INSERT_LIBRARIES`. The entitlements are in `assets/macos/entitlements.plist`. There is one, for the calendars: without it the hardened runtime refuses them and macOS does not even ask. A new feature may need another one, for example for the microphone or for controlling other apps, so try new features in a package and not only in a development build. Without `NIMBTRAY_SIGN_AS` the signature is ad hoc.
- **Window of the disk image:** the picture is `assets/dmg/window.svg`, and `xtask/src/ds_store.rs` writes the places of the icons, so no Finder has to be controlled for it. Finder writes the names in black in both appearances, therefore they lie on light fields.
- **Icon:** `assets/icon/nimbtray.svg`, and `nimbtray-small.svg` for sizes up to 32 points. The `.icns`, `.ico` and `.png` files are drawn from them and only change together with them.
- **Windows installer:** for one user, without administrator rights. Its identifier in `packaging/windows/nimbtray.iss` must never change, otherwise a new version is installed beside the old one. Removing NimbTray asks whether to delete settings and history, and keeps them if nobody answers.

The [Packages](../.github/workflows/packages.yml) workflow does all of this on GitHub. Started by hand, it keeps the files for 30 days for [testers](windows-testing.md). For a version tag it also attests that GitHub built the files from this repository, and prepares a **draft** release. The text comes from [CHANGELOG.md](../CHANGELOG.md) and `packaging/release-notes.md`.

Antivirus programs can flag unsigned builds by mistake. Scan every Windows build before publishing, report false alarms to Microsoft, and do not tell users to add exclusions.

## Once, before the first release

Only the maintainer can do these, because they need accounts, passwords or keys.

1. **Certificate:** two secrets of the repository, `MACOS_CERTIFICATE` with the `.p12` file in base64 and `MACOS_CERTIFICATE_PASSWORD`. Without them a tag builds nothing.
2. **Copies of the keys:** `update.key`, `macos.p12` and all passwords into the password manager, `spare.key` to a USB stick. Losing the certificate would reset users' permissions, and losing both update keys would end updates.
3. **Homebrew:** a public repository `homebrew-tap`, with a deploy key that may write. Its private half is the secret `HOMEBREW_TAP_KEY` of this repository and nowhere else.
4. **npm:** an account with two-factor authentication.

## Steps

1. Version updated in `Cargo.toml`, with a part of its own in [CHANGELOG.md](../CHANGELOG.md) and in the Russian [ru.md](../crates/nimb-app/news/ru.md). The app shows these lines after the update, so write them for users. Every version has up to three blocks in this order: `### Added`, `### Removed`, `### Fixed`, in Russian `### Добавлено`, `### Убрано`, `### Исправлено`. A block without lines is left out. A test compares both files, the blocks and the version.
2. CI green, full layout matrix passed.
3. Budgets measured and written to [performance.md](performance.md).
4. macOS checklist passed. Windows checklist passed by a tester, or the changelog names what was not tried there.
5. Tag pushed by the maintainer. It must match the version in `Cargo.toml`. CI builds the packages into a draft release and never publishes it.
   The languages for translations are in a release of their own, `languages-1`. The [Languages](../.github/workflows/languages.yml) workflow makes its draft, started by hand, only when the models have changed. It then needs a new name in `languages.txt`, and it has to be public before the version that names it. It is a pre-release, so that the update check, Homebrew and npm pass it by.
   The model for descriptions is in `models-1` in the same way, but its files are made on the computer of the maintainer, because that takes the packages `onnx`, `onnx_ir` and `onnxruntime`. `packaging/model/model.py pack` writes them and the list in `model.txt`. The sums in that list belong to exactly these files, so the release gets them and no others. The second line downloads them as the program does and asks for colours:

   ```sh
   python3 -I packaging/model/model.py pack <folder with the model> dist/model
   NIMBTRAY_MODELS="file://$PWD/dist/model/" cargo test --release -p nimb-describe the_model_knows_colours -- --ignored
   gh release create models-1 --draft --prerelease --latest=false --title "Model for descriptions" --notes-file packaging/model/notes.md dist/model/describe-*.gz
   ```

6. **Try the draft:** download it, install from the disk image and start it.

   ```sh
   gh release download v0.4.1 --dir dist/release
   ```

7. **Sign it for the updater.** Minisign asks twice for the password of the update key.

   ```sh
   cargo xtask sign dist/release
   ```

   ```sh
   gh release upload v0.4.1 dist/release/update.toml dist/release/update.toml.minisig
   ```

8. **Publish the draft.** Releases are immutable: afterwards no file can be added or exchanged, and a mistake needs a higher version.
9. **README:** check that the section about installing, the measured numbers and the table of platforms still match.
10. **npm:** publishes itself with the [npm](../.github/workflows/npm.yml) workflow, see below for the first time.
11. **Homebrew:** publishes itself with the [Homebrew](../.github/workflows/homebrew.yml) workflow. If it failed, start it again by hand on `main`, as long as the version there is still the released one. By hand without it: `cargo xtask cask` with the published disk image in `dist/`, then put `dist/nimbtray.rb` into the folder `Casks` of the tap.

### The number of downloads

The [Downloads](../.github/workflows/downloads.yml) workflow counts the disk images and the installers of all releases once a day and writes the number into the branch `badges`, where the badge of the README takes it. GitHub's own total would also count `update.toml`, which every running copy asks for once a day. The number holds downloads, not people: Homebrew and our own checks are in it, npm and updates are not.

### npm for the first time

npm lets a package trust a workflow only after the package exists. So the first version is published by hand, from the archives of the release unpacked into `dist/`:

1. `cargo xtask npm`, then `npm login`, then `npm publish --access public` in every folder of `dist/npm`, `nimbtray` last. npm refused the name `nimbtray-win32-x64` as spam, so the program for Windows is `@remdee1396/nimbtray-win32-x64`.
2. For each of the four packages, with npm 11.15 or newer: `npm trust github NAME --file npm.yml --repo RemDee13/NimbTray --allow-publish`. The page Settings → Trusted publisher on npmjs.com does the same.
3. The variable `NPM_PUBLISH` with the value `true` in the repository. From the next release on, no password or token is needed. A run that failed can be started again: it leaves out what is on npm already.

### Rustyard

`packaging/rustyard/nimbtray.toml` is the entry for the catalogue. It can be proposed there once the release is public, because the catalogue reads the files of the newest release.
