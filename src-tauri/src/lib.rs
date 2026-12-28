//! A notch for Windows. Rust owns every system call and all stored data. The React interface
//! draws the state it is sent and calls the commands registered here.

#![cfg(windows)]

mod apps;
mod audio;
mod clipboard;
mod controls;
mod db;
mod discord;
mod error;
mod media;
mod notch;
mod settings;
mod shelf;
mod water;
mod win;

use std::sync::RwLock;

use tauri::{
    AppHandle, Emitter, Manager, State,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{
    db::Db,
    error::{Error, Result},
    settings::Settings,
};

pub struct AppState {
    db: Db,
    settings: RwLock<Settings>,
    notch: notch::Notch,
    media: media::Media,
    clipboard: clipboard::Clipboard,
    discord: discord::Discord,
    apps: apps::Apps,
    water: water::Water,
    shell: win::ShellThread,
}

impl AppState {
    fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }
}

/// The tray's copy of the clipboard switch, kept in step with the settings.
struct ClipboardToggle(CheckMenuItem<tauri::Wry>);

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings()
}

/// Checks, applies and stores new settings, and returns what was stored.
#[tauri::command(async)]
fn save_settings(app: AppHandle, settings: Settings) -> Result<Settings> {
    let state = app.state::<AppState>();
    let settings = settings.normalized();
    let before = state.settings();

    if settings.shortcut != before.shortcut {
        register_shortcut(&app, &settings.shortcut).inspect_err(|_| {
            let _ = register_shortcut(&app, &before.shortcut);
        })?;
    }
    if settings.start_with_windows != before.start_with_windows {
        let autostart = app.autolaunch();
        let change = if settings.start_with_windows { autostart.enable() } else { autostart.disable() };
        change.map_err(|e| Error::msg(format!("Could not change startup: {e}")))?;
    }
    state.db.save_settings(&settings)?;
    *state.settings.write().unwrap() = settings.clone();
    let _ = app.state::<ClipboardToggle>().0.set_checked(settings.clipboard_enabled);
    app.emit("settings", &settings)?;
    water::apply(&app, &settings);
    Ok(settings)
}

fn register_shortcut(app: &AppHandle, shortcut: &str) -> Result<()> {
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| Error::msg(e.to_string()))?;
    if shortcut.is_empty() {
        return Ok(());
    }
    shortcuts
        .on_shortcut(shortcut, |app, _, event| {
            if event.state() == ShortcutState::Pressed {
                let _ = app.emit("toggle", ());
            }
        })
        .map_err(|_| Error::msg(format!("{shortcut} is not a valid shortcut, or another app uses it")))
}

fn build_tray(app: &AppHandle) -> Result<()> {
    let settings = app.state::<AppState>().settings();
    let open = MenuItem::with_id(app, "open", "Open notch", true, None::<&str>)?;
    let preferences = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let clips = CheckMenuItem::with_id(
        app,
        "clipboard",
        "Save clipboard history",
        true,
        settings.clipboard_enabled,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &preferences, &clips, &line, &quit])?;
    app.manage(ClipboardToggle(clips));

    let mut tray = TrayIconBuilder::new()
        .tooltip("Notch")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => drop(app.emit("open", ())),
            "settings" => {
                // Menu events arrive on the main thread, where a window cannot be created.
                let app = app.clone();
                std::thread::spawn(move || {
                    if let Err(e) = settings::open_settings(app) {
                        log::error!("could not open settings: {e}");
                    }
                });
            }
            "clipboard" => {
                let mut settings = app.state::<AppState>().settings();
                settings.clipboard_enabled = !settings.clipboard_enabled;
                if let Err(e) = save_settings(app.clone(), settings) {
                    log::error!("could not change clipboard history: {e}");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let click = matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            );
            if click {
                let _ = tray.app_handle().emit("open", ());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn setup(app: &AppHandle) -> Result<()> {
    let folder = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    let db = Db::open(&folder.join("notch.db"))?;
    let settings = db.load_settings()?;
    app.manage(AppState {
        db,
        settings: RwLock::new(settings.clone()),
        notch: Default::default(),
        media: Default::default(),
        clipboard: Default::default(),
        discord: Default::default(),
        apps: Default::default(),
        water: Default::default(),
        shell: win::ShellThread::spawn(),
    });

    build_tray(app)?;
    // Another app may own the shortcut. The notch still opens by hover and from the tray.
    if let Err(e) = register_shortcut(app, &settings.shortcut) {
        log::warn!("{e}");
    }
    let window = notch::create(app)?;
    notch::watch(app.clone(), window);
    media::watch(app.clone());
    audio::watch_level(app.clone());
    clipboard::watch(app.clone());
    discord::watch(app.clone());
    water::apply(app, &settings);
    water::watch(app.clone());
    Ok(())
}

pub fn run() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    tauri::Builder::default()
        // Must come first, so a second start only opens the running notch.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = app.emit("open", ());
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_drag::init())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            settings::open_settings,
            notch::set_notch_size,
            notch::set_dragging_out,
            notch::take_focus,
            notch::release_focus,
            notch::list_monitors,
            media::get_media,
            media::media_action,
            audio::get_mixer,
            audio::set_app_volume,
            audio::set_output,
            audio::set_microphone_muted,
            controls::get_controls,
            controls::set_radio,
            controls::set_dark_mode,
            controls::get_brightness,
            controls::set_brightness,
            controls::get_battery,
            controls::power,
            controls::open_tool,
            discord::get_discord,
            discord::discord_action,
            water::get_water,
            water::water_action,
            clipboard::list_clips,
            clipboard::copy_clip,
            clipboard::pin_clip,
            clipboard::delete_clip,
            clipboard::clear_clips,
            shelf::list_shelf,
            shelf::add_to_shelf,
            shelf::remove_from_shelf,
            shelf::clear_shelf,
            shelf::open_path,
            shelf::reveal_path,
            shelf::file_icon,
            apps::list_apps,
            apps::app_icon,
            apps::launch,
            apps::list_pins,
            apps::pin_app,
            apps::pin_path,
            apps::unpin,
        ])
        .setup(|app| Ok(setup(app.handle())?))
        .run(tauri::generate_context!())
        .expect("could not start Notch");
}
