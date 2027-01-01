<div align="center">

<img src="src-tauri/icons/128x128.png" alt="" width="72">

# Notch

**A notch for the top of your Windows desktop.**<br>
Music, quick controls, clipboard history, files, apps and your Discord call, one hover away.

![Windows 10 2004+](https://img.shields.io/badge/Windows-10%20(2004)%2B-0078D4)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-B7410E?logo=rust&logoColor=white)
![React 19](https://img.shields.io/badge/React-19-20232A?logo=react)

<img src="docs/images/music.png" alt="The open notch showing the song that is playing, with its cover, timeline and playback buttons" width="820">

[Features](#features) · [Install](#install) · [Use](#use) · [Settings](#settings) · [Discord](#set-up-discord) · [Privacy](#privacy) · [Develop](#develop)

</div>

## Features

Closed, the notch is a small pill with the clock, or with the current song and bars that move with its sound.

<img src="docs/images/closed.png" alt="The closed notch with a song title and sound bars" width="100%">

Open, it has eight tabs. You can reorder them and hide the ones you don't use.

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/images/controls.png" alt="Quick controls tab"><br>
<b>Quick controls</b><br>
Wi-Fi, Bluetooth, microphone, dark mode, volume and brightness. Shortcuts to Windows tools, and buttons to lock, sleep, restart or shut down.
</td>
<td width="50%" valign="top">
<img src="docs/images/mixer.png" alt="Volume mixer tab"><br>
<b>Volume mixer</b><br>
Set the volume of each app that uses sound, or mute it.
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/images/clipboard.png" alt="Clipboard tab"><br>
<b>Clipboard</b><br>
A searchable, encrypted history of the text and pictures you copy. Click an entry to copy it again, and pin the ones to keep.
</td>
<td valign="top">
<img src="docs/images/shelf.png" alt="File shelf tab"><br>
<b>File shelf</b><br>
Drag files onto the notch, then drag them out wherever you need them. The originals never move.
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/images/apps.png" alt="Apps tab"><br>
<b>Apps</b><br>
Search everything in the Start menu and press <kbd>Enter</kbd> to open the first match. If the app is already open, the notch brings it to the front.
</td>
<td valign="top">
<img src="docs/images/discord.png" alt="Discord tab"><br>
<b>Discord</b><br>
See who is in your call and who is talking. Mute, deafen or leave. Needs a <a href="#set-up-discord">one-time setup</a>.
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/images/water.png" alt="Drink water tab"><br>
<b>Drink water</b><br>
A reminder as often as you choose, from every minute to once a day. Off until you start it.
</td>
<td valign="top">
<img src="docs/images/reminder.png" alt="A reminder to drink water, shown as a small card"><br>
<b>Reminders</b><br>
When it is time to drink, the notch grows into a small card. Mark the glass as done, or ask again in 10 minutes.
</td>
</tr>
</table>

**Music**, at the top of this page, works with any app that reports to the Windows media controls.

The screenshots use the sample data from [browser mode](#work-on-the-interface-in-a-browser). On your PC, apps and files show their own icons.

## Install

There is no download yet, so build the installer yourself. You need:

- Windows 10 version 2004 or later
- [Node.js](https://nodejs.org) 20.19+ or 22.12+
- [Rust](https://rustup.rs) 1.88 or later
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the **Desktop development with C++** workload

```powershell
git clone https://github.com/MaxwellOlliver/windows-notch.git
cd windows-notch
npm install
npm run tauri build
```

Then run the installer from `src-tauri\target\release\bundle\nsis`. It installs for your Windows account only.

To use the Discord tab, [set it up](#set-up-discord) before you build.

## Use

| To | Do this |
| --- | --- |
| Open the notch | Hover over it, press <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd>, or click the tray icon |
| Close it | Move the mouse away, or press <kbd>Esc</kbd> |
| Keep a file | Drag it onto the notch |
| Open the Windows settings for Wi-Fi, Bluetooth or sound | Right-click the Wi-Fi, Bluetooth or Microphone button |
| Pause clipboard history | Right-click the tray icon and clear **Save clipboard history** |
| Quit | Right-click the tray icon and choose **Quit** |

The notch hides while another app is full screen, so it stays out of games and videos.

## Settings

Open them from the gear in the notch or from the tray menu. Changes apply at once.

<table>
<tr>
<td width="50%"><img src="docs/images/settings-general.png" alt="General settings"></td>
<td width="50%"><img src="docs/images/settings-appearance.png" alt="Appearance settings"></td>
</tr>
</table>

| Category | Setting | Default |
| --- | --- | --- |
| General | Open on hover or on click | Hover |
| | Keyboard shortcut | `Ctrl+Alt+N` |
| | Display to show the notch on (with more than one) | Main display |
| | Start with Windows | Off |
| | Hide when an app is full screen | On |
| Appearance | Accent color | Sky |
| | 24-hour clock | On |
| Tabs | Order and visibility | All shown |
| Clipboard | Save clipboard history | On |
| | Entries to keep, not counting pinned ones | 100 |

## Set up Discord

The Discord tab talks to the Discord desktop app on the same PC, through a Discord application that you create:

1. Create an application in the [Discord developer portal](https://discord.com/developers/applications).
2. On its **OAuth2** page, add the redirect `http://localhost`, turn on **Public Client**, and save.
3. Copy `.env.example` to `.env` and add the application ID. The ID is not a secret, and you don't need the client secret.

   ```ini
   DISCORD_CLIENT_ID=your-application-id
   ```

4. Build the app again. The ID is built into it.
5. Press **Sign in** on the Discord tab, then accept in Discord.

> [!NOTE]
> Unless Discord approves the application, only its owner and the testers they invite can sign in.

## Privacy

Everything Notch saves stays on your PC, in `%LOCALAPPDATA%\dev.maxwelloliver.notch\notch.db`.

- **Clipboard entries** are encrypted with Windows data protection, for your Windows account only. Copies that password managers mark as private are skipped.
- **The shelf** saves the paths of files, not their contents.
- **The Discord sign-in** is encrypted in the same way.
- **The internet** is used only by the Discord tab, to sign in and to load pictures.

## Troubleshooting

| Problem | What to check |
| --- | --- |
| The shortcut does nothing | Another app may use it. Choose a different one in **Settings > General**. |
| There is no brightness slider | The screen can't be controlled. External monitors need DDC/CI, often a setting in the monitor's own menu. |
| Wi-Fi or Bluetooth won't switch | Allow it in Windows, under **Settings > Privacy & security > Radios**. |
| "Discord is not set up" | The app was built without `DISCORD_CLIENT_ID`. Add it to `.env` and build again. |
| Discord reports a missing `redirect_uri` | Add the redirect `http://localhost` in the developer portal and save. |

## Develop

With the [requirements](#install) installed:

| Command | What it does |
| --- | --- |
| `npm run tauri dev` | Runs the app and reloads on changes |
| `npm run dev` | Runs only the interface, in a browser with sample data |
| `npm run typecheck` | Checks the TypeScript |
| `cargo test` (in `src-tauri`) | Runs the Rust tests |
| `npm run tauri build` | Builds the installer |

Only one copy of Notch runs at a time, so quit the installed one before `npm run tauri dev`. For more logging, set `$env:RUST_LOG = "notch_lib=debug"` first.

### Work on the interface in a browser

`npm run dev` serves the interface at <http://localhost:1420>, with sample data in place of Windows. Add these to the address to see other states:

| Address | Shows |
| --- | --- |
| `/?settings` | The settings window |
| `/?slow` | Tabs while they load |
| `/?broken` | Tabs that fail to load |
| `/?refused` | Actions that fail |
| `/?thirsty` | A reminder to drink water |

### How it works

Rust makes every system call and owns all stored data. React draws the state it receives and calls Rust commands. The two talk through Tauri's commands and events.

```mermaid
flowchart LR
    UI["React interface<br>src/"]
    Core["Rust<br>src-tauri/src/"]
    Win["Windows"]
    Discord["Discord desktop app"]
    DB[("SQLite<br>notch.db")]

    UI -- commands --> Core
    Core -- events --> UI
    Core <--> Win
    Core <--> Discord
    Core <--> DB
```

The notch window is larger than the pill you see, so animations never resize it. Rust watches the mouse and lets clicks pass through everywhere except over the notch itself.

### Project layout

```text
src/                   Interface (React, TypeScript)
├─ App.tsx             Closed, card and open states, and the tab bar
├─ Preferences.tsx     Settings window
├─ tabs/               One component per tab
└─ lib/
   ├─ api.ts           Every Rust command, with its types
   └─ mocks.ts         Sample data for the browser
src-tauri/src/         Windows side (Rust)
├─ lib.rs              Startup, tray menu and the list of commands
├─ notch.rs            Window position, mouse and full-screen detection
├─ settings.rs         Settings, their defaults and the settings window
├─ db.rs               All SQLite access and migrations
├─ win.rs              Shared Windows helpers: encryption, icons, opening files
└─ media, audio, controls, clipboard, shelf, apps, discord, water
                       One module per feature
```

### Add a tab

1. Write a Rust module for the feature in `src-tauri/src/`, and register its commands in `lib.rs`.
2. Add the tab's id to `TABS` in `settings.rs`, and to `TabId` in `src/lib/api.ts`.
3. Add the commands to `src/lib/api.ts`, and sample answers to `src/lib/mocks.ts`.
4. Create the component in `src/tabs/`, add its name and icon to `tabs.ts`, and show it in `App.tsx`.
