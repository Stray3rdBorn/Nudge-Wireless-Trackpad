# Nudge

[![CI](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/actions/workflows/ci.yml/badge.svg)](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Turn your phone into a wireless trackpad and media remote for your Windows PC. There's nothing to install on the phone, it all runs in the browser.

Nudge is a hobby project. It's small, it does a few things, and it tries to do them safely.

## What it does

- **Touchpad.** Drag to move the cursor, tap to left click, tap with two fingers to right click, drag with two fingers to scroll.
- **Click buttons.** Left and right click buttons under the touchpad for when tapping isn't precise enough.
- **Volume.** Volume down, mute and volume up.
- **Media.** Previous, play/pause and next.

No keyboard typing and no screen sharing. That's on purpose, it keeps things small.

## How it works

`nudge.exe` runs a tiny web server on your PC. Your phone opens the page it serves, and every touch becomes a small message sent over a WebSocket (a connection that stays open, like a phone call instead of letters). The PC turns each message into real mouse and keyboard input.

The PC side is Rust with [axum](https://github.com/tokio-rs/axum) and [enigo](https://github.com/enigo-rs/enigo). The phone page is plain TypeScript built with [Vite](https://vite.dev) and is baked into the exe, so Nudge is a single file.

## Getting started

You need a Windows PC and a phone on the same wifi.

1. Download `nudge-v0.1.0-windows-x64.exe` from the [Releases](https://github.com/Stray3rdBorn/Nudge-Wireless-Trackpad/releases) page.
2. Run it. Double clicking works, but [Windows Terminal](https://aka.ms/terminal) draws the QR code best.
3. The first time, Windows asks about the firewall. Allow **private networks** only.
4. A QR code shows up in the window. Scan it with your phone's camera.
5. Type a name for the phone and press **Pair**.

That's it, the remote shows up. Leave the window open while you use it, closing it stops Nudge.

Next time, open the address printed in the window (something like `http://192.168.1.20:8787`) on the phone and it logs in by itself. Bookmark it or add it to your home screen.

Only one phone can be connected at a time.

### Verify the download

Every release has a `.sha256` file next to the exe. To check that your download matches, run this in PowerShell and compare the result with the text in that file:

```powershell
Get-FileHash .\nudge-v0.1.0-windows-x64.exe -Algorithm SHA256
```

## Commands

| Command                  | What it does                                                                                 |
| ------------------------ | -------------------------------------------------------------------------------------------- |
| `nudge.exe`              | Starts the server, same as `start`                                                           |
| `nudge.exe start`        | Starts the server. Shows the pairing QR if no phone is paired yet                            |
| `nudge.exe start --pair` | Starts the server and shows the pairing QR, even if phones are already paired                |
| `nudge.exe devices`      | Lists paired phones with their id, name and when they last logged in                         |
| `nudge.exe revoke <id>`  | Removes a paired phone. If it's connected right now, it gets dropped within about 15 seconds |
| `nudge.exe --help`       | Shows the help                                                                               |

The pairing QR works once and expires after 2 minutes. If it runs out, restart Nudge to get a fresh one.

Paired phones are stored in `%APPDATA%\nudge\devices.json`. Only a fingerprint of each phone's token is saved, never the token itself.

## Security

Nudge can move your mouse and press keys, so it's picky about who gets in:

- It only listens on your local network address and only talks to private network addresses.
- A phone has to pair with the QR code first, and the pairing secret works once.
- Tokens are stored hashed. Lost phone? Run `revoke`.
- Connections from other websites are refused.
- Message size, message rate and cursor jumps are all capped.

It does use plain HTTP, so use it on a network you trust. The full list of what's covered and what isn't is in [security log.md](security%20log.md).

## Limitations

- Windows only.
- Plain HTTP, see above.
- Windows ignores input sent to programs running as administrator and to the lock screen.
- The exe isn't code signed, so Windows SmartScreen will warn you. Click **More info**, then **Run anyway**.
- Locking the phone screen or switching away from the page usually drops the connection. Reload the page and it logs back in.
- If your router gives the PC a new address, the phone sees a new site and you have to pair again.
- Open the page with the IP address Nudge prints, not a computer name.

## Troubleshooting

**The phone can't open the page.** Check that both are on the same wifi. Then check that Windows has your wifi set as a **Private** network and that the firewall allows Nudge on private networks.

**The QR code looks garbled.** Run Nudge in Windows Terminal instead of an old console window.

**The page says "another phone is connected".** Only one phone at a time. If the other one just disappeared, wait about 30 seconds and reload.

**The page says "not allowed".** The pairing code expired or the phone was revoked. Run `nudge.exe start --pair` and scan again.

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

The exe ends up in `target\release\nudge.exe`. Run the tests with `cargo test`.

## License

[MIT](LICENSE), copyright Wahid.
