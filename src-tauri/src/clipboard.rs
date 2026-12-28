//! Clipboard history. Content is encrypted before it is stored, and copies that password
//! managers mark as private are skipped.

use std::{
    borrow::Cow,
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    sync::Mutex,
    thread,
    time::Duration,
};

use arboard::ImageData;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, GetClipboardData,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, GetMessageW, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE,
            WM_CLIPBOARDUPDATE,
        },
    },
    core::{PCWSTR, w},
};

use crate::{
    AppState,
    db::Db,
    error::{Error, Result},
    win::{encode_png, png_data_url, protect, unprotect},
};

const MAX_TEXT: usize = 1024 * 1024;
const MAX_PIXELS: usize = 40_000_000;
const PREVIEW_CHARS: usize = 300;
const PREVIEW_WIDTH: usize = 320;

/// Finds repeated copies. The hash key changes on every start and is never stored.
#[derive(Default)]
pub struct Clipboard {
    hasher: RandomState,
    seen: Mutex<HashMap<i64, u64>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    id: i64,
    kind: String,
    /// The start of the text, or a small picture as a data URL.
    preview: String,
    /// Characters of text, or bytes of image.
    length: i64,
    pinned: bool,
    used_at: i64,
}

struct Clip {
    kind: &'static str,
    data: Vec<u8>,
    preview: Vec<u8>,
    length: i64,
}

impl Clip {
    fn text(text: &str) -> Option<Self> {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return None;
        }
        Some(Self {
            kind: "text",
            data: text.into(),
            preview: text.chars().take(PREVIEW_CHARS).collect::<String>().into(),
            length: text.chars().count() as i64,
        })
    }

    fn image(image: &ImageData) -> Result<Option<Self>> {
        let (width, height) = (image.width, image.height);
        if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
            return Ok(None);
        }
        let data = encode_png(&image.bytes, width as u32, height as u32)?;
        let (small, w, h) = shrink(&image.bytes, width, height, PREVIEW_WIDTH);
        let preview = encode_png(&small, w as u32, h as u32)?;
        Ok(Some(Self { kind: "image", length: data.len() as i64, data, preview }))
    }
}

/// Scales an RGBA picture down to at most `max_width`, picking the nearest pixel.
fn shrink(rgba: &[u8], width: usize, height: usize, max_width: usize) -> (Vec<u8>, usize, usize) {
    if width <= max_width {
        return (rgba.to_vec(), width, height);
    }
    let (w, h) = (max_width, (height * max_width / width).max(1));
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let at = ((y * height / h) * width + x * width / w) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    (out, w, h)
}

impl Clipboard {
    fn load(&self, db: &Db) -> Result<()> {
        let mut seen = self.seen.lock().unwrap();
        for id in db.clip_ids()? {
            // Rows this account cannot decrypt stay unknown and are skipped when listing.
            if let Some((_, data)) = db.clip_data(id)?
                && let Ok(plain) = unprotect(&data)
            {
                seen.insert(id, self.hasher.hash_one(&plain));
            }
        }
        Ok(())
    }

    fn store(&self, db: &Db, clip: &Clip, limit: u32) -> Result<()> {
        let mut seen = self.seen.lock().unwrap();
        let hash = self.hasher.hash_one(&clip.data);
        if let Some((id, _)) = seen.iter().find(|(_, h)| **h == hash) {
            return db.clip_touch(*id);
        }
        let id = db.clip_insert(clip.kind, &protect(&clip.data)?, &protect(&clip.preview)?, clip.length)?;
        seen.insert(id, hash);
        for old in db.clip_prune(limit)? {
            seen.remove(&old);
        }
        Ok(())
    }

    fn forget(&self, db: &Db, id: i64) -> Result<()> {
        db.clip_delete(id)?;
        self.seen.lock().unwrap().remove(&id);
        Ok(())
    }

    fn clear(&self, db: &Db) -> Result<()> {
        let mut seen = self.seen.lock().unwrap();
        for id in db.clip_prune(0)? {
            seen.remove(&id);
        }
        Ok(())
    }
}

