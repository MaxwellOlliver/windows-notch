# Notch

A notch at the top of the Windows desktop with music, quick controls, a volume mixer, clipboard history, a file shelf, an app launcher and a reminder to drink water. Built with Rust, Tauri, React and SQLite.

Hover over the notch to open it, or press Ctrl+Alt+N. Settings open in their own window, from the gear icon or the tray menu.

## Develop

You need Windows 10 (2004) or later, Node.js, Rust, and the Visual Studio C++ build tools.

```
npm install
npm run tauri dev      # run the app
npm run dev            # interface only, in a browser, with sample data
npm run tauri build    # installer in src-tauri/target/release/bundle/nsis
cargo test             # from src-tauri
```

Set `RUST_LOG=notch_lib=debug` for more logging in development.

## Discord

The Discord tab shows who is in your call, who is talking, and buttons for the microphone, sound and leaving. It talks to the Discord desktop app on the same PC, and needs a Discord application:

1. Create an application at https://discord.com/developers/applications.
2. On its OAuth2 page, add the redirect `http://localhost`, turn on **Public Client**, and save.
3. Copy `.env.example` to `.env`, put the application ID in it, and build again. The ID is not a secret, and the client secret is not needed.
4. Press **Sign in** on the Discord tab and accept in Discord.

Discord only lets the application's owner and the testers they invite use this, unless Discord approves the application.

## Layout

- `src-tauri/src/notch.rs`: window position, click-through, hover and full-screen detection
- `src-tauri/src/{media,audio,controls,clipboard,shelf,apps,discord,water}.rs`: one module per feature
- `src-tauri/src/db.rs`: all SQLite access and migrations
- `src/App.tsx`: open and closed states, and the tab bar
- `src/Preferences.tsx`: the settings window (`/?settings` in a browser). `/?slow`, `/?broken` and `/?refused` show the loading and error states, and `/?thirsty` a water reminder
- `src/tabs/`: one component per tab

To add a tab, add a Rust module and its commands in `lib.rs`, its id in `settings.rs`, and a component in `src/tabs/`.

## Data

Everything is stored on the PC, in `%LOCALAPPDATA%\dev.maxwelloliver.notch\notch.db`. Clipboard entries are encrypted for the current Windows account. Copies that password managers mark as private are not saved. The shelf stores file paths, not files. The Discord sign-in is encrypted too, and only the Discord tab uses the internet: for signing in and for profile pictures.
# windows-notch
