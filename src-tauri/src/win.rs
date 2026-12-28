//! Small helpers shared by the Windows feature modules.

use std::{path::Path, sync::mpsc, thread};

use base64::{Engine, engine::general_purpose::STANDARD};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HLOCAL, LocalFree, SIZE},
        Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
            GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
        },
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx},
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::{
                IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
                SIIGBF_RESIZETOFIT, ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface, PWSTR, w},
};

use crate::error::{Error, Result};

/// Joins the calling thread to the multithreaded COM apartment, once per thread.
pub fn init_com() {
    thread_local!(static READY: () = {
        // Fails only when the thread already has an apartment, which is fine to use.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    });
    READY.with(|_| ());
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs shell calls on one single-threaded-apartment thread, which shell extensions expect.
pub struct ShellThread(mpsc::Sender<Job>);

impl ShellThread {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("shell".into())
            .spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                for job in rx {
                    job();
                }
            })
            .expect("could not start the shell thread");
        Self(tx)
    }

    pub fn run<T: Send + 'static>(&self, job: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
        let (tx, rx) = mpsc::channel();
        self.0
            .send(Box::new(move || {
                let _ = tx.send(job());
            }))
            .map_err(|_| Error::msg("The shell thread stopped"))?;
        rx.recv().map_err(|_| Error::msg("The shell call failed"))?
    }
}

/// Opens a file, folder or address the way Explorer would.
pub fn shell_open(target: &str) -> Result<()> {
    let code = unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL)
    };
    // ShellExecute reports success as any value above 32.
    if code.0 as usize > 32 {
        Ok(())
    } else {
        Err(Error::msg(format!("Windows could not open {target}")))
    }
}

pub fn png_data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let fail = |e: png::EncodingError| Error::msg(format!("Could not encode image: {e}"));
    encoder.write_header().map_err(fail)?.write_image_data(rgba).map_err(fail)?;
    Ok(out)
}

/// The icon of a shell item as a PNG data URL. `thumbnail` allows a picture preview instead.
/// Call this on the shell thread.
pub fn shell_icon(parsing_name: &str, size: i32, thumbnail: bool) -> Result<String> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parsing_name), None)?;
        let factory: IShellItemImageFactory = item.cast()?;
        let flags = if thumbnail { SIIGBF_RESIZETOFIT } else { SIIGBF_ICONONLY };
        let bitmap = factory.GetImage(SIZE { cx: size, cy: size }, flags)?;
        let pixels = bitmap_rgba(bitmap);
        let _ = DeleteObject(bitmap.into());
        let (rgba, width, height) = pixels?;
        Ok(png_data_url(&encode_png(&rgba, width, height)?))
    }
}

unsafe fn bitmap_rgba(bitmap: HBITMAP) -> Result<(Vec<u8>, u32, u32)> {
    unsafe {
        let mut info = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        if GetObjectW(bitmap.into(), size, Some((&raw mut info).cast())) == 0 {
            return Err(Error::msg("Could not read icon"));
        }
        let (width, height) = (info.bmWidth, info.bmHeight.abs());
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines == 0 {
            return Err(Error::msg("Could not read icon"));
        }
        bgra_to_rgba(&mut pixels);
        Ok((pixels, width as u32, height as u32))
    }
}

/// Converts premultiplied BGRA to straight RGBA in place.
fn bgra_to_rgba(pixels: &mut [u8]) {
    // Bitmaps without an alpha channel report zero everywhere and are really opaque.
    let opaque = pixels.chunks_exact(4).all(|p| p[3] == 0);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        match p[3] {
            _ if opaque => p[3] = 255,
            0 | 255 => {}
            alpha => {
                for channel in &mut p[..3] {
                    *channel = (*channel as u32 * 255 / alpha as u32).min(255) as u8;
                }
            }
        }
    }
}

/// Encrypts with Windows data protection, so only this Windows account can read it back.
pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
    crypt(data, |input, output| unsafe {
        CryptProtectData(input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, output)
    })
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    crypt(data, |input, output| unsafe {
        CryptUnprotectData(input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, output)
    })
}

fn crypt(
    data: &[u8],
    call: impl FnOnce(&CRYPT_INTEGER_BLOB, &mut CRYPT_INTEGER_BLOB) -> windows::core::Result<()>,
) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    call(&input, &mut output)?;
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(bytes)
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let result =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        result.ok()?;
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }
}

/// The friendly name of a program, such as "Google Chrome", or its file name.
pub fn program_name(path: &str) -> String {
    file_description(path).unwrap_or_else(|| {
        Path::new(path).file_stem().map_or_else(|| path.to_owned(), |s| s.to_string_lossy().into_owned())
    })
}

fn file_description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;

        let mut value = std::ptr::null_mut();
        let mut length = 0u32;
        let translation = w!("\\VarFileInfo\\Translation");
        if !VerQueryValueW(data.as_ptr().cast(), translation, &mut value, &mut length).as_bool() || length < 4 {
            return None;
        }
        let [language, codepage] = *value.cast::<[u16; 2]>();
        let key = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{codepage:04x}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &key, &mut value, &mut length).as_bool() || length < 2 {
            return None;
        }
        let text = std::slice::from_raw_parts(value.cast::<u16>(), length as usize);
        let text = String::from_utf16_lossy(text);
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_data_reads_back_and_is_not_plain() {
        let secret = b"a clipboard secret";
        let sealed = protect(secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(unprotect(&sealed).unwrap(), secret);
    }

    #[test]
    fn pixels_convert_to_straight_rgba() {
        let mut half = [10, 20, 30, 128, 0, 0, 0, 0];
        bgra_to_rgba(&mut half);
        assert_eq!(half, [59, 39, 19, 128, 0, 0, 0, 0]);
        let mut no_alpha = [1, 2, 3, 0];
        bgra_to_rgba(&mut no_alpha);
        assert_eq!(no_alpha, [3, 2, 1, 255]);
    }

    #[test]
    fn shell_thread_returns_results() {
        let shell = ShellThread::spawn();
        assert_eq!(shell.run(|| Ok(7)).unwrap(), 7);
        assert!(shell.run::<()>(|| Err(Error::msg("no"))).is_err());
    }

    #[test]
    fn finds_this_process() {
        assert!(process_path(std::process::id()).unwrap().to_lowercase().ends_with(".exe"));
    }
}
