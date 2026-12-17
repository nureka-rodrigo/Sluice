//! App icons taken from executables, and the "Support Sluice" command.
//!
//! Icon paths come from the daemon. The daemon is trusted only as far as
//! the pipe owner check goes, so `is_allowed_path` is the guard: nothing
//! but an absolute drive path to an `.exe` ever reaches the shell.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use tauri::State;

pub const SUPPORT_URL: &str = "https://buymeacoffee.com/nureka.rodrigo";

/// Icons by executable path. `None` records a failed lookup so it is not
/// retried on every row render.
#[derive(Default)]
pub struct IconCache(Mutex<HashMap<String, Option<String>>>);

/// An absolute drive path (`X:\...`) ending in `.exe`. Refuses UNC paths,
/// device and namespace paths (`\\?\`, `\\.\`), relative paths, `..`
/// components, stream syntax, wildcards and control characters.
pub fn is_allowed_path(path: &str) -> bool {
    let b = path.as_bytes();
    // `X:\` plus at least one name character plus `.exe`.
    if b.len() < 8 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return false;
    }
    if !path.is_char_boundary(path.len() - 4)
        || !path[path.len() - 4..].eq_ignore_ascii_case(".exe")
    {
        return false;
    }
    let rest = &path[3..];
    if rest
        .chars()
        .any(|c| c.is_control() || ":<>\"|?*/".contains(c))
    {
        return false;
    }
    !rest
        .split('\\')
        .any(|part| part.is_empty() || part == "." || part == "..")
}

/// BGRA (as GDI returns it) to a PNG data URL. If every alpha byte is 0
/// (an icon without an alpha channel) the image is made opaque.
pub fn encode_png_data_url(width: u32, height: u32, bgra: &[u8]) -> Result<String, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or("icon too large")?;
    if width == 0 || height == 0 || bgra.len() != expected {
        return Err(format!(
            "bad icon buffer: {width}x{height} needs {expected} bytes, got {}",
            bgra.len()
        ));
    }
    // The length check above makes the chunks exact, so the tail is empty.
    let (pixels, _) = bgra.as_chunks::<4>();
    let opaque = pixels.iter().all(|p| p[3] == 0);
    let mut rgba = Vec::with_capacity(bgra.len());
    for p in pixels {
        rgba.extend_from_slice(&[p[2], p[1], p[0], if opaque { 255 } else { p[3] }]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(out)
    ))
}

/// Check, consult the cache, extract once. Failures are cached as `None`.
fn lookup(cache: &IconCache, path: &str) -> Result<String, String> {
    if !is_allowed_path(path) {
        return Err("path not allowed".into());
    }
    let mut map = cache.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = map.get(path) {
        return hit.clone().ok_or_else(|| "no icon".to_string());
    }
    // Held across the extraction: it is quick, and it stops two rows for
    // the same app from extracting twice.
    let icon = icon_for(path);
    map.insert(path.to_string(), icon.clone());
    icon.ok_or_else(|| "no icon".to_string())
}

#[tauri::command]
pub fn app_icon(path: String, cache: State<'_, IconCache>) -> Result<String, String> {
    lookup(&cache, &path)
}

/// Opens the support page in the default browser. The URL is fixed here so
/// the webview cannot open arbitrary links.
#[tauri::command]
pub fn open_support_page() -> Result<(), String> {
    open_url(SUPPORT_URL)
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn open_url(url: &str) -> Result<(), String> {
    use std::ptr::null;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb = wide("open");
    let file = wide(url);
    // SAFETY: `verb` and `file` are NUL-terminated UTF-16 buffers that
    // outlive the call; the other pointers are documented as optional.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecuteW returns a value greater than 32 on success.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(format!(
            "could not open the browser (code {})",
            result as usize
        ))
    }
}

#[cfg(not(windows))]
fn open_url(_url: &str) -> Result<(), String> {
    Err("opening links is only supported on Windows".into())
}

