//! Quick controls: radios, brightness, dark mode, power and shortcuts to Windows tools.

use std::{os::windows::process::CommandExt, process::Command};

use serde::{Deserialize, Serialize};
use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{LPARAM, RECT, WPARAM},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState},
            Registry::{HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW},
            Shutdown::LockWorkStation,
            Threading::CREATE_NO_WINDOW,
        },
        UI::WindowsAndMessaging::{
            HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
        },
    },
    core::{BOOL, PCWSTR, w},
};
use wmi::WMIConnection;

use crate::{
    audio::{self, Level},
    error::{Error, Result},
    win::{init_com, shell_open},
};

const THEME_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// A `None` field means this PC does not have that control.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    wifi: Option<bool>,
    bluetooth: Option<bool>,
    dark_mode: bool,
    microphone_muted: Option<bool>,
    output: Option<Level>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Battery {
    percent: u8,
    charging: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RadioName {
    Wifi,
    Bluetooth,
}

impl RadioName {
    fn kind(self) -> RadioKind {
        match self {
            Self::Wifi => RadioKind::WiFi,
            Self::Bluetooth => RadioKind::Bluetooth,
        }
    }
}

fn radios() -> Result<Vec<(RadioKind, Radio)>> {
    init_com();
    let radios = Radio::GetRadiosAsync()?.join()?;
    let mut found = Vec::new();
    for index in 0..radios.Size()? {
        let radio = radios.GetAt(index)?;
        found.push((radio.Kind()?, radio));
    }
    Ok(found)
}

#[tauri::command(async)]
pub fn get_controls() -> Controls {
    let radios = radios().unwrap_or_else(|e| {
        log::warn!("could not read radios: {e}");
        Vec::new()
    });
    let state = |kind| {
        let (_, radio) = radios.iter().find(|(k, _)| *k == kind)?;
        radio.State().ok().map(|s| s == RadioState::On)
    };
    Controls {
        wifi: state(RadioKind::WiFi),
        bluetooth: state(RadioKind::Bluetooth),
        dark_mode: dark_mode(),
        microphone_muted: audio::microphone_muted(),
        output: audio::output(),
    }
}

#[tauri::command(async)]
pub fn set_radio(radio: RadioName, on: bool) -> Result<()> {
    init_com();
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Err(Error::msg("Windows is blocking radio control. Check Settings > Privacy & security > Radios."));
    }
    let state = if on { RadioState::On } else { RadioState::Off };
    for (_, device) in radios()?.iter().filter(|(kind, _)| *kind == radio.kind()) {
        if device.SetStateAsync(state)?.join()? != RadioAccessStatus::Allowed {
            return Err(Error::msg("Windows did not allow the change"));
        }
    }
    Ok(())
}

fn dark_mode() -> bool {
    let (mut light, mut size) = (1u32, 4u32);
    // The value is missing until the theme is first changed, and light is the default.
    let _ = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            THEME_KEY,
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    light == 0
}

#[tauri::command(async)]
pub fn set_dark_mode(on: bool) -> Result<()> {
    let light = u32::from(!on);
    unsafe {
        for value in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            RegSetKeyValueW(HKEY_CURRENT_USER, THEME_KEY, value, REG_DWORD.0, Some((&raw const light).cast()), 4)
                .ok()?;
        }
        // Tells open apps to redraw with the new theme.
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").0 as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    Ok(())
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
struct WmiMonitorBrightness {
    CurrentBrightness: u8,
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
struct WmiMonitorBrightnessMethods {
    __Path: String,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct WmiSetBrightness {
    Timeout: u32,
    Brightness: u8,
}

fn panel() -> Result<WMIConnection> {
    init_com();
    Ok(WMIConnection::with_namespace_path("ROOT\\WMI")?)
}

fn panel_brightness() -> Result<Option<u8>> {
    let panels: Vec<WmiMonitorBrightness> = panel()?.query()?;
    Ok(panels.first().map(|p| p.CurrentBrightness))
}

fn set_panel_brightness(percent: u8) -> Result<()> {
    let connection = panel()?;
    let panels: Vec<WmiMonitorBrightnessMethods> = connection.query()?;
    for item in panels {
        connection.exec_instance_method::<WmiMonitorBrightnessMethods, ()>(
            &item.__Path,
            "WmiSetBrightness",
            WmiSetBrightness { Timeout: 0, Brightness: percent },
        )?;
    }
    Ok(())
}

/// Runs `action` for each external monitor and closes its handle afterwards.
fn each_monitor(mut action: impl FnMut(&PHYSICAL_MONITOR)) {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
        true.into()
    }
    let mut screens: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut screens as isize));
        for screen in screens {
            let mut count = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut count).is_err() || count == 0 {
                continue;
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(screen, &mut monitors).is_ok() {
                monitors.iter().for_each(&mut action);
                let _ = DestroyPhysicalMonitors(&monitors);
            }
        }
    }
}

