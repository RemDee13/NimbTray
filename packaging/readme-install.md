## Install

| System | How |
|---|---|
| **macOS 14 or newer** | Download the [disk image](https://github.com/RemDee13/NimbTray/releases/latest), open it and drag NimbTray to Applications |
| **macOS, Homebrew** | `brew install --cask remdee13/tap/nimbtray` |
| **macOS and Windows, npm** | `npx nimbtray`, or `npm install --global nimbtray` and then `nimbtray` |
| **Windows 10 22H2 or 11,** 64-bit, beta | Download the [installer](https://github.com/RemDee13/NimbTray/releases/latest). It needs no administrator rights |

**The first start** needs one more step, because NimbTray is not registered with Apple or Microsoft:

- **macOS:** open NimbTray, close the message, then choose **System Settings → Privacy & Security → Open Anyway**.
- **Windows:** in the SmartScreen window choose **More info**, then **Run anyway**.

With npm, macOS does not ask.

Click the notch, or the top centre of the screen, and the panel opens. Click anywhere else to close it. Opening on hover is a setting.

NimbTray looks for a new version once a day and installs it after a press. The switch for it is in the settings under General. [What it sends](docs/updates.md#what-goes-out).

### From source

You need a Mac, [Rust](https://rustup.rs) 1.95 or newer and the Xcode command line tools.

```sh
git clone https://github.com/RemDee13/NimbTray.git
cd NimbTray
cargo run --release -p nimb-app
```