#[cfg(windows)]
fn icon_for(path: &str) -> Option<String> {
    use win::{Bitmap, Dc, Icon};
    use windows_sys::Win32::Graphics::Gdi::{
        GetDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };

    let icon = Icon::of_file(path)?;
    let info = icon.info()?;
    // The mask bitmap always exists; the colour bitmap is null for
    // monochrome icons, which we do not handle.
    let _mask = Bitmap::own(info.hbmMask); // freed on drop
    let color = Bitmap::own(info.hbmColor);
    let color = color?;
    let (width, height) = color.size()?;
    if width <= 0 || height <= 0 || width > 512 || height > 512 {
        return None;
    }
    let dc = Dc::compatible()?;

    // SAFETY: BITMAPINFO is plain data; all-zero is a valid value.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height, // negative: top-down rows
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: `dc` and `color` are live GDI handles owned by the guards;
    // `pixels` holds exactly width*height*4 bytes, which is what the 32 bpp
    // header above asks GetDIBits to write; `color` is not selected into
    // any DC, as GetDIBits requires.
    let lines = unsafe {
        GetDIBits(
            dc.0,
            color.0,
            0,
            height as u32,
            pixels.as_mut_ptr().cast(),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return None;
    }
    encode_png_data_url(width as u32, height as u32, &pixels).ok()
}

/// RAII wrappers over the GDI and icon handles, so every path frees them.
#[cfg(windows)]
mod win {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetObjectW, BITMAP, HBITMAP, HDC,
    };
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    pub struct Icon(HICON);

    impl Icon {
        /// The large shell icon for `path`, or `None`.
        pub fn of_file(path: &str) -> Option<Icon> {
            let wide = super::wide(path);
            // SAFETY: SHFILEINFOW is plain data; all-zero is valid.
            let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
            // SAFETY: `wide` is NUL-terminated and outlives the call; `info`
            // is a valid out-pointer of the size passed.
            let ok = unsafe {
                SHGetFileInfoW(
                    wide.as_ptr(),
                    0,
                    &mut info,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON,
                )
            };
            if ok == 0 || info.hIcon.is_null() {
                return None;
            }
            Some(Icon(info.hIcon))
        }

        pub fn info(&self) -> Option<ICONINFO> {
            // SAFETY: ICONINFO is plain data; all-zero is valid.
            let mut info: ICONINFO = unsafe { std::mem::zeroed() };
            // SAFETY: `self.0` is a live icon; `info` is a valid out-pointer.
            if unsafe { GetIconInfo(self.0, &mut info) } == 0 {
                return None;
            }
            Some(info)
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            // SAFETY: the handle came from SHGetFileInfoW and is destroyed
            // exactly once, here.
            unsafe { DestroyIcon(self.0) };
        }
    }

    pub struct Bitmap(pub HBITMAP);

    impl Bitmap {
        /// Takes ownership of `h` (null gives `None`).
        pub fn own(h: HBITMAP) -> Option<Bitmap> {
            (!h.is_null()).then_some(Bitmap(h))
        }

        pub fn size(&self) -> Option<(i32, i32)> {
            // SAFETY: BITMAP is plain data; all-zero is valid.
            let mut bm: BITMAP = unsafe { std::mem::zeroed() };
            // SAFETY: `self.0` is a live bitmap; `bm` is a valid out-pointer
            // of the size passed.
            let n = unsafe {
                GetObjectW(
                    self.0,
                    std::mem::size_of::<BITMAP>() as i32,
                    (&mut bm as *mut BITMAP).cast(),
                )
            };
            (n != 0).then_some((bm.bmWidth, bm.bmHeight))
        }
    }

    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: GetIconInfo handed us ownership of the bitmap; it is
            // deleted exactly once, here.
            unsafe { DeleteObject(self.0) };
        }
    }

    pub struct Dc(pub HDC);

    impl Dc {
        pub fn compatible() -> Option<Dc> {
            // SAFETY: a null HDC asks for a DC compatible with the screen.
            let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
            (!dc.is_null()).then_some(Dc(dc))
        }
    }

    impl Drop for Dc {
        fn drop(&mut self) {
            // SAFETY: the DC was created by CreateCompatibleDC and is
            // deleted exactly once, here.
            unsafe { DeleteDC(self.0) };
        }
    }
}

#[cfg(not(windows))]
fn icon_for(_path: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(url: &str) -> (png::OutputInfo, Vec<u8>) {
        let b64 = url
            .strip_prefix("data:image/png;base64,")
            .expect("data url prefix");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        (info, buf)
    }

    #[test]
    fn allowed_paths() {
        assert!(is_allowed_path(r"C:\x\y.EXE"));
        assert!(is_allowed_path(r"d:\Program Files\App\app.exe"));
        assert!(is_allowed_path(r"C:\Users\Nimal Perera\Diskörd.exe"));
        for bad in [
            "system",
            "unknown",
            "",
            r"\\server\a.exe",
            r"\\?\C:\x\y.exe",
            r"\\.\C:\x\y.exe",
            "a.exe",
            r"x\a.exe",
            r"C:a.exe",
            r"C:\x\y.dll",
            r"C:\x\y.exe.txt",
            r"C:\x\y.exe ",
            r"C:\x\..\y.exe",
            "C:\\x\\y\0.exe",
            "1:\\a.exe",
        ] {
            assert!(!is_allowed_path(bad), "{bad:?} must be refused");
        }
    }

    #[test]
    fn png_roundtrip() {
        // Two BGRA pixels: blue-ish (alpha 255) and red-ish (alpha 128).
        let bgra = [10, 20, 30, 255, 1, 2, 3, 128];
        let url = encode_png_data_url(2, 1, &bgra).unwrap();
        let (info, buf) = decode(&url);
        assert_eq!((info.width, info.height), (2, 1));
        assert_eq!(buf, [30, 20, 10, 255, 3, 2, 1, 128]);
    }

    #[test]
    fn opaque_fix_when_alpha_all_zero() {
        let bgra = [10, 20, 30, 0, 1, 2, 3, 0];
        let (_, buf) = decode(&encode_png_data_url(2, 1, &bgra).unwrap());
        assert_eq!(buf, [30, 20, 10, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn wrong_buffer_length_is_an_error() {
        assert!(encode_png_data_url(2, 2, &[0; 4]).is_err());
    }

    #[test]
    fn refused_path_is_not_cached() {
        // A refused path must not touch the cache or the filesystem.
        let cache = IconCache::default();
        assert!(lookup(&cache, r"\\server\a.exe").is_err());
        assert!(cache.0.lock().unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn extracts_icon_for_own_exe() {
        let exe = std::env::current_exe().unwrap();
        let url = icon_for(exe.to_str().unwrap()).expect("icon for own exe");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[cfg(windows)]
    #[test]
    fn missing_exe_caches_none() {
        let cache = IconCache::default();
        let p = r"C:\definitely\not\here\nope.exe";
        assert!(lookup(&cache, p).is_err());
        assert_eq!(cache.0.lock().unwrap().get(p), Some(&None));
    }
}
