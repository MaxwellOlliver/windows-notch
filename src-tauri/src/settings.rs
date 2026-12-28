use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder, window::Color};

use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute},
};

use crate::error::Result;

const WINDOW_LABEL: &str = "settings";

pub const TABS: [&str; 8] = ["music", "controls", "mixer", "clipboard", "shelf", "apps", "discord", "water"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub open_on: OpenOn,
    pub hover_delay_ms: u32,
    /// Monitor device name, or `None` for the main display.
    pub monitor: Option<String>,
    pub hide_in_fullscreen: bool,
    pub start_with_windows: bool,
    pub shortcut: String,
    pub clock_24h: bool,
    pub accent: String,
    pub clipboard_enabled: bool,
    pub clipboard_limit: u32,
    pub water_reminder: bool,
    /// Time between two reminders to drink water.
    pub water_minutes: u32,
    /// Tab order. Hidden tabs keep their place.
    pub tabs: Vec<TabSetting>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OpenOn {
    Hover,
    Click,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TabSetting {
    pub id: String,
    pub visible: bool,
}

/// Opens the settings window, or brings it to the front when it is already open.
///
/// Async because creating a window on the main thread deadlocks on Windows.
#[tauri::command(async)]
pub fn open_settings(app: AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        window.unminimize()?;
        window.set_focus()?;
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(&app, WINDOW_LABEL, WebviewUrl::default())
        .title("Notch settings")
        .inner_size(720.0, 480.0)
        .min_inner_size(600.0, 360.0)
        .visible(false)
        // The page draws its own title bar.
        .decorations(false)
        // Without a frame, a maximized window would look like a full-screen app and hide the notch.
        .maximizable(false)
        .theme(Some(Theme::Dark))
        // The page's own color, so the window does not flash white while it loads.
        .background_color(Color(0x0b, 0x0c, 0x10, 0xff))
        .build()?;
    remove_border(HWND(window.hwnd()?.0));
    // Open on the same display as the notch. Moving there first applies that display's scale.
    let notch = app.get_webview_window(crate::notch::LABEL);
    if let Some(monitor) = notch.and_then(|w| w.current_monitor().ok().flatten()) {
        window.set_position(*monitor.position())?;
    }
    window.center()?;
    window.show()?;
    window.set_focus()?;
    Ok(())
}

/// Windows 11 draws a thin line around the window, and a row of its own title bar shows at the top.
/// Hiding both this way keeps the shadow and the round corners.
fn remove_border(window: HWND) {
    // The sidebar and the page are both close to black.
    for (attribute, color) in [(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE), (DWMWA_CAPTION_COLOR, 0)] {
        // Windows 10 does not know these colors and refuses, which is fine.
        let _ = unsafe { DwmSetWindowAttribute(window, attribute, (&raw const color).cast(), size_of_val(&color) as u32) };
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open_on: OpenOn::Hover,
            hover_delay_ms: 120,
            monitor: None,
            hide_in_fullscreen: true,
            start_with_windows: false,
            shortcut: "Ctrl+Alt+N".into(),
            clock_24h: true,
            accent: "#7cc4ff".into(),
            clipboard_enabled: true,
            clipboard_limit: 100,
            water_reminder: false,
            water_minutes: 60,
            tabs: TABS.iter().map(|id| TabSetting { id: (*id).into(), visible: true }).collect(),
        }
    }
}

impl Settings {
    /// Clamps values and makes sure every known tab appears exactly once.
    pub fn normalized(mut self) -> Self {
        self.hover_delay_ms = self.hover_delay_ms.min(1000);
        self.clipboard_limit = self.clipboard_limit.clamp(10, 500);
        self.water_minutes = self.water_minutes.clamp(1, 24 * 60);
        self.shortcut = self.shortcut.trim().to_owned();
        let hex = self.accent.strip_prefix('#').unwrap_or_default();
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.accent = Self::default().accent;
        }
        let mut seen = Vec::new();
        self.tabs.retain(|tab| {
            let keep = TABS.contains(&tab.id.as_str()) && !seen.contains(&tab.id);
            seen.push(tab.id.clone());
            keep
        });
        for id in TABS {
            if !self.tabs.iter().any(|tab| tab.id == id) {
                self.tabs.push(TabSetting { id: id.into(), visible: true });
            }
        }
        if self.tabs.iter().all(|tab| !tab.visible) {
            self.tabs[0].visible = true;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizing_repairs_bad_values() {
        let tab = |id: &str, visible| TabSetting { id: id.into(), visible };
        let fixed = Settings {
            accent: "red;}".into(),
            clipboard_limit: 0,
            hover_delay_ms: 99_999,
            tabs: vec![tab("shelf", false), tab("nope", true), tab("shelf", true)],
            ..Settings::default()
        }
        .normalized();
        assert_eq!(fixed.accent, "#7cc4ff");
        assert_eq!((fixed.clipboard_limit, fixed.hover_delay_ms), (10, 1000));
        assert_eq!(fixed.tabs.len(), TABS.len());
        assert_eq!(fixed.tabs[0], tab("shelf", false));
    }

    #[test]
    fn one_tab_always_stays_visible() {
        let mut settings = Settings::default();
        settings.tabs.iter_mut().for_each(|tab| tab.visible = false);
        assert!(settings.normalized().tabs[0].visible);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"clock24h":false}"#).unwrap();
        assert!(!settings.clock_24h);
        assert_eq!(settings.shortcut, "Ctrl+Alt+N");
    }
}
