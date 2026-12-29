//! The notch window: where it sits, when it takes the mouse, and when it hides.
//!
//! The window is larger than the visible notch, so animation never resizes it. A thread watches
//! the cursor and lets clicks through everywhere except over the notch itself. Watching from Rust
//! also works while the user drags a file, when the web page gets no mouse events.

use std::{
    ffi::c_void,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
        WindowsAndMessaging::{
            GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongW,
            GetWindowRect, IsWindow, SW_HIDE, SW_SHOWNOACTIVATE, SetForegroundWindow, ShowWindow,
            WS_CAPTION,
        },
    },
};

use crate::{AppState, error::Result};

pub const LABEL: &str = "notch";
/// Window size in logical pixels. The open notch must fit inside, shadow included.
const WINDOW: (f64, f64) = (760.0, 440.0);
/// Extra room around the open notch, so brushing past the edge does not close it.
const MARGIN: f64 = 6.0;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

pub struct Notch {
    /// Size of the notch in logical pixels, measured from the top of the screen and reported by
    /// the interface. Includes the gap above the pill.
    size: Mutex<Size>,
    /// The user is dragging a shelf file out, so the window must not catch the drop.
    dragging_out: AtomicBool,
    hidden: AtomicBool,
    /// Window that had the keyboard before the notch took it.
    previous_focus: AtomicIsize,
}

impl Default for Notch {
    fn default() -> Self {
        Self {
            size: Mutex::new(Size { width: 0.0, height: 0.0 }),
            dragging_out: AtomicBool::new(false),
            hidden: AtomicBool::new(false),
            previous_focus: AtomicIsize::new(0),
        }
    }
}

impl Notch {
    pub fn hidden(&self) -> bool {
        self.hidden.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Screen {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
}

impl From<&Monitor> for Screen {
    fn from(monitor: &Monitor) -> Self {
        Self {
            x: monitor.position().x,
            y: monitor.position().y,
            width: monitor.size().width,
            height: monitor.size().height,
            scale: monitor.scale_factor(),
        }
    }
}

impl Screen {
    fn window(&self) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
        let width = (WINDOW.0 * self.scale).round() as u32;
        let height = (WINDOW.1 * self.scale).round() as u32;
        let x = self.x + (self.width as i32 - width as i32) / 2;
        (PhysicalPosition::new(x, self.y), PhysicalSize::new(width, height))
    }

    fn over_notch(&self, size: Size, margin: f64, x: i32, y: i32) -> bool {
        let half = (size.width / 2.0 + margin) * self.scale;
        let center = self.x as f64 + self.width as f64 / 2.0;
        let bottom = self.y as f64 + (size.height + margin) * self.scale;
        let (x, y) = (x as f64, y as f64);
        size.width > 0.0 && (x - center).abs() <= half && y >= self.y as f64 && y < bottom
    }
}

#[derive(Serialize)]
pub struct MonitorInfo {
    name: String,
    label: String,
    primary: bool,
}

pub fn create(app: &AppHandle) -> Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title("Notch")
        .inner_size(WINDOW.0, WINDOW.1)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    Ok(window)
}

fn chosen_screen(app: &AppHandle) -> Option<Screen> {
    let wanted = app.state::<AppState>().settings().monitor;
    let monitors = app.available_monitors().ok()?;
    let by_name = wanted.and_then(|name| monitors.iter().find(|m| m.name() == Some(&name)).map(Screen::from));
    by_name
        .or_else(|| app.primary_monitor().ok().flatten().as_ref().map(Screen::from))
        .or_else(|| monitors.first().map(Screen::from))
}