/// Minimum, current and maximum brightness, for monitors that answer over DDC/CI.
fn monitor_range(monitor: &PHYSICAL_MONITOR) -> Option<(u32, u32, u32)> {
    let (mut min, mut current, mut max) = (0, 0, 0);
    let handle = monitor.hPhysicalMonitor;
    let ok = unsafe { GetMonitorBrightness(handle, &mut min, &mut current, &mut max) } != 0;
    (ok && max > min).then_some((min, current, max))
}

fn to_percent((min, current, max): (u32, u32, u32)) -> u8 {
    ((current.clamp(min, max) - min) * 100 / (max - min)) as u8
}

fn from_percent(percent: u8, min: u32, max: u32) -> u32 {
    min + (max - min) * u32::from(percent.min(100)) / 100
}

/// Brightness in percent, or `None` if no screen can be controlled. This can take a second,
/// because external monitors answer slowly.
#[tauri::command(async)]
pub fn get_brightness() -> Option<u8> {
    if let Ok(Some(percent)) = panel_brightness() {
        return Some(percent);
    }
    let mut found = None;
    each_monitor(|monitor| {
        if found.is_none() {
            found = monitor_range(monitor).map(to_percent);
        }
    });
    found
}

#[tauri::command(async)]
pub fn set_brightness(percent: u8) -> Result<()> {
    let percent = percent.min(100);
    if matches!(panel_brightness(), Ok(Some(_))) {
        set_panel_brightness(percent)?;
    }
    each_monitor(|monitor| {
        if let Some((min, _, max)) = monitor_range(monitor) {
            unsafe { SetMonitorBrightness(monitor.hPhysicalMonitor, from_percent(percent, min, max)) };
        }
    });
    Ok(())
}

#[tauri::command]
pub fn get_battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // Bit 128 means no battery, 255 means unknown.
    let present = status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100;
    present.then_some(Battery { percent: status.BatteryLifePercent, charging: status.ACLineStatus == 1 })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
    Shutdown,
}

#[tauri::command(async)]
pub fn power(action: PowerAction) -> Result<()> {
    let shutdown = |flag| {
        Command::new("shutdown.exe").args([flag, "/t", "0"]).creation_flags(CREATE_NO_WINDOW.0).spawn()
    };
    match action {
        PowerAction::Lock => unsafe { LockWorkStation()? },
        PowerAction::Sleep => {
            if unsafe { SetSuspendState(0, 0, 0) } == 0 {
                return Err(windows::core::Error::from_thread().into());
            }
        }
        PowerAction::Restart => drop(shutdown("/r")?),
        PowerAction::Shutdown => drop(shutdown("/s")?),
    }
    Ok(())
}

/// Opens one of a fixed set of Windows tools and settings pages.
#[tauri::command(async)]
pub fn open_tool(tool: String) -> Result<()> {
    let target = match tool.as_str() {
        "settings" => "ms-settings:",
        "wifi" => "ms-settings:network-wifi",
        "bluetooth" => "ms-settings:bluetooth",
        "sound" => "ms-settings:sound",
        "display" => "ms-settings:display",
        "nightlight" => "ms-settings:nightlight",
        "focus" => "ms-settings:quiethours",
        "snip" => "ms-screenclip:",
        "taskmanager" => "taskmgr.exe",
        "explorer" => "explorer.exe",
        _ => return Err(Error::msg(format!("Unknown tool {tool}"))),
    };
    shell_open(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_converts_both_ways() {
        assert_eq!(to_percent((20, 60, 100)), 50);
        assert_eq!(from_percent(50, 20, 100), 60);
        assert_eq!(from_percent(255, 0, 80), 80);
        assert_eq!(to_percent((0, 200, 100)), 100);
    }

    #[test]
    fn unknown_tools_are_refused() {
        assert!(open_tool("cmd.exe /c calc".into()).is_err());
    }
}
