# Nudge

[![CI](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/actions/workflows/ci.yml/badge.svg)](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Turn your phone into a wireless trackpad and media remote for your Windows PC. There's nothing to install on the phone, it all runs in the browser.

Nudge is a hobby project. It's small, it does a few things, and it tries to do them safely.

## What it does

- **Touchpad.** Drag to move the cursor, tap to left click, tap with two fingers to right click, drag with two fingers to scroll.
- **Drag and hold.** Tap, then touch again right away and move. The left button stays held until you lift your finger, so you can drag windows or select text. Tap twice quickly for a double click.
- **Click buttons.** Left and right click buttons under the touchpad for when tapping isn't precise enough.
- **Volume.** Volume down, mute and volume up.
- **Media.** Previous, play/pause and next.
- **Auto reconnect.** Switch to another app and come back, and the page logs in again by itself.
- **Phone manager.** A Paired phones panel on the page lists every paired phone with its last seen time, pairs another phone with a QR, removes phones, disconnects and logs out. The same things work from the Nudge window on the PC.

No keyboard typing and no screen sharing. That's on purpose, it keeps things small.

## How it works

`nudge.exe` runs a tiny web server on your PC. Your phone opens the page it serves, and every touch becomes a small message sent over a WebSocket (a connection that stays open, like a phone call instead of letters). The PC turns each message into real mouse and keyboard input.

The PC side is Rust with [axum](https://github.com/tokio-rs/axum) and [enigo](https://github.com/enigo-rs/enigo). The phone page is plain TypeScript built with [Vite](https://vite.dev) and is baked into the exe, so Nudge is a single file.

## Getting started

You need a Windows PC and a phone on the same wifi.

1. Download `nudge-v1.0.0-windows-x64.exe` from the [Releases](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/releases) page.
2. Run it. Double clicking works, but [Windows Terminal](https://aka.ms/terminal) is better: it draws the QR code best, and an old console window freezes the program when you click inside it (press Enter to wake it up).
3. The first time, Windows asks about the firewall. Allow **private networks** only.
4. A QR code shows up in the window. Scan it with your phone's camera.
5. Type a name for the phone and press **Pair**.

That's it, the remote shows up. Leave the window open while you use it, closing it stops Nudge.

Next time, open the address printed in the window (something like `http://192.168.1.20:8787`) on the phone and it logs in by itself. Bookmark it or add it to your home screen.

Up to 5 phones can be paired, but only one can be connected at a time.

### Add it to the home screen

Open the page on the phone, then use the browser menu and pick **Add to Home screen**. It gets a Nudge icon like any other app. The icon and name come from the web app manifest the page ships with.

Nudge uses plain HTTP, so Chrome adds a shortcut instead of a fully installed app, and whether it opens without the address bar depends on the phone.

The exe has the same icon, so it looks right in Explorer and on the taskbar.

### Managing phones

Open **Paired phones** under the remote on the page. Every phone shows **Active now** or when it was last seen, which is the exact moment it left.

- **Pair a new phone** shows a QR on the page. Scan it with the new phone.
- **Remove** takes another phone off the list, connected or not.
- **Disconnect** ends the connection but the phone stays paired. A **Reconnect** button shows up to get back in.
- **Log out** unpairs the phone you're holding.

Each of them asks you to confirm first. Only phones that are logged in can see this list, and Nudge can't be stopped from the page.

### Verify the download

Every release has a `.sha256` file next to the exe. To check that your download matches, run this in PowerShell and compare the result with the text in that file:

```powershell
Get-FileHash .\nudge-v1.0.0-windows-x64.exe -Algorithm SHA256
```

## Commands

| Command                  | What it does                                                                                                                                                       |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `nudge.exe`              | Starts the server, same as `start`                                                                                                                                 |
| `nudge.exe start`        | Starts the server. Shows the pairing QR if no phone is paired yet                                                                                                  |
| `nudge.exe start --pair` | Starts the server and shows the pairing QR, even if phones are already paired                                                                                      |
| `nudge.exe devices`      | Lists paired phones with their id, name and when they last logged in                                                                                               |
| `nudge.exe revoke <id>`  | Removes a paired phone after asking you to confirm. Add `--yes` to skip the question. If the phone is connected right now, it gets dropped within about 30 seconds |
| `nudge.exe --help`       | Shows the help                                                                                                                                                     |

While Nudge is running you can type into its window too. Anything that removes or stops something asks you to type `y` first.

| Typed in the window | What it does                                                 |
| ------------------- | ------------------------------------------------------------ |
| `devices`           | Lists paired phones, `active now` for the connected one      |
| `revoke <id>`       | Removes a paired phone, dropped right away if it's connected |
| `pair`              | Shows a new pairing QR                                       |
| `disconnect`        | Drops the connected phone, it stays paired                   |
| `help`              | Lists these                                                  |
| `quit`              | Stops Nudge                                                  |

The pairing QR works once and expires after 2 minutes. Type `pair` in the window (or use the page) to get a fresh one.

Paired phones are stored in `%APPDATA%\nudge\devices.json`. Only a fingerprint of each phone's token is saved, never the token itself.

## Security

Nudge can move your mouse and press keys, so it's picky about who gets in:

- It only listens on your local network address and only talks to private network addresses.
- A phone has to pair with the QR code first, and the pairing secret works once.
- Tokens are stored hashed. Lost phone? Run `revoke`, or remove it from the page.
- At most 5 phones can be paired.
- Connections from other websites are refused.
- Message size, message rate and cursor jumps are all capped.

It does use plain HTTP, so use it on a network you trust. The full list of what's covered and what isn't is in [security log.md](security%20log.md).

## Limitations

- Windows only.
- Plain HTTP, see above.
- Windows ignores input sent to programs running as administrator and to the lock screen.
- The exe isn't code signed, so Windows SmartScreen will warn you. Click **More info**, then **Run anyway**.
- Phone browsers cut the connection when you leave the page or lock the screen. Nudge logs back in by itself when you come back. If the PC went to sleep or was shut down, tap **Reconnect** once it's back on.
- If Nudge is killed instead of closed normally (Task Manager, power cut), the last seen time of a connected phone shows when it logged in, and a drag that was held leaves the left button pressed. Click once to let it go.
- If your router gives the PC a new address, the phone sees a new site and you have to pair again.
- Open the page with the IP address Nudge prints, not a computer name.

## Troubleshooting

**The phone can't open the page.** Check that both are on the same wifi. Then check that Windows has your wifi set as a **Private** network and that the firewall allows Nudge on private networks.

**The QR code looks garbled.** Run Nudge in Windows Terminal instead of an old console window.

**The page says "another phone is connected".** Only one phone at a time. Disconnect the other one from its page or type `disconnect` in the Nudge window. If it just disappeared, wait about 30 seconds and try again.

**The home screen shortcut doesn't show up.** Some phones don't let Chrome add shortcuts by default. Open the phone's Settings, then Apps, then Chrome, then Permissions, and turn on the home screen shortcuts option. Then add it again.

**The page says "not allowed".** The pairing code expired or the phone was removed. Type `pair` in the Nudge window and scan again.

## Building from source

You need [Rust](https://rustup.rs) 1.85 or newer and [Node.js](https://nodejs.org) 22.

```powershell
git clone https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad.git
cd Nudge-Wireless-Trackpad

# the exe has the phone page baked in, so build the page first
cd web
npm ci
npm run build
cd ..

cargo build --release
```

The exe ends up in `target\release\nudge.exe`. The icon gets added during the build, which needs the Windows SDK. It comes with the Visual Studio Build Tools that Rust already asks for on Windows. Run the tests with `cargo test`.

## License

[MIT](LICENSE), copyright Wahid.