pub fn watch(app: AppHandle, window: WebviewWindow) {
    thread::Builder::new()
        .name("notch".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            let notch = &state.notch;
            let mut screen: Option<Screen> = None;
            // Whether the window takes the mouse, and whether the user is pointing at the notch.
            let (mut catching, mut inside) = (false, false);
            // The mouse button is down, and whether it went down on the notch.
            let (mut pressed, mut pressed_inside) = (false, false);
            let mut focused = false;
            let own_window = hwnd(&window);
            let mut slow_check = Instant::now() - Duration::from_secs(5);

            loop {
                if slow_check.elapsed() >= Duration::from_millis(500) {
                    slow_check = Instant::now();
                    screen = chosen_screen(&app).or(screen);
                    // Windows moves the window when displays come and go, such as after sleep, so
                    // check where it really is. Elsewhere it would not notice the mouse.
                    if let Some(screen) = screen
                        && own_window.is_some_and(|w| !is_placed(w, &screen))
                    {
                        place(&window, screen);
                    }
                    let hide = state.settings().hide_in_fullscreen
                        && screen.is_some_and(|s| fullscreen_on(&s));
                    if hide != notch.hidden.swap(hide, Ordering::Relaxed) {
                        if hide {
                            (catching, inside) = (false, false);
                            let _ = window.set_ignore_cursor_events(true);
                            let _ = app.emit("notch-hover", false);
                        }
                        show(&window, !hide);
                    }
                }
                let (Some(screen), false) = (screen, notch.hidden.load(Ordering::Relaxed)) else {
                    thread::sleep(Duration::from_millis(250));
                    continue;
                };

                // The web view moves focus between its own windows, so ask Windows which is active.
                let active = own_window == Some(unsafe { GetForegroundWindow() });
                if active != focused {
                    focused = active;
                    let _ = app.emit("notch-focus", focused);
                }

                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
                    let size = *notch.size.lock().unwrap();
                    let margin = if catching { MARGIN } else { 0.0 };
                    let over = screen.over_notch(size, margin, cursor.x, cursor.y);
                    let down = unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) } < 0;
                    if down != pressed {
                        pressed = down;
                        pressed_inside = down && over;
                    }
                    let out = notch.dragging_out.load(Ordering::Relaxed);
                    // Keep a slider drag alive when it wanders off the notch.
                    let catch = !out && (over || pressed_inside);
                    if catch != catching {
                        catching = catch;
                        let _ = window.set_ignore_cursor_events(!catching);
                    }
                    // Dragging a window across the top must not open the notch. Dragged files do,
                    // through the web view's own drop events.
                    let point = catch && (!pressed || pressed_inside);
                    if point != inside {
                        inside = point;
                        let _ = app.emit("notch-hover", inside);
                    }
                }
                thread::sleep(Duration::from_millis(30));
            }
        })
        .expect("could not start the notch thread");
}

fn place(window: &WebviewWindow, screen: Screen) {
    let (position, size) = screen.window();
    // Position first: moving to a screen with another scale makes Windows resize the window.
    let _ = window.set_position(position);
    let _ = window.set_size(size);
    let _ = window.set_position(position);
}

fn is_placed(window: HWND, screen: &Screen) -> bool {
    let (position, size) = screen.window();
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.is_ok()
        && (rect.left, rect.top) == (position.x, position.y)
        && (rect.right - rect.left, rect.bottom - rect.top) == (size.width as i32, size.height as i32)
}

fn hwnd(window: &WebviewWindow) -> Option<HWND> {
    // Tauri uses its own version of the `windows` crate, so pass the raw handle across.
    window.hwnd().ok().map(|h| HWND(h.0 as *mut c_void))
}

