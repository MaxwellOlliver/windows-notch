//! What is playing, from any app that reports to the Windows media controls.

use std::{
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows::{
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    },
    Storage::Streams::{DataReader, IRandomAccessStreamReference},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};

use crate::{
    AppState,
    db::now_ms,
    error::{Error, Result},
    win::init_com,
};

const MAX_ARTWORK: u64 = 8 * 1024 * 1024;
/// WinRT times count 100-nanosecond steps.
const TICKS_PER_MS: i64 = 10_000;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: Option<String>,
    pub playing: bool,
    pub can_seek: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// Position when `measured_at` (Unix milliseconds) was taken.
    pub position_ms: i64,
    pub measured_at: i64,
    pub duration_ms: i64,
}

#[derive(Default)]
pub struct Media(Mutex<Option<MediaState>>);

impl Media {
    /// The id of the app that is playing, if any.
    pub fn playing_app(&self) -> Option<String> {
        self.0.lock().unwrap().as_ref().filter(|media| media.playing).map(|media| media.app_id.clone())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Session,
    Track,
    Playback,
}

pub fn watch(app: AppHandle) {
    thread::Builder::new()
        .name("media".into())
        .spawn(move || {
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            // The media service can be unavailable right after sign-in.
            while let Err(e) = run(&app) {
                log::warn!("media controls stopped, retrying: {e}");
                thread::sleep(Duration::from_secs(10));
            }
        })
        .expect("could not start the media thread");
}

/// Event registrations for one session, removed when dropped.
struct Subscription {
    session: Session,
    tokens: [Option<i64>; 3],
}

impl Subscription {
    fn new(session: Session, tx: &mpsc::Sender<Change>) -> Self {
        let (track, playback, timeline) = (tx.clone(), tx.clone(), tx.clone());
        let tokens = [
            session
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = track.send(Change::Track);
                    Ok(())
                }))
                .ok(),
            session
                .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = playback.send(Change::Playback);
                    Ok(())
                }))
                .ok(),
            session
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = timeline.send(Change::Playback);
                    Ok(())
                }))
                .ok(),
        ];
        Self { session, tokens }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let [track, playback, timeline] = self.tokens;
        let _ = track.map(|t| self.session.RemoveMediaPropertiesChanged(t));
        let _ = playback.map(|t| self.session.RemovePlaybackInfoChanged(t));
        let _ = timeline.map(|t| self.session.RemoveTimelinePropertiesChanged(t));
    }
}

fn run(app: &AppHandle) -> Result<()> {
    let manager = SessionManager::RequestAsync()?.join()?;
    let (tx, rx) = mpsc::channel();
    let changed = tx.clone();
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = changed.send(Change::Session);
        Ok(())
    }))?;

    let mut subscription: Option<Subscription> = None;
    let mut state: Option<MediaState> = None;
    let _ = tx.send(Change::Session);

    while let Ok(first) = rx.recv() {
        // Players fire several events per track change, so handle each burst once.
        thread::sleep(Duration::from_millis(60));
        let mut changes = vec![first];
        changes.extend(rx.try_iter());

        if changes.contains(&Change::Session) {
            subscription = manager.GetCurrentSession().ok().map(|s| Subscription::new(s, &tx));
            state = None;
        }
        let Some(session) = subscription.as_ref().map(|s| &s.session) else {
            publish(app, None);
            continue;
        };
        if state.is_none() || changes.contains(&Change::Track) {
            match read_track(session) {
                Ok(track) => state = Some(track),
                Err(e) => log::debug!("could not read the track: {e}"),
            }
        }
        if let Some(state) = &mut state {
            if let Err(e) = read_playback(session, state) {
                log::debug!("could not read playback: {e}");
            }
        }
        publish(app, state.clone());
    }
    Ok(())
}

fn publish(app: &AppHandle, state: Option<MediaState>) {
    let _ = app.emit("media", &state);
    *app.state::<AppState>().media.0.lock().unwrap() = state;
}

fn read_track(session: &Session) -> Result<MediaState> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let artwork = properties.Thumbnail().ok().and_then(|t| {
        read_artwork(&t).inspect_err(|e| log::debug!("no artwork: {e}")).ok()
    });
    Ok(MediaState {
        app_id: session.SourceAppUserModelId()?.to_string_lossy(),
        title: properties.Title()?.to_string_lossy(),
        artist: properties.Artist()?.to_string_lossy(),
        album: properties.AlbumTitle()?.to_string_lossy(),
        artwork,
        ..Default::default()
    })
}

fn read_artwork(reference: &IRandomAccessStreamReference) -> Result<String> {
    let stream = reference.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ARTWORK {
        return Err(Error::msg("artwork is empty or too large"));
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let loaded = reader.LoadAsync(size as u32)?.join()?;
    let mut bytes = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes)?;
    let mime = image_type(&bytes).ok_or_else(|| Error::msg("unknown artwork format"))?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'B', b'M', ..] => Some("image/bmp"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn read_playback(session: &Session, state: &mut MediaState) -> Result<()> {
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    state.playing = info.PlaybackStatus()? == PlaybackStatus::Playing;
    state.can_next = controls.IsNextEnabled()?;
    state.can_previous = controls.IsPreviousEnabled()?;
    state.can_seek = controls.IsPlaybackPositionEnabled()?;

    let timeline = session.GetTimelineProperties()?;
    let start = timeline.StartTime()?.ticks();
    state.position_ms = (timeline.Position()?.ticks() - start) / TICKS_PER_MS;
    state.duration_ms = (timeline.EndTime()?.ticks() - start) / TICKS_PER_MS;
    let updated = timeline.LastUpdatedTime()?.unix_millis();
    // Some players never fill in the update time.
    state.measured_at = if updated > 0 { updated } else { now_ms() };
    Ok(())
}

#[tauri::command]
pub fn get_media(state: tauri::State<AppState>) -> Option<MediaState> {
    state.media.0.lock().unwrap().clone()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum MediaAction {
    Toggle,
    Next,
    Previous,
    Seek { ms: i64 },
}

#[tauri::command(async)]
pub fn media_action(action: MediaAction) -> Result<()> {
    init_com();
    let session = SessionManager::RequestAsync()?.join()?.GetCurrentSession()?;
    let accepted = match action {
        MediaAction::Toggle => session.TryTogglePlayPauseAsync()?.join()?,
        MediaAction::Next => session.TrySkipNextAsync()?.join()?,
        MediaAction::Previous => session.TrySkipPreviousAsync()?.join()?,
        MediaAction::Seek { ms } => {
            let start = session.GetTimelineProperties()?.StartTime()?.ticks();
            let position = start + ms.max(0) * TICKS_PER_MS;
            session.TryChangePlaybackPositionAsync(position)?.join()?
        }
    };
    if accepted { Ok(()) } else { Err(Error::msg("The player did not accept that")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_artwork_formats() {
        assert_eq!(image_type(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8"), Some("image/webp"));
        assert_eq!(image_type(b"<svg"), None);
        assert_eq!(image_type(b""), None);
    }

    #[test]
    fn actions_match_the_interface() {
        let seek: MediaAction = serde_json::from_str(r#"{"type":"seek","ms":5}"#).unwrap();
        assert!(matches!(seek, MediaAction::Seek { ms: 5 }));
    }
}