pub fn watch(app: AppHandle) {
    thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let state = app.state::<AppState>();
            if let Err(e) = state.clipboard.load(&state.db) {
                log::error!("could not load clipboard history: {e}");
            }
            if let Err(e) = listen(&app) {
                log::error!("clipboard history is off: {e}");
            }
        })
        .expect("could not start the clipboard thread");
}

fn listen(app: &AppHandle) -> Result<()> {
    unsafe {
        // A message-only window, only here to receive clipboard notices.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )?;
        AddClipboardFormatListener(window)?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_CLIPBOARDUPDATE
                && let Err(e) = capture(app)
            {
                log::debug!("skipped a clipboard change: {e}");
            }
        }
    }
    Ok(())
}

fn capture(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let settings = state.settings();
    if !settings.clipboard_enabled || is_private() {
        return Ok(());
    }
    let Some(clip) = read()? else { return Ok(()) };
    state.clipboard.store(&state.db, &clip, settings.clipboard_limit)?;
    app.emit("clipboard", ())?;
    Ok(())
}

fn read() -> Result<Option<Clip>> {
    // The app that copied may still hold the clipboard open, so try a few times.
    let mut last = Error::msg("The clipboard is busy");
    for _ in 0..5 {
        let mut clipboard = arboard::Clipboard::new()?;
        match clipboard.get_text() {
            Ok(text) => return Ok(Clip::text(&text)),
            Err(arboard::Error::ContentNotAvailable) => match clipboard.get_image() {
                Ok(image) => return Clip::image(&image),
                Err(arboard::Error::ContentNotAvailable) => return Ok(None),
                Err(e) => last = e.into(),
            },
            Err(e) => last = e.into(),
        }
        thread::sleep(Duration::from_millis(40));
    }
    Err(last)
}

fn has_format(name: PCWSTR) -> Option<u32> {
    unsafe {
        let format = RegisterClipboardFormatW(name);
        (format != 0 && IsClipboardFormatAvailable(format).is_ok()).then_some(format)
    }
}

/// Follows the markers that password managers and Windows use for content to leave alone.
fn is_private() -> bool {
    has_format(w!("ExcludeClipboardContentFromMonitorProcessing")).is_some()
        || has_format(w!("Clipboard Viewer Ignore")).is_some()
        || has_format(w!("CanIncludeInClipboardHistory"))
            // If the flag is there but unreadable, treat the content as private.
            .is_some_and(|format| read_flag(format).unwrap_or(0) == 0)
}

fn read_flag(format: u32) -> Option<u32> {
    unsafe {
        (0..5).find_map(|attempt| {
            thread::sleep(Duration::from_millis(attempt * 20));
            OpenClipboard(None).ok()
        })?;
        let value = GetClipboardData(format).ok().and_then(|handle| {
            let memory = HGLOBAL(handle.0);
            let pointer = GlobalLock(memory).cast::<u32>();
            let value = (!pointer.is_null() && GlobalSize(memory) >= 4).then(|| pointer.read_unaligned());
            let _ = GlobalUnlock(memory);
            value
        });
        let _ = CloseClipboard();
        value
    }
}

#[tauri::command(async)]
pub fn list_clips(state: State<AppState>) -> Result<Vec<ClipItem>> {
    let items = state.db.clip_list()?.into_iter().filter_map(|row| {
        let preview = unprotect(&row.preview).ok()?;
        Some(ClipItem {
            preview: match row.kind.as_str() {
                "image" => png_data_url(&preview),
                _ => String::from_utf8_lossy(&preview).into_owned(),
            },
            id: row.id,
            kind: row.kind,
            length: row.length,
            pinned: row.pinned,
            used_at: row.used_at,
        })
    });
    Ok(items.collect())
}

/// Puts an entry back on the clipboard.
#[tauri::command(async)]
pub fn copy_clip(state: State<AppState>, id: i64) -> Result<()> {
    let (kind, data) = state.db.clip_data(id)?.ok_or_else(|| Error::msg("That entry is gone"))?;
    let data = unprotect(&data)?;
    let mut clipboard = arboard::Clipboard::new()?;
    if kind == "image" {
        let (bytes, width, height) = decode_png(&data)?;
        clipboard.set_image(ImageData { width, height, bytes: Cow::Owned(bytes) })?;
    } else {
        clipboard.set_text(String::from_utf8_lossy(&data))?;
    }
    Ok(())
}