/// Shows or hides without taking the keyboard, which `WebviewWindow::show` would do.
fn show(window: &WebviewWindow, visible: bool) {
    if let Some(hwnd) = hwnd(window) {
        let _ = unsafe { ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
    }
}

/// True when the active window covers the whole screen, such as a game or a video.
fn fullscreen_on(screen: &Screen) -> bool {
    unsafe {
        let window = GetForegroundWindow();
        let mut rect = RECT::default();
        if window.is_invalid() || GetWindowRect(window, &mut rect).is_err() {
            return false;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let area = info.rcMonitor;
        let covers = rect.left <= area.left
            && rect.top <= area.top
            && rect.right >= area.right
            && rect.bottom >= area.bottom;
        // A maximized window can also cover the screen when the taskbar hides itself.
        let caption = GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        (area.left, area.top) == (screen.x, screen.y) && covers && !caption && !is_shell(window)
    }
}

unsafe fn is_shell(window: HWND) -> bool {
    let mut name = [0u16; 64];
    let length = unsafe { GetClassNameW(window, &mut name) } as usize;
    // The desktop itself, and the task view and Start overlays.
    ["Progman", "WorkerW", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow"]
        .contains(&String::from_utf16_lossy(&name[..length]).as_str())
}

#[tauri::command]
pub fn set_notch_size(state: tauri::State<AppState>, size: Size) {
    *state.notch.size.lock().unwrap() = size;
}

#[tauri::command]
pub fn set_dragging_out(state: tauri::State<AppState>, active: bool) {
    state.notch.dragging_out.store(active, Ordering::Relaxed);
}

/// Gives the notch the keyboard so the user can type in it.
#[tauri::command(async)]
pub fn take_focus(state: tauri::State<AppState>, window: WebviewWindow) -> Result<()> {
    let current = unsafe { GetForegroundWindow() };
    if hwnd(&window) != Some(current) {
        state.notch.previous_focus.store(current.0 as isize, Ordering::Relaxed);
    }
    window.set_focusable(true)?;
    window.set_focus()?;
    Ok(())
}

/// Hands the keyboard back to the window that had it.
#[tauri::command(async)]
pub fn release_focus(state: tauri::State<AppState>, window: WebviewWindow) -> Result<()> {
    let previous = HWND(state.notch.previous_focus.swap(0, Ordering::Relaxed) as *mut c_void);
    let has_focus = hwnd(&window) == Some(unsafe { GetForegroundWindow() });
    if has_focus && unsafe { IsWindow(Some(previous)) }.as_bool() {
        let _ = unsafe { SetForegroundWindow(previous) };
    }
    window.set_focusable(false)?;
    Ok(())
}

#[tauri::command(async)]
pub fn list_monitors(app: AppHandle) -> Result<Vec<MonitorInfo>> {
    let primary = app.primary_monitor()?.and_then(|m| m.name().cloned());
    Ok(app
        .available_monitors()?
        .iter()
        .enumerate()
        .filter_map(|(index, monitor)| {
            let name = monitor.name()?.clone();
            let size = monitor.size();
            Some(MonitorInfo {
                label: format!("Display {} ({} × {})", index + 1, size.width, size.height),
                primary: Some(&name) == primary.as_ref(),
                name,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen { x: -1920, y: 100, width: 1920, height: 1080, scale: 1.5 };
    const PILL: Size = Size { width: 200.0, height: 32.0 };

    #[test]
    fn window_is_centered_at_the_top() {
        let (position, size) = SCREEN.window();
        assert_eq!((size.width, size.height), (1140, 660));
        assert_eq!((position.x, position.y), (-1530, 100));
    }

    #[test]
    fn hit_test_follows_scale_and_margin() {
        // Center is x = -960, the pill reaches 150 physical pixels each way and 48 down.
        assert!(SCREEN.over_notch(PILL, 0.0, -960, 100));
        assert!(SCREEN.over_notch(PILL, 0.0, -811, 147));
        assert!(!SCREEN.over_notch(PILL, 0.0, -805, 147));
        assert!(SCREEN.over_notch(PILL, MARGIN, -805, 147));
        assert!(!SCREEN.over_notch(PILL, 0.0, -960, 148));
        assert!(!SCREEN.over_notch(PILL, 0.0, -960, 99));
    }

    #[test]
    fn nothing_is_hit_before_the_interface_reports_a_size() {
        assert!(!SCREEN.over_notch(Size { width: 0.0, height: 0.0 }, 0.0, -960, 100));
    }
}
