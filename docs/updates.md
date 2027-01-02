# Updates

**Status: works on macOS since 0.1.1.** On 2026-12-27 a copy of the released 0.1.0 replaced itself with 0.1.1 from the public release in 3 s, with its settings, its notes and the same identity for macOS. On the same day the maintainer's copy in `/Applications` did it with one press: the settings were not touched, keep awake went on, and the permission for the volume keys was kept. The code is in `crates/nimb-update`. What the maintainer has decided is under [Decisions](#decisions).

NimbTray looks for a new version at most once a day and says so. One press installs it, if NimbTray came from our own DMG or installer. Homebrew and npm have their own way to update, so there NimbTray only shows the command.

The program that replaces a version is always the **old** one. What 0.1.0 cannot do, no later version can add for the people who have it. The list for 0.1.0 is [below](#what-010-must-contain).

## Who replaces what

| Installed from | How NimbTray knows | A new version |
|---|---|---|
| DMG, macOS | `NimbTray.app` is in a folder that the user may write to, and no row below fits | NimbTray replaces itself |
| Installer, Windows | The uninstall entry of the current user names the folder of the program, and the user may write there | NimbTray replaces its program, see [Windows](#windows) |
| Zip, Windows | Both texts of the archive are beside the program, and the user may write there | The same |
| AppImage, Linux | The program runs from the image that `APPDIR` names, and the user may write the file that `APPIMAGE` names and its folder | NimbTray replaces the file, see [Linux](#linux) |
| Homebrew | A folder `Caskroom/nimbtray` in `/opt/homebrew` or `/usr/local` | Shows `brew upgrade nimbtray` |
| npm | `node_modules` is part of the path | Shows `npm install --global nimbtray@latest` |
| `.deb` and other Linux packages, a build from source, anything unknown | None of the above | Opens the release page |

The safe answer is the last row. NimbTray replaces files only where it is sure that they are its own.

Two cases on macOS cannot be updated in place, and NimbTray then opens the release page:

- The app was never moved out of the DMG or the downloads folder. macOS runs such a copy from a hidden read-only folder.
- The app belongs to another user of the computer. NimbTray never asks for an administrator password.

## Check

- **When:** the panel opens, and the last check was more than 24 hours ago by the wall clock. A check that failed counts too. "Check now" in the settings under "General" asks at once.
- **No resident updater.** NimbTray itself looks when the panel opens and, for somebody who does not open it, once an hour whether a day has passed. That is one small file on the disk, and the network is asked once a day at most.
- **A dot in the icon** says that there is a new version: the halo in the menu bar opens at its upper right end, and a dot of the accent stands in the gap. It goes with the update. A screen reader says it too.
- **How:** the `curl` that macOS and Windows include, started once and stopped after 20 seconds at most. Only `https`, also after a redirect, and never more than 64 KB.
- **What it asks for:** `https://github.com/RemDee13/NimbTray/releases/latest/download/update.toml`. GitHub leads this address to the newest published release. Drafts and [prereleases do not count](https://docs.github.com/en/rest/releases/releases).
- **Cost:** 0.3 to 0.9 s and 4.7 MB of memory for the helper, measured on 2026-12-26 with a file of 2 KB in another project's release.

`curl` starts with `-q` and without the user's environment, so a personal `.curlrc` cannot change the request. The price: a proxy from the system settings is not used. Where a proxy is required, the check fails and the release page is the way.

### Why this and not something else

| Option | Verdict |
|---|---|
| A small file in the release | **Chosen.** We can sign it, and nobody needs a server |
| GitHub Releases API | Its answer cannot carry our signature, and it allows [60 requests an hour](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api) for everybody behind one address |
| `curl` of the system | **Chosen.** Sends three headers that we can name, works alike on both systems, and no network code stays in our memory |
| Network classes of the system | Would follow the proxy settings, but add the language and the system version to a request unless every header is replaced, and need separate code per system |
| An HTTP crate | Large, and a new dependency for one request a day |
| Sparkle and similar frameworks | One system each, a framework inside the app, and an installer of their own. Too much for a file that is swapped |

## What goes out

A check sends the address of the file, `User-Agent: NimbTray`, `Accept: */*`, and nothing else. No version, no system, no language, no number that identifies anyone. Cookies that GitHub sets are dropped.

- **GitHub** and its download server `release-assets.githubusercontent.com` see the IP address and the time, like with every download. We cannot see either.
- **Everybody** can see how often a file of a release was downloaded, because GitHub counts it publicly. This is only a total.
- **Installing** asks for one more file. Its name contains the system and the processor type.

## The file `update.toml`

```toml
format = 1
version = "0.1.1"

[packages.macos-apple-silicon]
file = "NimbTray-0.1.1-macos-apple-silicon.zip"
size = 9000000
system = "14.0"
signature = """
(minisign signature of the package)
"""
```

- **Packages** have the names `macos-apple-silicon`, `macos-intel`, `windows-x64` and `linux-x64`. Every program knows only its own name and takes the file name from here, so files can be renamed or merged into a universal one later.
- **`system`** is the oldest version of macOS or Windows that can run the package, and on Linux that of the C library. On an older one the update is not offered.
- **The address** is built by the program: our repository, the version, the file name. The file cannot send it anywhere else, and a file name with a slash is refused.
- **macOS and Windows take the zip,** not the DMG and not the installer. It needs no mounting and runs nothing. Every release therefore has both.
- **Unknown fields** are skipped. A higher `format` means: open the release page.

## Signature

An ad hoc signature on macOS and an unsigned program on Windows prove nothing about the author. So everything hangs on our own signature:

1. `update.toml.minisig` holds the signature of `update.toml`. It is downloaded only when `update.toml` differs from the last one that was accepted.
2. The signature is checked with a public key inside the program, **before the file is read**.
3. The version must be higher than the running one. An old release with a valid signature therefore cannot come back.
4. The package is downloaded into our private data folder, on Windows into the hidden folder beside the program, at most as large as `size` says, and its own signature is checked **before it is unpacked**.
5. Any doubt stops the update and deletes the download. There is no "install anyway".

**Format:** [minisign](https://jedisct1.github.io/minisign/) with Ed25519 keys, which its current version makes only with `-E`. Anybody can check `update.toml` by hand with the same tool.

**Two keys are built in,** a working one and a spare one that has never been used. Both are made once, before 0.1.0, with the commands [below](#making-the-keys). If the working key is lost or stolen, the next version is signed with the spare one and brings a new pair. With one key, losing it would cut off every installed copy.

**The private keys never go to GitHub.** The maintainer signs a draft on their own computer. Somebody who takes over the GitHub account or a workflow can then still not reach installed copies.

### What it does not cover

- **First downloads.** Whoever controls the GitHub account can put a false DMG on the release page. Only installed copies check signatures.
- **Hidden versions.** Somebody who can disturb the connection can keep the news away. The program cannot tell this from a quiet month.
- **Programs that already run as the user.** They can replace NimbTray without any update.

## Installing on macOS

1. Unpack into the hidden folder `.NimbTray-update` beside the app, because only then can the two trade places in one step.
2. Look at the new app: signature intact and our bundle identifier. Start it once with `--version`, which shows that it runs on this system at all and is the version that `update.toml` names.
3. Close the panel, stop all modules and give the lock file back.
4. Swap the two apps with one system call, `renamex_np` with `RENAME_SWAP`. There is no moment without an app, and no file of the running program is overwritten.
5. Let the system start the new app with `--after-update`. The old process waits, without a window.
6. The new version writes the file `update-handover` into the data folder: its process number and `started` as the very first thing, then its number and `running` once its island is on the screen, the event loop runs and the modules are started. The old process sees it, deletes the old app and ends.
7. **No sign after 30 seconds,** or the new process has ended: the old process stops the new one, swaps the apps back and starts the old app again. This version is not installed by itself any more, only after a press.

Until the sign is written, the new version gives no stored file a new form. Otherwise the old version could not read its own data after a rollback. What is new is shown only after the sign.

The rollback covers the first start after an update. A version that breaks a day later is replaced by the next version or by hand.

A running countdown and keep awake go on in the new version, with the same end. An automatic installation waits for a closed panel, and for somebody to see a countdown that has just finished.

### Tried on 2026-12-26

A test app of a few kilobytes, ad hoc signed with the hardened runtime, on macOS 27.2.1 with Apple silicon, in a temporary folder:

- A script fetched the new version with `curl` and unpacked it. The app then swapped itself for it, started it and saw its sign. macOS blocked nothing, and the signature was still intact after the swap.
- With a new version that ended at once, `open` still reported success. Only the missing sign gave it away, and the swap back worked.

Then with NimbTray itself, two builds that differ only in the version, in a temporary folder and with a server on the same computer:

| The new version | What happened |
|---|---|
| Works | Found, downloaded, checked, swapped and running 4 s after the start of the old one. The old process ended, and nothing was left over |
| Ends at once | After 30 s the old version was back and running. It remembered the version that failed |
| Hangs | After 30 s the old version stopped it and was back |

The signature of the app was intact in all three cases.

**Not tried:** the folder `/Applications`, and an app that was downloaded with a browser and allowed by hand. Since macOS 13 the system guards apps against changes by programs of other developers. Apple says that apps [of the same team](https://developer.apple.com/videos/play/wwdc2022/10096/) may update each other, and says nothing about apps without a team, which ours is. If macOS refuses the swap, nothing has changed yet. The old version starts again, does not try this one by itself any more, and offers the release page.

## What an ad hoc signed app loses

| | After an update |
|---|---|
| **Granted permissions** | **Lost.** For macOS every ad hoc build is a different program: its identity is the hash of that one build. In our trial with the microphone, macOS treated the new version as one that had never asked. Other permissions follow [the same rule](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements), but we have not tried each of them |
| Which ones this means | In 0.1.0 "Paste from Other Apps", for the clipboard history. Later also Accessibility, Screen Recording, audio and others from the [list](privacy.md#why-macos-may-ask) |
| **Quarantine** | Not there. Browsers mark downloads, `curl` does not. The new version starts without another "Open Anyway" |
| What that means | macOS does not ask about the new version. Our signature is the only check, so it must never be skipped |
| Settings, history, shelf, notes | Stay. They are in the data folder, not in the app |
| Start with the system | Should stay: macOS and Windows remember the place and the identity, and both are the same. To be tried with the first update |

**With Homebrew it is worse.** Homebrew marks downloads like a browser. It carries the user's approval over to a new version only if the identity is the same, which we read in the source of Homebrew 7.0.21. With ad hoc signatures it never is, so macOS will probably block NimbTray after every `brew upgrade` until the user allows it again.

**The way out is a certificate that we make ourselves.** It is free. The identity is then our identifier plus this certificate, and stays the same in every version. It does not replace notarization: the first start still needs "Open Anyway". If it came only after 0.1.0, everybody would lose the permissions once more at that update.

Tried on 2026-12-26 with a throwaway certificate, which is deleted again:

- Two different builds had the same identity, and the second one met the identity of the first. A copy with the same identifier but another signature did not.
- macOS did not have to trust the certificate for signing.
- The system Perl loads a library signed this way, as it does today with an ad hoc signature. Our media helper depends on that. We tried a small library, not the helper itself.
- **Granted permissions survive.** The user allowed the microphone for the first version of a test app. The second version had it without a question. The same test with ad hoc signatures lost it.
- **Accessibility survives as well.** On 2026-12-26 a newer build replaced the older one in `/Applications` by hand. It took the volume and brightness keys at once, with the permission of the older one.

We do not use the shortcut of an ad hoc signature with a fixed identity that names only our identifier. It would keep the permissions too, but any program could call itself the same and receive them.

## Windows

**Status: built on 2027-01-01, on for everybody since 2027-01-02, in releases since 0.5.0.** It has worked in the [trials on Windows](#trials-on-windows), and not yet on the computer of a user. Versions up to 0.4.2 only open the release page. So the first version with it is still installed by hand, and the one after that is the first that comes by itself.

NimbTray replaces its own program, as on macOS. **No installer runs.** The program is one file with two texts beside it, and the zip with them is already a part of every release and of the signed list. An installer would be a second program that an antivirus program can stop half way, and whether it puts the old version back after that is up to the installer. The way back with one file is ours alone.

1. Make the hidden folder `.NimbTray-update` beside the program. Only inside one disk a file moves in one step.
2. Download the zip into it, check size and signature, and unpack it with `tar.exe` of Windows. The archive goes in through the input of that tool, because it cannot read every user name in its arguments.
3. Write the new program to the disk, then start it once with `--version`. Here Windows or an antivirus program says no if it ever does, and nothing has been replaced yet.
4. Close the panel, stop all modules and give the lock back.
5. Move the running `NimbTray.exe` into the hidden folder and the new one to its place. Windows allows a running program to be moved, but not to be overwritten. Each move is tried for 10 s, because an antivirus program may hold a file for a moment.
6. Start the new version with `--after-update` and wait for its [sign](#installing-on-macos), up to 60 s. That is longer than on macOS, because the first start of an unknown program can wait for a scan.
7. **With the sign,** the old version moves the two texts to their place and ends. The new one removes the hidden folder and writes its version into the list of installed programs, if the entry there names its folder.
8. **Without it,** or when the new version has ended or cannot start, the old version stops it, moves everything back, remembers the version and starts again. It does not install this version by itself any more.

The name and the place of the program stay the same, so the shortcut, the start with the system and the notification area notice nothing.

- **The way back keeps trying.** If the old program cannot be moved back, it is copied. If that fails too, it starts from the hidden folder, and nothing is removed.
- **After a power cut** the hidden folder is removed by the next version that has started completely. Between the two moves of step 5, a few milliseconds, there is no program in its place. Then, and if the new version has never shown that it runs, the installer has to be started by hand.
- **Never replaced:** a program in a folder of `scoop`, `chocolatey`, `WinGet` or `WindowsApps`, one that runs from the folder for temporary files, for example from inside the archive, and one in a folder that only an administrator may change. NimbTray does not ask for administrator rights.
- **An automatic update also waits** for the end of a game, a film or a presentation in full screen.
- **Keep awake** goes on while the versions change, because the old process holds it until it ends.
- **SmartScreen** looks at files that a browser has marked. `curl` does not mark them, so we expect no question.
- **Smart App Control** and antivirus programs also judge [unmarked programs](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview) and may refuse an unsigned one. The row then says "Blocked by Windows" and has the button for the release page. We tell nobody to switch anything off.

### Trials on Windows

The job "Update" in [Windows trial](../.github/workflows/windows-trial.yml), started by hand, builds this branch twice, with its own version and with the next one. Both accept only a key that was made for this one run, and only from a server on the same machine. Nothing is published.

`crates/nimb-update/examples/windows_update.rs` then goes through these cases and looks at the files, the running programs and the registry after each of them:

| Case | What has to happen |
|---|---|
| Unpacked zip, in a path with a space and Cyrillic letters | The new version runs, nothing is left over |
| Installed, automatic update | The same, with the new version in the list of installed programs. Shortcut, start with the system and settings are as before, and it can be removed |
| A version that ends at once, and one that hangs | The old version is back and remembers it |
| Another program holds the file | The old version goes on |
| A list with another signature, a damaged package | Nothing is unpacked |
| A folder that the user may not change | Nothing is downloaded |
| Leftovers after a power cut | The next start removes them |

**Tried on 2027-01-01** on Windows Server 2025 of GitHub, from 0.4.2 to a trial 0.4.3: [all of them worked](https://github.com/RemDee13/NimbTray/actions/runs/53203934451). The whole case took 7 s for the unpacked copy and 10 s for the installed one, with the first start and all the looks at it, 6 s for the version that ended at once and 65 s for the one that hung. The update was started with the option `--update` and by the automatic one, nobody pressed the button. The power cut was only imitated, with its leftovers. Nobody has seen it on a computer of their own yet.

If all of them work, the job keeps a folder for a tester: the same program without an argument leads through an update that works and one that does not, and writes `report.txt`.

**Cannot be tried on GitHub:** Smart App Control, SmartScreen and the antivirus programs that people have, a sleeping computer and a real power cut.

## Linux

An AppImage is one file, so it goes the way of [Windows](#windows), with the same code and these differences:

1. The download is the program itself. Nothing is unpacked, and it gets the rights of the old file.
2. It is started once with `--version`, before anything is replaced. That shows that the system can mount and run it.
3. The old file gets a second name in `.NimbTray-update`, then the new one takes its place in one step. There is no moment without a program.
4. The new version has 60 s for its sign. Without it, it is stopped with everything that it has started, and the old file takes its place again.
5. With the sign, the old version ends and the new one removes the hidden folder.

- **The name of the file stays,** also when it contains a version, because the start with the system and shortcuts of the desktop know it.
- **The old image is let go.** What a program has open goes along to every program that it starts, and the image of an AppImage stays mounted as long as somebody has it open. NimbTray keeps these files to itself. Otherwise every update would leave the version before it in the memory. Only its own helper that [lets programs go again](performance.md) after a crash gets them.
- **Not replaced:** a file that only an administrator may change, everything that is not an AppImage, and a NimbTray that was started by another AppImage, for example by a terminal.
- **`curl`** is asked for under `/usr/bin/curl`. Without it the row in the settings says "curl is not installed".
- **A `.deb`** is left to the package manager. When it replaces the program while NimbTray runs, the running version goes on and starts its helpers from its own file, which Linux keeps until then.

## Settings and interface

| | |
|---|---|
| **Check for updates** | Switch in General, on. When it is off, NimbTray asks GitHub only after a press on the menu entry |
| **Update automatically** | Switch in General, off. Shown only where NimbTray can replace itself |
| New version | One line in General: "New version 0.1.1" with "Install", or the command with a copy button. The menu has "Update to 0.1.1". The island shows nothing |
| Problems | "No answer from GitHub", "The update is not genuine", "Could not be installed", "Blocked by Windows", each with a button for the release page |

The time of the last check, the version that did not start, and the last accepted `update.toml` are kept in `updates.toml` in the data folder.

## What 0.1.0 must contain

Without these, 0.1.0 cannot get to 0.1.1 by itself:

- [x] Both public keys. They cannot be added later.
- [x] Check, signature, comparison of versions, and the notice.
- [x] macOS: replace, wait for the sign, roll back.
- [x] `--version` and `--after-update`. **Every later version has to understand both** and write the same sign, because the old version starts it.
- [x] In the release: `update.toml`, `update.toml.minisig`, and the zip files beside the DMG.
- [ ] Names that never change: the repository, `update.toml`, the package names, the bundle identifier `io.github.remdee13.nimbtray`, the application identifier of the Windows installer.
- [x] The lock is given back before the new version starts.
- [x] The Windows installer runs silently and does not refuse because NimbTray is running. Tried on GitHub, not on a computer of a user.

Good to have in 0.1.0, because older versions cannot be repaired afterwards:

- [x] **Settings from a newer version.** One unknown value, such as a new theme, costs only that value. The file is kept as `settings.toml.bak`.
- [x] **A stable identity on macOS,** see [decision 2](#decisions).

If time runs short, the first two points and the release files are the part that cannot wait. 0.1.0 then opens the release page, and people replace the app once by hand.

### Tests before 0.1.0

- Wrong signature, cut-off file, unknown key, older version, same version, too large file, foreign file name: nothing is replaced. These run on every system, with files that were signed once by a key that is deleted.
- A real package updates to a higher test version from a server on the same computer. Only a build with `NIMBTRAY_TRIAL_UPDATES` uses another address and key, and `cargo xtask package` removes this variable. The option `--update` presses the button.
- The same with a version that ends at once, and with one that hangs.
- The app in `/Applications`, downloaded with a browser and allowed by hand.
- Clipboard permission before and after the update.

## Steps of a release

These come on top of the steps in [Releasing](releasing.md#steps). Only the maintainer can do 2 and 3.

1. The workflow builds the packages into a draft release.
2. Download the draft, install from it, then sign: `cargo xtask sign` lets minisign sign every package, writes `update.toml` and has it signed too. Minisign asks twice for the password of the key.
3. Upload `update.toml` and `update.toml.minisig` to the draft, then publish. From this moment installed copies see the version.
4. Check that GitHub has updated npm and the Homebrew tap right after, because their users see the notice at the same time.

A bad release is not taken back, because copies that have it do not go down again. Publish a higher version.

## Making the keys

Once, by the maintainer, on their own Mac. Minisign asks for a password for each key. Nobody else needs these files or passwords.

```sh
brew install minisign
minisign -G -E -p ~/NimbTray-keys/update.pub -s ~/NimbTray-keys/update.key
minisign -G -E -p ~/NimbTray-keys/spare.pub -s ~/NimbTray-keys/spare.key
```

- The two `.pub` files are public and go into the program. Made on 2026-12-26:
  - working key: `RWQOntxP+rwt0sCneIN+BRUFMWMWA4mbhP4LbgUnh1Q+/XoF8riW93tJ`
  - spare key: `RWTINrTqbwh815Jmy9ntEYfggXaGBcILMptfq8zS90ReWBV0XTyH9Yxq`
- `update.key` stays on this Mac, with a copy in the password manager. `spare.key` goes to another place, for example a USB stick, and is then deleted from the Mac.
- A lost password cannot be recovered. That is what the spare key is for.

### The macOS certificate

Made on 2026-12-26, valid until 2046-12-21. It is not in the repository. The file and its password are with the maintainer and become two secrets of the GitHub repository together with the release workflow. Everybody can compare the certificate of a downloaded app with this SHA-256 fingerprint:

```text
DF:33:B7:55:E0:C3:8B:41:2B:69:3A:4B:95:17:84:70:65:66:28:E6:0D:45:1F:BC:77:59:6F:91:CC:9B:93:FB
```

It must not be replaced without need: a new certificate is a new identity, and everybody loses the granted permissions once.

## Decisions

Made by the maintainer on 2026-12-26:

1. **Two key pairs for updates,** made by the maintainer, protected by passwords, never on GitHub.
2. **Our own certificate for the macOS app,** from 0.1.0 on. The trial has shown that granted permissions survive. It has to be a secret of the GitHub repository, because packages are built there. Somebody who steals it could imitate our identity towards macOS, but could not sign updates.
3. **`minisign-verify` as a new dependency,** in the fixed version 0.3.2. The other way was the cryptography of each system: separate unsafe code for every system, and on Windows nobody could try it.
4. **The check is on from the start,** with a switch. A check that is off reaches almost nobody, also when there is a security hole. "Update automatically" is off.
5. **Windows does not replace itself in 0.1.0,** until a tester has seen it work.
6. **[Immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases) on GitHub.** Files and tag of a published release can no longer be exchanged, also not by somebody who has taken over the account. The text of a release stays editable. The price: a wrong file cannot be corrected, only a higher version helps. Every file must therefore be in the draft before it is published.

### What we checked in `minisign-verify` 0.3.2

Read on 2026-12-26, before adding it:

- The download has the checksum of the crates.io index. MIT, no dependencies, no build script, no unsafe code, no network.
- The code for Ed25519, BLAKE2b and SHA-512 is unchanged since 0.2.5. Only small helpers were rewritten, which removed the last unsafe code. Version 0.3 also added a second kind of signature, which we do not use.
- `verify` gets `false` as its last argument, so signatures of the old form are refused.
- We read how signatures are parsed and checked, but not the arithmetic of the curve line by line. This is not an audit by specialists.
