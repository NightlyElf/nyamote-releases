<div align="center">

<a href="https://nyamote.lewdreality.com"><img src="assets/readme/banner.svg" alt="Nyamote: let your friends play with your avatar, on your terms" width="100%"></a>

<br>

<a href="https://nyamote.lewdreality.com/download/bridge"><img src="assets/readme/get-windows.svg" alt="Get it for Windows"></a> <a href="https://nyamote.lewdreality.com/download/bridge/linux"><img src="assets/readme/get-linux.svg" alt="Get it for Linux"></a> <a href="https://nyamote.lewdreality.com/download/android"><img src="assets/readme/get-android.svg" alt="Get it for Android"></a>

<a href="https://nyamote.lewdreality.com"><img src="assets/readme/website.svg" alt="Website"></a> <a href="https://nyamote.lewdreality.com/how-it-works"><img src="assets/readme/how.svg" alt="How it works"></a> <a href="https://nyamote.lewdreality.com/changelog"><img src="assets/readme/changelog.svg" alt="What's new"></a> <a href="https://nyamote.lewdreality.com/faq"><img src="assets/readme/faq.svg" alt="FAQ"></a>

</div>

**Nyamote turns your VRChat avatar's toggles and sliders into a web panel you can share.** You pick what people may change, send a link, and they play. They only need a browser.

This repository has the **downloads** and the **full source code of the bridge**, the small app that links VRChat to your panels, so you can check what runs on your PC.

<p align="center"><img src="assets/readme/bridge.png" alt="The Nyamote Bridge while sharing, with the Stop sharing button and the safety switches" width="860"></p>

## 🫧 How it works

```mermaid
flowchart LR
    A("🌐 A friend's browser") <--> B("💜 Your Nyamote panel")
    B <--> C("🖥️ The bridge on your PC")
    C <-->|"local OSC"| D("🦊 Your avatar in VRChat")
```

