//! The app launcher: every app in the Start menu, plus pinned apps and files.

use std::{collections::HashMap, sync::Mutex};

use serde::Serialize;
use tauri::State;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, PROPERTYKEY},
        Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath},
        System::Com::CoTaskMemFree,
        UI::{
            Input::KeyboardAndMouse::{INPUT, INPUT_KEYBOARD, SendInput},
            Shell::{
                BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
            },
            WindowsAndMessaging::{
                EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
                IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow,
            },
        },
    },
    core::{BOOL, HSTRING, Interface, PWSTR},
};

use crate::{
    AppState,
    db::Pin,
    error::{Error, Result},
    shelf::{display_name, open_path},
    win::{init_com, process_path, shell_icon, shell_open},
};

const APPS_FOLDER: &str = "shell:AppsFolder";

#[derive(Debug, Clone, Serialize)]
pub struct App {
    /// The name Windows uses to start the app (its AppUserModelID).
    id: String,
    name: String,
    /// The program the Start menu entry points to, when it is a classic app.
    #[serde(skip)]
    target: Option<String>,
}

#[derive(Default)]
pub struct Apps {
    found: Mutex<HashMap<String, App>>,
    icons: Mutex<HashMap<String, String>>,
}

unsafe fn take_string(text: PWSTR) -> String {
    unsafe {
        let value = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        value
    }
}

unsafe fn shell_property(item: &IShellItem, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let text = item.cast::<IShellItem2>().ok()?.GetString(key).ok()?;
        Some(take_string(text)).filter(|value| !value.is_empty())
    }
}

/// Reads the Start menu's app list. Call this on the shell thread.
fn enumerate() -> Result<Vec<App>> {
    let mut apps = Vec::new();
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(APPS_FOLDER), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            let _ = items.Next(&mut next, None);
            let [Some(item)] = next else { break };
            let (Ok(id), Ok(name)) =
                (item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING), item.GetDisplayName(SIGDN_NORMALDISPLAY))
            else {
                continue;
            };
            apps.push(App {
                id: take_string(id),
                name: take_string(name),
                target: shell_property(&item, &PKEY_Link_TargetParsingPath),
            });
        }
    }
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    Ok(apps)
}

#[tauri::command(async)]
pub fn list_apps(state: State<AppState>) -> Result<Vec<App>> {
    let apps = state.shell.run(enumerate)?;
    *state.apps.found.lock().unwrap() = apps.iter().map(|app| (app.id.clone(), app.clone())).collect();
    Ok(apps)
}

/// The icon for an app id, or for a program or file path.
#[tauri::command(async)]
pub fn app_icon(state: State<AppState>, id: String, path: bool) -> Result<String> {
    if let Some(icon) = state.apps.icons.lock().unwrap().get(&id) {
        return Ok(icon.clone());
    }
    let name = if path { id.clone() } else { format!("{APPS_FOLDER}\\{id}") };
    let icon = state.shell.run(move || shell_icon(&name, 64, false))?;
    state.apps.icons.lock().unwrap().insert(id, icon.clone());
    Ok(icon)
}

/// Brings the app to the front if it is open, otherwise starts it.
#[tauri::command(async)]
pub fn launch(state: State<AppState>, id: String, kind: String) -> Result<()> {
    if kind == "path" {
        return open_path(id);
    }
    if !state.apps.found.lock().unwrap().contains_key(&id) {
        list_apps(state.clone())?;
    }
    let app = state.apps.found.lock().unwrap().get(&id).cloned();
    let app = app.ok_or_else(|| Error::msg("That app is no longer installed"))?;
    if let Some(window) = find_window(&app) {
        activate(window);
        return Ok(());
    }
    state.shell.run(move || shell_open(&format!("{APPS_FOLDER}\\{}", app.id)))
}

fn find_window(app: &App) -> Option<HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0 {
                (*(list.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }
    // File Explorer also owns the desktop and taskbar, so opening a new window is the safe choice.
    let target = app.target.as_deref().filter(|t| !t.to_lowercase().ends_with("\\explorer.exe"));
    init_com();
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut windows as isize));
        windows.into_iter().find(|&window| match window_app_id(window) {
            // Installed web apps share the browser's program, so an explicit id decides alone.
            Some(id) => id == app.id,
            None => target.is_some_and(|target| {
                window_program(window).is_some_and(|path| path.eq_ignore_ascii_case(target))
            }),
        })
    }
}

