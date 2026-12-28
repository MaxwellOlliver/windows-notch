//! Master volume, microphone mute and per-app volume.

use std::collections::BTreeMap;

use serde::Serialize;
use windows::{
    Win32::{
        Media::Audio::{
            AudioSessionStateExpired, EDataFlow,
            Endpoints::IAudioEndpointVolume,
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, eCapture, eConsole, eRender,
        },
        Foundation::S_OK,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::Interface,
};

use crate::{
    error::Result,
    win::{init_com, process_path, program_name},
};

/// The id of the entry for Windows' own sounds, which belong to no program.
const SYSTEM: &str = "system";

#[derive(Debug, Serialize)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Serialize)]
pub struct MixerEntry {
    /// Program path, or `system`.
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub level: Level,
}

fn endpoint<T: Interface>(flow: EDataFlow) -> Result<T> {
    init_com();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        Ok(devices.GetDefaultAudioEndpoint(flow, eConsole)?.Activate(CLSCTX_ALL, None)?)
    }
}

fn read_level(flow: EDataFlow) -> Result<Level> {
    let device: IAudioEndpointVolume = endpoint(flow)?;
    unsafe {
        Ok(Level {
            volume: device.GetMasterVolumeLevelScalar()?,
            muted: device.GetMute()?.as_bool(),
        })
    }
}

/// Speaker level, or `None` when the PC has no output device.
pub fn output() -> Option<Level> {
    read_level(eRender).ok()
}

pub fn microphone_muted() -> Option<bool> {
    read_level(eCapture).ok().map(|level| level.muted)
}

/// Every audio session, with the id of the program it belongs to.
fn sessions() -> Result<Vec<(String, ISimpleAudioVolume)>> {
    let manager: IAudioSessionManager2 = endpoint(eRender)?;
    let mut found = Vec::new();
    unsafe {
        let list = manager.GetSessionEnumerator()?;
        for index in 0..list.GetCount()? {
            let session: IAudioSessionControl2 = list.GetSession(index)?.cast()?;
            if session.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let id = if session.IsSystemSoundsSession() == S_OK {
                SYSTEM.to_owned()
            } else {
                match session.GetProcessId().ok().and_then(process_path) {
                    Some(path) => path,
                    None => continue,
                }
            };
            found.push((id, session.cast()?));
        }
    }
    Ok(found)
}

#[tauri::command(async)]
pub fn get_mixer() -> Result<Vec<MixerEntry>> {
    // Browsers open several sessions, so show one row per program.
    let mut programs = BTreeMap::new();
    for (id, volume) in sessions()? {
        let level = unsafe { Level { volume: volume.GetMasterVolume()?, muted: volume.GetMute()?.as_bool() } };
        programs.entry(id).or_insert(level);
    }
    let mut entries: Vec<_> = programs
        .into_iter()
        .map(|(id, level)| MixerEntry {
            name: if id == SYSTEM { "System sounds".into() } else { program_name(&id) },
            id,
            level,
        })
        .collect();
    entries.sort_by_key(|entry| (entry.id == SYSTEM, entry.name.to_lowercase()));
    Ok(entries)
}

#[tauri::command(async)]
pub fn set_app_volume(id: String, volume: Option<f32>, muted: Option<bool>) -> Result<()> {
    for (_, session) in sessions()?.into_iter().filter(|(owner, _)| *owner == id) {
        unsafe {
            if let Some(volume) = volume {
                session.SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null())?;
            }
            if let Some(muted) = muted {
                session.SetMute(muted, std::ptr::null())?;
            }
        }
    }
    Ok(())
}

#[tauri::command(async)]
pub fn set_output(volume: Option<f32>, muted: Option<bool>) -> Result<()> {
    let device: IAudioEndpointVolume = endpoint(eRender)?;
    unsafe {
        if let Some(volume) = volume {
            device.SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), std::ptr::null())?;
        }
        if let Some(muted) = muted {
            // Returns S_FALSE when nothing changed, which is still success.
            device.SetMute(muted, std::ptr::null())?;
        }
    }
    Ok(())
}

#[tauri::command(async)]
pub fn set_microphone_muted(muted: bool) -> Result<()> {
    let device: IAudioEndpointVolume = endpoint(eCapture)?;
    unsafe { device.SetMute(muted, std::ptr::null())? };
    Ok(())
}