1. **Install the bridge.** It runs next to VRChat.
2. **Pair it** with a one-time code from [your dashboard](https://nyamote.lewdreality.com).
3. **Build a panel and share it** by link, by code, or with friends only.

## ✨ What you can do

| Feature | What it does |
|:--|:--|
| 🎛️ **Panels** | Sliders, toggles, buttons and presets, with themes and animated backgrounds |
| 🎵 **Music and heart rate** | Show your song and your pulse on your panel |
| 💬 **Chatbox and live captions** | Write lines or what you say in VRChat's chatbox |
| 📏 **Height** | Grow and shrink by slider or by voice, at once, slowly or in stages and spurts |
| 🐾 **Counters and leash** | Headpats, boops, and OSCLeash avatars |
| 🤖 **Robot support** | Your avatar's lights follow your heart and your viewers |
| 🦺 **Haptic vests** | bHaptics and OWO |
| 📡 **Avatar Comms** | Nyamote avatars that stand close can talk to each other, and linked partners get a crystal and share what they do |
| 🎥 **Streaming** | Tips, follows and chat start what you set up, through Streamer.bot, with widgets for OBS |
| 🥽 **Headset** | XSOverlay notifications and OyasumiVR sleep (Windows) |

<details>
<summary><b>🔞 NSFW extras</b>, for adults and off until you turn them on</summary>

<br>

- **Toys:** Intiface and Lovense, with sliders, presets and patterns you draw yourself
- **Toy patterns in game:** play yours from your avatar's menu on a friend who allowed it
- **E-stim and shockers:** DG-LAB Coyote, OpenShock, PiShock and VRC Shock Button
- **Timed locks:** Chaster and Emlalock
- **Kinks:** a collar for one friend, bondage, pet play, inflation, milk, heat and rut, trigger words, asking before you finish, aftercare, footsteps and stomps of giants, foot play, foot worship, growing, a use counter, hypnosis, spanking, marks, scent, cum drunk, exhibitionism, slime, wax and watersports
- **Bondage systems you already have:** found by name, or learned from your avatar's menu
- **Avatar systems:** SPS stats, pregnancy, vore, Z Arousal, sweat, musk, balls that empty, and many avatar parts found by themselves

You set every limit in the bridge, and viewers can't go past it.

</details>

## 🛡️ You stay in charge

- **Stop sharing** ends everything with one button.
- **Safety mode** stops toys, shockers and vests. The **panel lock** and the **safety triggers** freeze controls.
- What a viewer starts stops when they leave or the connection drops. Bondage on your avatar runs out on its timer, and you can free yourself at any time.
- Viewers can never unlock a lock. They can only change its timer.

## 📦 Install

| Where | How |
|:--|:--|
| **Windows 10 or 11** | Run the [installer](https://nyamote.lewdreality.com/download/bridge). It isn't code-signed yet, so Windows may warn you: choose "More info", then "Run anyway". |
| **Linux** (x86_64) | Run the [AppImage](https://nyamote.lewdreality.com/download/bridge/linux) after `chmod +x`, or install the `.deb` with `sudo apt install ./Nyamote-Bridge_*_amd64.deb`. VRChat runs through Steam's Proton. |
| **Android 7 or newer** (64-bit) | Open the [APK](https://nyamote.lewdreality.com/download/android) on your phone and allow your browser to install apps. It isn't on Google Play. |
| **Your avatar** (optional) | Our Unity package is on the [Download page](https://nyamote.lewdreality.com/download). |

Everything is also under [Releases](../../releases). Each bridge release has SHA-256 checksums, and its tag points at the source it was built from.

<details>
<summary><b>Check the Android app's signature</b></summary>

<br>

Every APK is signed with the same key. Its certificate's SHA-256 is:

```
CF:E6:95:5D:30:F9:F9:2F:91:C6:ED:43:A9:C4:80:E3:DA:56:15:01:82:97:6A:E9:A0:F7:07:0A:92:FF:2B:63
```

</details>

## 🔍 What the bridge does, and doesn't do

- **Only local OSC.** It talks to VRChat through OSC and OSCQuery on your PC. It never calls the VRChat web API and never asks for your VRChat login.
- **Your keys stay with you.** Keys for PiShock, OpenShock, Pulsoid, HypeRate, Chaster and Emlalock are never sent to the Nyamote server. The bridge uses them to call those services directly.
- **Off by default.** Integrations do nothing until you turn them on.
- **Updates only when you say so.** The bridge and the Android app tell you about a new version, and install it only when you press "Update now". The bridge checks its signature first, and Android checks the app's.

<details>
<summary><b>All the details, one by one</b></summary>

<br>

- **Pairing:** the bridge connects to the Nyamote server you paired it with, using a device token. On Windows the token is sealed with Windows data protection (DPAPI) for your Windows user. Linux has no DPAPI, so there the settings file is readable only by your user (mode 0600).
- **Finding the server:** if your network can't tell the bridge where the Nyamote server is, the bridge asks Cloudflare's public address lookup (1.1.1.1) for it. Cloudflare then sees your internet address and our server's name, nothing else.
- **Sync to the website:** off until you turn it on. The bridge then keeps an encrypted copy of your history files on the Nyamote server, names in them included, so that they follow you to another PC. It is not end-to-end encrypted. The files named below as staying on your PC are part of that copy, except `last-avatar.json`, the lists of who was in your instance, your settings and your keys. You can delete the copy on the website.
- **Wrist page:** a small page for overlay apps such as XSOverlay, served on your PC only, at a secret address. It can start and stop sharing, use presets and let people in, and nothing else.
- **Avatar:** for each avatar you wear while connected, its id, its name and the names and types of its parameters go to the server, so that you can put them on a panel. Your VRChat user id, which the bridge finds on your PC, does too.
- **VRChat's log:** the bridge reads it to notice VRChat's Safe Mode, whether you are in a public instance, your own name, and who joins and leaves your instance. The log, the instance and the list of names are never sent anywhere.
- **Who was there:** when someone finishes inside, or a pregnancy starts, the names of the people in your instance are saved in a file on your PC, so you can pick the other parent. Picking one, or "I don't know", erases them. "Save who was there" is on by default with that integration, and you can turn it off. A parent you confirmed is sent only if you show it on your panels.
- **Speech:** off until you turn it on. It turns sound into text on your PC only, from the microphone you pick or, if you choose that, VRChat's sound. The sound is never saved or sent. Trigger words use only your microphone, and the words you typed never leave your PC. "Teach it" saves how the recogniser spelled what you said, as text on your PC only, and you can delete it. Live captions write what you say in VRChat's chatbox. "Better captions" is an extra download of about 500 MB for them, and also works on your PC only. The speech recogniser and its language packs are downloaded from github.com and alphacephei.com when you ask for them, and checked against fixed SHA-256 sums.
- **Chatbox:** everyone near you in VRChat can read the lines you turn on.
- **Avatar Comms:** what your avatar tells avatars close to it goes through VRChat, and people nearby with a matching avatar could read it. Meeting in game sends the short numbers avatars show to the Nyamote server, so that two people can find each other. A toy pattern does the same, and the server then tells the two of you each other's names. While a partner of yours is online too, your avatar shows a random number that changes every 10 minutes, and the bridge sends the numbers it hears to the server, which only uses them to see which partners are close to each other and doesn't store them. With "Tell my name" on, your avatar shows a number made from your VRChat name, so that someone who was with you can tell who it was. That goes from avatar to avatar, never through the server. Each kind is off until you turn it on.
- **Linked partners:** heat, finishing together, milk and headpats by name each have their own switch, off until you turn it on. While you are linked, the bridge sends what happened (for example that you finished, how much, and your avatar's species) to the Nyamote server, which passes it on to those partners with your Nyamote name. The server keeps only the last few seconds, in memory. How often you finished together, how much you swallowed, and the Nyamote names of partners who patted you stay in files on your PC.
- **Share pregnancies:** on by itself once you turn on "Finishing inside", and it only works when both of you have it on. The server then tells each of you the other's Nyamote name and passes on how the pregnancy goes, also when you are apart or end the friendship. It stores who the two of you are and the latest state until the other bridge has the end of it, and deletes it at once when one of you turns it off, blocks the other or deletes the account.
- **Media Detection:** sends the playing track's title, artist and a small copy of its album art to your panels. It reads Windows' own media controls, or MPRIS on Linux.
- **Locks:** each lock's name, its time left (if you show it) and your limits go to your panels. Unlocking is a button in the bridge window, sent straight to Chaster. The combination is shown once and never kept or sent anywhere else.
- **Body page:** the last numbers of each avatar are kept in a file on your PC, `bodies.json`, so you can see them without wearing it. The avatar you wore last is kept in `last-avatar.json` with the names of its parameters, so you can set things up with VRChat closed. `last-avatar.json` is never sent, and `bodies.json` only with "Sync to the website".
- **Your avatar in 3D:** only if you press Send in our Unity package. It writes your avatar, as it is in Unity then, to `models` in the bridge's folder on your PC, and the Body page shows it. The file is never sent anywhere, not with "Sync to the website" or a bug report either, and "Remove" on the Body page deletes it. Nothing is read from VRChat's files.
- **Pregnancy, SPS stats and vore:** the history stays in files on your PC. Only what you show on your panels, or share with a partner as above, is sent. Names you typed for vore never are, except in your own copy with "Sync to the website".
- **Kinks:** only the parts you turn on are sent to your panels, such as how swollen you are, what can be locked on your avatar, that you ask to finish, or that you are under a foot or worshipping one, and how much of it is done. The server keeps them in memory only, except for lines in your activity list when someone locks something on you, takes it off, rewards or punishes you, or starts or ends foot worship. Your numbers and settings stay in files on your PC. Who holds your collar, and the rules and tasks they write, are stored on the server.
- **Hypnosis, spanking, marks and the rest:** each is off until you turn it on. Panels get how deep a trance is, how far slime has you and how full your bladder is while that part is on, and spanks, marks, scent, drunkenness and being exposed only with their own "Show on panels". The name on a scent is only there when a linked partner's own bridge said it was them, and panels get it only with one more switch and never while you stream. Counts, marks and times stay in a file on your PC, without names. The bridge does not know who stands near you.
- **Kinks on real devices:** toys, a haptic vest, shockers, e-stim and time on a real lock join in only if you turn that on, and never above the limits you set for each.
- **Feet:** sensors on your own avatar feel the feet of anyone near you. VRChat doesn't tell whose they are, and the sensors themselves never go to a panel or the server. Your panels only get whether you are under a foot and how often you were stomped, if you show it, and how far a worship is. If you open it, viewers can touch your soles on your panel. Feet, spanks and hot wax can set off your vest, toys, e-stim or a shocker, each only if you turn that on. They never touch a lock.
- **Shocks by themselves:** kicks and births can set off your own shockers, only if you turn that on and pick the shockers.
- **Streaming:** off until you turn it on, and you press Start each time. The bridge gets events from Streamer.bot on your PC and, once signing in there opens, straight from Twitch and Joystick.tv. Your sign-ins, the names and the chat never go to the Nyamote server. It looks in the chat for commands, votes and guesses only, and keeps none of it. `past-streams.json` has the totals of your last streams, without names, and your alert sounds stay on your PC too. The widgets are pages on your PC only, at a secret address, and can't start anything. If you let supporters bring someone in, a 4-digit code goes through the server to the page of the person who waits.
- **Record:** when you press Add, the parameter names, types and labels you picked go to the server, so it can make the controls. What you change while recording stays on your PC until then.
- **Bug reports:** they send your title, your description, this PC's name, the bridge version and your system (for example `windows x86_64`).

The full [privacy policy](https://nyamote.lewdreality.com/privacy) is on the website.

</details>

## 🧩 Source code

| Path | What |
|:--|:--|
| [`bridge/core`](bridge/core) | The bridge without a window: OSC, pairing, the server link and the integrations |
| [`bridge/src-tauri`](bridge/src-tauri) | The desktop app (Tauri 2): window, tray icon and start with Windows |
| [`bridge/ui`](bridge/ui) | The window's HTML, CSS and JavaScript, with no build step |
| [`crates/protocol`](crates/protocol) | Messages and shared rules between the bridge and the server |
| [`mobile/src-tauri`](mobile/src-tauri) | The Android app's shell. Its screens are the website's own code, **which isn't published**, so the app can't be built from here |

<details>
<summary><b>Build it yourself</b></summary>

<br>

You need Windows 10 or 11, or Linux, with [Rust](https://rustup.rs) (stable), the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) and the Tauri CLI:

```sh
cargo install tauri-cli --version "^2"
cd bridge/src-tauri
cargo tauri build
```

The installer is written to `target/release/bundle/nsis/`. On Linux, build with `cargo tauri build --bundles deb,appimage`; the packages go to `target/release/bundle/deb/` and `appimage/`.

Run the tests with `cargo test --workspace`.

</details>

## 📜 License

Copyright © 2026 Nyamote Team. All rights reserved. The source is published so that anyone can read and check it. It is not licensed for reuse or redistribution.

The open-source libraries inside keep their own licences: see [bridge/ui/licenses.txt](bridge/ui/licenses.txt).

<div align="center">
<sub>Nyamote is a fan-made tool. It is not affiliated with VRChat Inc. or with the makers of any app, avatar system or device it works with.</sub>
</div>