unsafe fn window_app_id(window: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?.to_string();
        (!value.is_empty()).then_some(value)
    }
}

/// Tells which programs belong to an app that plays media.
pub struct Player {
    pub id: String,
    /// The program behind the app's window or Start menu entry.
    program: Option<String>,
}

impl Player {
    pub fn find(state: &AppState, id: String) -> Self {
        let app = App { id: id.clone(), name: String::new(), target: None };
        let program = find_window(&app).and_then(window_program).or_else(|| {
            let name = HSTRING::from(format!("{APPS_FOLDER}\\{id}"));
            let target = state.shell.run(move || unsafe {
                let item: IShellItem = SHCreateItemFromParsingName(&name, None)?;
                Ok(shell_property(&item, &PKEY_Link_TargetParsingPath))
            });
            target.ok().flatten()
        });
        Self { id, program }
    }

    /// Whether there is any way to recognize the app's programs.
    pub fn known(&self) -> bool {
        self.program.is_some() || self.id.contains('!') || self.id.to_lowercase().ends_with(".exe")
    }

    pub fn runs(&self, path: &str) -> bool {
        self.program.as_deref().is_some_and(|program| program.eq_ignore_ascii_case(path))
            || path.rsplit('\\').next().is_some_and(|file| file.eq_ignore_ascii_case(&self.id))
            || in_package(path, &self.id)
    }
}

/// Store apps have ids like `Name_publisher!App` and folders like `Name_1.0_x64__publisher`.
fn in_package(path: &str, id: &str) -> bool {
    let family = id.split_once('!').and_then(|(family, _)| family.rsplit_once('_'));
    family.is_some_and(|(name, publisher)| {
        path.split('\\').any(|folder| {
            folder.strip_prefix(name).is_some_and(|rest| rest.starts_with('_'))
                && folder.strip_suffix(publisher).is_some_and(|rest| rest.ends_with('_'))
        })
    })
}

fn window_program(window: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    process_path(pid)
}

fn activate(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        // Windows only lets the process that received the last input change the active window.
        // The click went to the web view's process, so send ourselves an empty key event first.
        let input = INPUT { r#type: INPUT_KEYBOARD, ..Default::default() };
        SendInput(&[input], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(window);
    }
}

#[tauri::command(async)]
pub fn list_pins(state: State<AppState>) -> Result<Vec<Pin>> {
    state.db.pin_list()
}

#[tauri::command(async)]
pub fn pin_app(state: State<AppState>, id: String, name: String) -> Result<()> {
    state.db.pin_add(&Pin { id, kind: "app".into(), name })
}

#[tauri::command(async)]
pub fn pin_path(state: State<AppState>, path: String) -> Result<()> {
    state.db.pin_add(&Pin { name: display_name(&path), id: path, kind: "path".into() })
}

#[tauri::command(async)]
pub fn unpin(state: State<AppState>, id: String) -> Result<()> {
    state.db.pin_remove(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: &str, program: Option<&str>) -> Player {
        Player { id: id.into(), program: program.map(Into::into) }
    }

    #[test]
    fn store_apps_match_their_package_folder() {
        let dia = player("TheBrowserCompany.Dia_ttt1ap7aakyb4!Dia", None);
        assert!(dia.known());
        assert!(dia.runs(r"C:\Program Files\WindowsApps\TheBrowserCompany.Dia_1.12.1.3_x64__ttt1ap7aakyb4\Dia.exe"));
        assert!(!dia.runs(r"C:\Program Files\WindowsApps\TheBrowserCompany.Other_1.0_x64__ttt1ap7aakyb4\Other.exe"));
        assert!(!dia.runs(r"C:\Users\me\AppData\Local\Discord\app-1.0\Discord.exe"));
    }

    #[test]
    fn classic_apps_match_their_program() {
        assert!(player("Spotify.exe", None).runs(r"C:\Users\me\AppData\Roaming\Spotify\Spotify.exe"));
        let chrome = player("Chrome", Some(r"C:\Chrome\chrome.exe"));
        assert!(chrome.known() && chrome.runs(r"C:\chrome\Chrome.exe"));
        assert!(!chrome.runs(r"C:\Discord\Discord.exe"));
        assert!(!player("Unknown", None).known());
    }
}
