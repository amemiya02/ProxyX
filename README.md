<div align="center">

<img src="assets/icon.png" width="128" height="128" alt="ProxyX icon">

# ProxyX

**A fast, open-source HTTP/HTTPS debugging proxy for macOS, Windows and Linux.**

See every request your apps make, decrypt HTTPS, mock and rewrite traffic —
in a native-feeling desktop app built with Rust and Tauri.

[![Release](https://img.shields.io/github/v/release/amemiya02/ProxyX?color=6474ff&label=release)](https://github.com/amemiya02/ProxyX/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/amemiya02/ProxyX/ci.yml?branch=main&label=CI)](https://github.com/amemiya02/ProxyX/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/amemiya02/ProxyX/total?color=2fb878)](https://github.com/amemiya02/ProxyX/releases)
[![License: MIT](https://img.shields.io/github/license/amemiya02/ProxyX?color=blue)](LICENSE)
![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-8b99ff)
![Rust](https://img.shields.io/badge/Rust-2024-dea584?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24c8db?logo=tauri&logoColor=white)

**English** · [简体中文](README.zh-CN.md)

[Download](#install) · [Quick start](#quick-start) · [Features](#features) · [Build from source](#build-from-source)

<br>

<img src="docs/screenshots/en-dark-main.png" alt="ProxyX showing a list of captured requests with one selected: request headers on the left, a formatted JSON response on the right" width="100%">

</div>

## Why ProxyX

The tools most people reach for each ask you to accept something:

| | ProxyX | Charles | Fiddler Everywhere | Proxyman | mitmproxy |
| --- | :---: | :---: | :---: | :---: | :---: |
| Open source | ✅ MIT | ❌ | ❌ | ❌ | ✅ MIT |
| Free | ✅ | Paid licence | Subscription | Free tier, paid licence | ✅ |
| Works without an account | ✅ | ✅ | ❌ | ✅ | ✅ |
| Desktop GUI | ✅ | ✅ Java Swing | ✅ | ✅ | Terminal and web UI |
| macOS, Windows and Linux | ✅ | ✅ | ✅ | macOS first | ✅ |
| Interface languages | English, 简体中文 | English | English | English | English |

ProxyX is the combination that was missing: free and open like mitmproxy, with
a desktop interface that is sharp on high-density displays, starts in under a
second, and never asks you to sign in.

## Features

- **Capture everything.** HTTP/1.1, HTTP/2 and WebSocket, with HTTPS decrypted
  by a root certificate generated on your own machine.
- **Read it comfortably.** Headers, query parameters, formatted and highlighted
  JSON, image previews, a hex view for binary bodies, and WebSocket messages
  including `permessage-deflate`.
- **See where the time went.** DNS, connect, TLS, wait and download for every
  request, plus a live waterfall in the list.
- **Change traffic with rules.** Mock a response, send an API to your local
  server, add or remove headers, delay, or block.
- **Replay and share.** Send again, edit and send, copy as cURL, export HAR.
- **Find things fast.** `status:5xx method:post -analytics` narrows 50,000
  sessions as you type; the sidebar groups by host.
- **Set up in two clicks.** One button trusts the certificate, one switches the
  system proxy on — and puts your previous proxy settings back afterwards.
- **Debug phones too.** Allow LAN connections, point the device at ProxyX, and
  open `http://proxyx.cert` on it to install the certificate.
- **English and 简体中文**, following your system language, switchable in
  Settings.
- **Updates itself.** ProxyX checks GitHub for signed releases and installs
  them when you say so.
- **Light and dark themes.**

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/en-dark-rules.png" alt="The rules dialog with a mock-response rule selected"><p align="center"><sub>Rules: mock, redirect, rewrite, delay, block</sub></p></td>
    <td width="50%"><img src="docs/screenshots/en-dark-timing.png" alt="The timing tab showing DNS, connect, TLS, wait and download phases"><p align="center"><sub>Per-phase timing for every request</sub></p></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/en-light-main.png" alt="ProxyX in the light theme"><p align="center"><sub>Light theme</sub></p></td>
    <td width="50%"><img src="docs/screenshots/zh-dark-main.png" alt="ProxyX with the interface in Simplified Chinese"><p align="center"><sub>简体中文</sub></p></td>
  </tr>
</table>

<sub>The screenshots show the built-in demo traffic (`pnpm dev`), not real services.</sub>

## Install

Download the latest build from the
[releases page](https://github.com/amemiya02/ProxyX/releases/latest):

| Platform | File |
| --- | --- |
| macOS, Apple silicon | `ProxyX_<version>_aarch64.dmg` |
| macOS, Intel | `ProxyX_<version>_x64.dmg` |
| Windows 10 / 11 | `ProxyX_<version>_x64-setup.exe` (or the `.msi`) |
| Linux | `.AppImage`, `.deb` or `.rpm` |

The builds are not yet signed with an Apple or Microsoft certificate, so the
first launch needs one extra step:

- **macOS:** after dragging ProxyX to Applications, run
  `xattr -cr /Applications/ProxyX.app` once, then open it.
- **Windows:** on the SmartScreen prompt choose **More info → Run anyway**.

After that ProxyX updates itself. Update packages are signed with the
project's own key and verified before they are installed. On Linux, automatic
updates apply to the AppImage; for `.deb` and `.rpm` install the new package.

## Quick start

1. Open ProxyX. It listens on `127.0.0.1:9090`.
2. Click **Trust certificate** so HTTPS can be read. The certificate and its
   private key are created on your computer and stay there.
3. Click **System proxy** to route the whole computer through ProxyX, or point
   one program at it:

   ```sh
   curl -x http://127.0.0.1:9090 https://example.com
   ```

Requests appear as they happen. Select one to see both sides of it.

### Phones and other devices

1. In **Settings**, turn on **Allow other devices to connect**.
2. On the device, set the Wi-Fi HTTP proxy to the address ProxyX shows.
3. Open `http://proxyx.cert` in the device's browser and install the
   certificate.

### Apps that refuse to connect

Apps that pin their certificates reject any intercepting proxy. Right-click a
session and choose **Never decrypt this host**, or list hosts in Settings;
those connections pass through untouched.

### Filter syntax

| Type | To show |
| --- | --- |
| `checkout` | URLs containing "checkout" |
| `-analytics` | URLs not containing "analytics" |
| `status:404`, `status:5xx` | Responses with that status |
| `method:post` | Requests with that method |
| `host:stripe` | Hosts containing "stripe" |
| `type:json` | Responses of that type |

Terms combine: `host:api status:5xx -health`.

## Performance

The engine is written for throughput, and the interface for long sessions.

- Bodies stream straight through. The capture keeps reference-counted slices
  of the same buffers, so the proxy adds no buffering delay and no extra copy
  per chunk.
- Upstream connections are pooled and multiplexed over HTTP/2.
- All leaf certificates share one key, so a certificate for a new host costs a
  single ECDSA signature; finished TLS configurations are cached.
- Session updates reach the interface in batches (at most one message every
  24 ms, latest state per session), and the list renders only visible rows.

On the development machine (Apple M2, 8 cores), with capture on and 64 concurrent
clients, the bundled benchmark measures **35,000–46,000 requests/s** over
plain HTTP and **33,000–39,000 requests/s** with HTTPS decryption
(three runs). Client, proxy
and origin share that one machine, so read the numbers as a rough guide and
run it yourself:

```sh
cargo test -p proxyx-core --release -- --ignored --nocapture
```

## Build from source

Requirements: Rust (stable), Node 22+, pnpm, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your
platform.

```sh
pnpm install
pnpm app        # run the desktop app in development
pnpm bundle     # build an installer for the current platform
pnpm dev        # the interface alone in a browser, against simulated traffic
```

```sh
cargo test -p proxyx-core      # unit and end-to-end tests
cargo clippy --workspace --all-targets
pnpm typecheck
```

The end-to-end tests use real sockets: a TLS client that trusts only the
ProxyX root goes through the proxy to local HTTP/1.1, HTTP/2 and WebSocket
servers.

### Project layout

| Path | Contents |
| --- | --- |
| `crates/proxyx-core` | The proxy engine: tokio, hyper, rustls. No GUI dependencies, usable as a library. |
| `src-tauri` | Desktop shell: commands, settings, batched event stream, updater. |
| `src` | React interface. Translations live in `src/locales`. |

### Adding a language

Copy `src/locales/en.ts`, translate the values, and register the file in
`src/lib/i18n.tsx`. The type checker reports any key you missed.

### Releasing

Set the new version in `Cargo.toml`, `package.json` and
`src-tauri/tauri.conf.json`, then push a matching tag such as `v0.2.0`. That runs `.github/workflows/release.yml`, which
builds every platform, signs the update packages and drafts a GitHub release.
Publishing the draft makes it the version existing installs update to.

## Known limits

- HTTP/3 (QUIC) is not intercepted; browsers fall back to HTTP/2 through a
  proxy.
- Sessions live in memory (50,000 sessions or 1 GB of bodies, oldest dropped
  first) and are not saved between launches.
- Breakpoints and network throttling are not implemented yet.
- The one-click certificate and system-proxy helpers have been exercised on
  macOS. The Windows (`certutil`, registry) and Linux (`pkexec`, `gsettings`,
  GNOME only) paths need more testing; reports are welcome.

## Contributing

Issues and pull requests are welcome. Before sending a change, run the tests,
`cargo clippy` and `pnpm typecheck` listed above.

## Security

ProxyX creates a root certificate that your system trusts, so treat its
private key (`proxyx-ca.key` in the app's data folder) like a password. It is
generated locally, stored readable only by you, and never sent anywhere.
Remove the certificate from your system's trust store if you stop using
ProxyX. To report a vulnerability, please use
[private vulnerability reporting](https://github.com/amemiya02/ProxyX/security/advisories/new)
rather than a public issue.

## License

[MIT](LICENSE)