fn decode_png(data: &[u8]) -> Result<(Vec<u8>, usize, usize)> {
    let fail = |e: png::DecodingError| Error::msg(format!("Could not read image: {e}"));
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().map_err(fail)?;
    let size = reader.output_buffer_size().ok_or_else(|| Error::msg("The image is too large"))?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(fail)?;
    Ok((pixels, info.width as usize, info.height as usize))
}

#[tauri::command(async)]
pub fn pin_clip(state: State<AppState>, id: i64, pinned: bool) -> Result<()> {
    state.db.clip_pin(id, pinned)
}

#[tauri::command(async)]
pub fn delete_clip(state: State<AppState>, id: i64) -> Result<()> {
    state.clipboard.forget(&state.db, id)
}

/// Removes everything except pinned entries.
#[tauri::command(async)]
pub fn clear_clips(state: State<AppState>) -> Result<()> {
    state.clipboard.clear(&state.db)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Clip {
        Clip::text(value).unwrap()
    }

    #[test]
    fn repeats_move_up_instead_of_duplicating() {
        let (db, clipboard) = (Db::in_memory(), Clipboard::default());
        for value in ["one", "two", "one"] {
            clipboard.store(&db, &text(value), 10).unwrap();
            thread::sleep(Duration::from_millis(3));
        }
        let rows = db.clip_list().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(unprotect(&rows[0].preview).unwrap(), b"one");
    }

    #[test]
    fn repeats_are_recognized_after_a_restart() {
        let db = Db::in_memory();
        Clipboard::default().store(&db, &text("kept"), 10).unwrap();
        let restarted = Clipboard::default();
        restarted.load(&db).unwrap();
        restarted.store(&db, &text("kept"), 10).unwrap();
        assert_eq!(db.clip_list().unwrap().len(), 1);
    }

    #[test]
    fn clearing_keeps_pinned_entries() {
        let (db, clipboard) = (Db::in_memory(), Clipboard::default());
        clipboard.store(&db, &text("keep"), 10).unwrap();
        clipboard.store(&db, &text("drop"), 10).unwrap();
        let keep = db.clip_list().unwrap().iter().map(|r| r.id).min().unwrap();
        db.clip_pin(keep, true).unwrap();
        clipboard.clear(&db).unwrap();
        assert_eq!(db.clip_list().unwrap().len(), 1);
        // A cleared entry can be copied again.
        clipboard.store(&db, &text("drop"), 10).unwrap();
        assert_eq!(db.clip_list().unwrap().len(), 2);
    }

    #[test]
    fn stored_text_is_encrypted() {
        let (db, clipboard) = (Db::in_memory(), Clipboard::default());
        clipboard.store(&db, &text("hunter2 hunter2"), 10).unwrap();
        let id = db.clip_ids().unwrap()[0];
        let (_, data) = db.clip_data(id).unwrap().unwrap();
        assert!(!data.windows(7).any(|w| w == b"hunter2"));
    }

    #[test]
    fn blank_text_is_ignored_and_previews_are_cut_on_characters() {
        assert!(Clip::text(" \n ").is_none());
        let long = text(&"é".repeat(1000));
        assert_eq!(long.length, 1000);
        assert_eq!(String::from_utf8(long.preview).unwrap().chars().count(), PREVIEW_CHARS);
    }

    #[test]
    fn images_survive_png_and_shrink() {
        let bytes: Vec<u8> = (0..640 * 2 * 4).map(|i| (i % 251) as u8).collect();
        let png = encode_png(&bytes, 640, 2).unwrap();
        assert_eq!(decode_png(&png).unwrap(), (bytes.clone(), 640, 2));
        let (small, w, h) = shrink(&bytes, 640, 2, 320);
        assert_eq!((w, h, small.len()), (320, 1, 320 * 4));
        assert_eq!(small[..4], bytes[..4]);
    }
}
