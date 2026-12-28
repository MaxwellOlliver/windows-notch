# Notch

A notch at the top of the Windows desktop with music, quick controls, a volume mixer, clipboard history, a file shelf and an app launcher. Built with Rust, Tauri, React and SQLite.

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

## Layout

- `src-tauri/src/notch.rs`: window position, click-through, hover and full-screen detection
- `src-tauri/src/{media,audio,controls,clipboard,shelf,apps}.rs`: one module per feature
- `src-tauri/src/db.rs`: all SQLite access and migrations
- `src/App.tsx`: open and closed states, and the tab bar
- `src/Preferences.tsx`: the settings window (`/?settings` in a browser)
- `src/tabs/`: one component per tab

To add a tab, add a Rust module and its commands in `lib.rs`, its id in `settings.rs`, and a component in `src/tabs/`.

## Data

Everything stays on the PC, in `%LOCALAPPDATA%\dev.maxwelloliver.notch\notch.db`. Clipboard entries are encrypted for the current Windows account. Copies that password managers mark as private are not saved. The shelf stores file paths, not files.
# windows-notch
