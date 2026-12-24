# Nyamote Bridge

The **Nyamote Bridge** is the small app for Windows and Linux that links VRChat on your PC to your Nyamote panels. This repository holds its installers and its full source code, so you can check exactly what runs on your PC. It also holds the [Android app](#nyamote-for-android).

- Website and dashboard: https://nyamote.lewdreality.com
- Install and pairing guide: https://nyamote.lewdreality.com/download
- Downloads: [Releases](../../releases)

**Windows:** the installer is not code-signed yet, so Windows SmartScreen may warn you. Choose "More info", then "Run anyway". It installs for your Windows user only.

**Linux** (from 0.4.0, x86_64): download the `.AppImage`, make it executable (`chmod +x Nyamote-Bridge_*_amd64.AppImage`) and run it, or install the `.deb` (`sudo apt install ./Nyamote-Bridge_*_amd64.deb`). VRChat runs through Steam's Proton; the bridge finds its files inside the Proton prefix. OyasumiVR and XSOverlay are Windows apps, so those two integrations are hidden on Linux.

Each release lists a SHA-256 checksum for every download, and its tag points at the source it was built from.

## Nyamote for Android

The phone app is your Nyamote dashboard on your phone. Its releases are tagged `app-vX.Y.Z`, with `Nyamote_X.Y.Z.apk` (Android 7 or newer, 64-bit). It is not on Google Play: open the APK on your phone and allow your browser to install apps.

- Every APK is signed with the same key. Its certificate's SHA-256 is `CF:E6:95:5D:30:F9:F9:2F:91:C6:ED:43:A9:C4:80:E3:DA:56:15:01:82:97:6A:E9:A0:F7:07:0A:92:FF:2B:63`.
- `mobile/src-tauri` holds the app's Android shell: the window, system bars, notifications and panel links. The screens inside it are the Nyamote website's own code, **which is not published here**, so the app can't be built from this repository alone.

## What the bridge does, and doesn't do

- It talks to VRChat only through VRChat's local OSC and OSCQuery on your PC. It never calls the VRChat web API and never asks for your VRChat login.
- It connects to the Nyamote server you paired it with, using a device token. On Windows the token is sealed with Windows data protection (DPAPI) for your Windows user. Linux has no DPAPI, so there the settings file is readable only by your user (mode 0600).
- Integrations (music, heart rate, toys, PiShock and OpenShock, and others) are off until you turn them on. PiShock, OpenShock, Pulsoid, Chaster and Emlalock keys stay on your PC and are never sent to the Nyamote server. The bridge uses them to call those services directly.
- It reads VRChat's log file on your PC to notice VRChat's Safe Mode and whether you are in a public instance (to hide a pregnancy belly there). With a pregnancy run from Nyamote, or "I can get others pregnant" on, it also reads your own name and who joins and leaves your instance. When someone finishes inside, or a pregnancy starts, those names are saved in a file on your PC so you can pick the other parent. Picking one, or "I don't know", erases them. "Save who was there" is on by default and can be turned off. The log, the instance and the list of names are never sent anywhere; a parent you confirmed is sent only if you show it on your panels.
- Locks (Chaster, Emlalock), while they are on, send each lock's name, time left (if you show it) and your limits to your panels. Viewers can only change the timer. Unlocking is a button in the bridge window, sent straight to Chaster; the combination is shown once and never kept or sent anywhere else.
- Pregnancy, while it is on, sends the status shown on the womb card (week, babies, kicks, labor and so on) to your panels. With "Run it from Nyamote" on, the pregnancy itself, with your journal, scans and achievements, is kept in a file on your PC. Kicks and births can set off your own shockers by themselves, only if you turn that on and pick the shockers. It works with avatars that have the VRChat Pregnancy System; none of that system's files are included here.
- Media Detection, while it is on, sends the playing track's title, artist and a small copy of its album art to your panels. It reads Windows' own media controls, or MPRIS on Linux.
- Speech recognition is off until you turn it on and pick what it is for. It listens to your microphone or to VRChat's sound, and turns it into text on this PC only. The sound, and anything else that was said, is never saved or sent. Its language pack is downloaded from github.com and alphacephei.com when you press Download, and checked against fixed SHA-256 sums.
- The Chatbox integration, while it is on, writes the lines you picked in VRChat's chatbox. Everyone near you can read them.
- Record, when you press Add, sends the parameter names, types and labels you picked to the Nyamote server, so it can make the controls. The Record page also asks the server for your panels and groups. What you change while recording stays on your PC until you press Add.
- The update notice only links to this repository's releases. The bridge never downloads or installs anything on its own.
- Bug reports you file from the bridge send your title, your description, this PC's name, the bridge version and your system (for example `windows x86_64`).

## Source layout

| Path | What |
|---|---|
| `bridge/core` | The bridge without a window: VRChat discovery, OSC and OSCQuery, pairing, the server link, integrations and bug reports |
| `bridge/src-tauri` | The desktop app (Tauri 2): window, tray icon, start with Windows or on sign-in |
| `bridge/ui` | The window's HTML, CSS and JavaScript (no build step) |
| `crates/protocol` | Messages and shared rules between the bridge and the server |
| `mobile/src-tauri` | The Android app's shell (Tauri 2), without its screens |

## Building it yourself

You need Windows 10 or 11 or Linux, [Rust](https://rustup.rs) (stable), the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) and the Tauri CLI (`cargo install tauri-cli --version "^2"`).

```
cd bridge/src-tauri
cargo tauri build
```

The installer is written to `target/release/bundle/nsis/`. On Linux build with `cargo tauri build --bundles deb,appimage`; the packages go to `target/release/bundle/deb/` and `appimage/`. Run the tests with `cargo test --workspace`.

## License

Copyright © 2026 Elfie. All rights reserved. The source is published so that anyone can read and check it. It is not licensed for reuse or redistribution.

The open-source libraries inside keep their own licences: see [bridge/ui/licenses.txt](bridge/ui/licenses.txt), or Settings, Open-source licences in the bridge.

Nyamote is a fan-made tool. It is not affiliated with VRChat Inc. or with the makers of any app, avatar system or device it works with.
