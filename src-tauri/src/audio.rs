//! Master volume, microphone mute, per-app volume and the live sound level.

use std::{
    collections::BTreeMap,
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows::{
    Win32::{
        Media::Audio::{
            AudioSessionStateExpired, EDataFlow,
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation},
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, eCapture, eConsole, eRender,
        },
        Foundation::S_OK,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::Interface,
};

use crate::{
    AppState,
    apps::Player,
    error::Result,
    notch,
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

/// Turns raw peaks into 0 to 1, relative to the loudest recent sound, so quiet listening still
/// moves the bars.
#[derive(Default)]
struct Gain {
    loudest: f32,
}

impl Gain {
    /// Below this, sound counts as silence instead of being turned up.
    const FLOOR: f32 = 0.005;

    fn apply(&mut self, peak: f32) -> f32 {
        // Halves in about 7 seconds, so the bars recover after a loud moment.
        self.loudest = (self.loudest * 0.995).max(peak).max(Self::FLOOR);
        peak / self.loudest
    }
}

/// The meters to watch for a player: one for each of its audio sessions.
fn meters(player: &Player) -> Result<Vec<IAudioMeterInformation>> {
    if read_level(eRender)?.muted {
        return Ok(Vec::new());
    }
    if !player.known() {
        // Better to follow all sound than to show a player that never moves.
        return Ok(vec![endpoint(eRender)?]);
    }
    let mut found = Vec::new();
    for (path, volume) in sessions()? {
        if player.runs(&path) && !unsafe { volume.GetMute()? }.as_bool() {
            found.push(volume.cast()?);
        }
    }
    Ok(found)
}

/// Sends the sound level of the app that is playing to the notch. Other apps do not count.
pub fn watch_level(app: AppHandle) {
    /// How often to look for new audio sessions, another output device, or a mute.
    const REFRESH: Duration = Duration::from_secs(1);
    thread::Builder::new()
        .name("level".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            let mut player: Option<Player> = None;
            let mut gain = Gain::default();
            let mut watched = Vec::new();
            let mut refreshed = Instant::now();
            loop {
                let playing = state.media.playing_app().filter(|_| !state.notch.hidden());
                let Some(id) = playing else {
                    // Look everything up again when playback resumes.
                    player = None;
                    thread::sleep(Duration::from_millis(250));
                    continue;
                };
                let same = player.take().filter(|p| p.id == id);
                let changed = same.is_none();
                if changed {
                    gain = Gain::default();
                }
                let current = player.insert(same.unwrap_or_else(|| Player::find(&state, id)));
                if changed || refreshed.elapsed() >= REFRESH {
                    refreshed = Instant::now();
                    watched = meters(current).unwrap_or_default();
                }
                let peak = watched.iter().filter_map(|m| unsafe { m.GetPeakValue() }.ok()).fold(0.0, f32::max);
                let _ = app.emit_to(notch::LABEL, "level", gain.apply(peak));
                thread::sleep(Duration::from_millis(50));
            }
        })
        .expect("could not start the level thread");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_sound_still_fills_the_range() {
        let mut gain = Gain::default();
        assert_eq!(gain.apply(0.04), 1.0);
        assert!(gain.apply(0.02) < 0.6);
    }

    #[test]
    fn silence_and_noise_stay_low() {
        let mut gain = Gain::default();
        assert_eq!(gain.apply(0.0), 0.0);
        assert!(gain.apply(0.0005) < 0.11);
    }

    #[test]
    fn recovers_after_a_loud_moment() {
        let mut gain = Gain::default();
        gain.apply(1.0);
        assert!(gain.apply(0.1) < 0.2);
        for _ in 0..600 {
            gain.apply(0.1);
        }
        assert_eq!(gain.apply(0.1), 1.0);
    }
}
