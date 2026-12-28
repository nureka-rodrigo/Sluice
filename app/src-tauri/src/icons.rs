//! App icons taken from executables, or on Linux from the icon theme, and the
//! "Support Sluice" command.
//!
//! Icon paths come from the daemon. The daemon is trusted only as far as
//! the pipe owner check goes, so `is_allowed_path` is the guard: nothing
//! but an absolute drive path to an `.exe` ever reaches the shell.

use std::collections::HashMap;
use std::sync::{mpsc, Mutex, OnceLock};

use base64::Engine as _;
use tauri::State;
use tokio::sync::oneshot;

pub const SUPPORT_URL: &str = "https://buymeacoffee.com/nureka.rodrigo";

/// One extraction request for the icon worker: the path, and where to send
/// the result.
type Job = (String, oneshot::Sender<Option<String>>);

/// Icons by executable path, and the worker thread that extracts them.
#[derive(Default)]
pub struct IconCache {
    /// `None` records a failed lookup so it is not retried on every row
    /// render.
    map: Mutex<HashMap<String, Option<String>>>,
    /// The icon worker, started on the first cache miss.
    worker: OnceLock<mpsc::Sender<Job>>,
}

impl IconCache {
    /// The worker's queue, starting the worker if this is the first use.
    fn worker(&self) -> Result<&mpsc::Sender<Job>, String> {
        if let Some(tx) = self.worker.get() {
            return Ok(tx);
        }
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("sluice-icons".into())
            .spawn(move || icon_worker(rx))
            .map_err(|e| format!("could not start the icon worker: {e}"))?;
        // If another caller won the race, its worker is kept; ours exits
        // when `tx` drops here and its channel closes.
        Ok(self.worker.get_or_init(|| tx))
    }
}

/// The icon worker: one thread, initialised for COM once (the shell icon
/// calls want a single-threaded apartment), serving jobs until every sender
/// is gone. Extraction happens here, never on the Tauri main thread.
fn icon_worker(rx: mpsc::Receiver<Job>) {
    #[cfg(windows)]
    win::init_com_sta();
    for (path, reply) in rx {
        // The receiver may have gone (the command was dropped); fine.
        let _ = reply.send(icon_for(&path));
    }
}

/// Whether an icon may be looked up for `path`.
pub fn is_allowed_path(path: &str) -> bool {
    if cfg!(windows) {
        is_drive_path(path)
    } else {
        is_unix_path(path)
    }
}

/// An absolute path with no `..` in it. It is only compared with those of
/// known programs, and never opened.
fn is_unix_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.contains(char::is_control)
        && path.split('/').all(|part| part != "..")
}

/// An absolute drive path (`X:\...`) ending in `.exe`. Refuses UNC paths,
/// device and namespace paths (`\\?\`, `\\.\`), relative paths, `..`
/// components, stream syntax, wildcards and control characters.
fn is_drive_path(path: &str) -> bool {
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
#[cfg_attr(not(windows), allow(dead_code))]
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

/// Check, consult the cache, extract once on the worker. Failures are
/// cached as `None`. The cache lock is never held across the extraction,
/// so two first lookups of one path may both extract; the first result
/// stored wins.
async fn lookup(cache: &IconCache, path: &str) -> Result<String, String> {
    if !is_allowed_path(path) {
        return Err("path not allowed".into());
    }
    let hit = cache
        .map
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(path)
        .cloned();
    let icon = match hit {
        Some(icon) => icon,
        None => {
            let (tx, rx) = oneshot::channel();
            cache
                .worker()?
                .send((path.to_string(), tx))
                .map_err(|_| "icon worker stopped".to_string())?;
            let icon = rx.await.map_err(|_| "icon worker stopped".to_string())?;
            cache
                .map
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(path.to_string())
                .or_insert(icon)
                .clone()
        }
    };
    icon.ok_or_else(|| "no icon".to_string())
}

/// Async, so Tauri runs it on its async runtime and not the main thread;
/// the extraction itself happens on the icon worker.
#[tauri::command]
pub async fn app_icon(path: String, cache: State<'_, IconCache>) -> Result<String, String> {
    lookup(&cache, &path).await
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
pub(crate) fn open_url(url: &str) -> Result<(), String> {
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
pub(crate) fn open_url(url: &str) -> Result<(), String> {
    let mut opener = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("could not open the browser: {e}"))?;
    // It may stay for as long as the browser does.
    std::thread::spawn(move || opener.wait());
    Ok(())
}

/// Serialises shell icon extraction. `SHGetFileInfoW` and the GDI calls
/// after it fail intermittently when two threads extract at once (seen with
/// parallel tests next to the worker), so every caller takes this lock.
#[cfg(windows)]
static EXTRACT: Mutex<()> = Mutex::new(());

#[cfg(windows)]
fn icon_for(path: &str) -> Option<String> {
    let _one_at_a_time = EXTRACT.lock().unwrap_or_else(|e| e.into_inner());
    extract(path)
}

#[cfg(windows)]
fn extract(path: &str) -> Option<String> {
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

/// RAII wrappers over the GDI and icon handles, so every path frees them,
/// and the COM set-up for the icon worker.
#[cfg(windows)]
mod win {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetObjectW, BITMAP, HBITMAP, HDC,
    };
    use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    /// Joins the calling thread to a single-threaded COM apartment, for
    /// the shell calls in `Icon::of_file`. Called once, by the icon worker,
    /// which keeps the apartment until it exits. A failure (for example
    /// COM already set up differently) is ignored: SHGetFileInfoW still
    /// works for plain executables.
    pub fn init_com_sta() {
        // SAFETY: the reserved pointer must be null; the flag is a valid
        // COINIT value. The thread never calls CoUninitialize, which is
        // fine for a thread that lives until the process exits.
        let _ = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    }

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
use themed::icon_for;

/// Icons as the desktop shows them: named by `.desktop` files and found in the
/// icon theme.
#[cfg(not(windows))]
mod themed {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use base64::Engine as _;
    use gtk::gdk_pixbuf::Pixbuf;
    use gtk::prelude::IconThemeExt;
    use sluice_core::Programs;

    use crate::gtk_main::on_main;

    /// Twice what the lists show, for sharp screens.
    const SIZE: i32 = 48;
    /// How long the entries are used before they are read again.
    const ENTRIES_FOR: Duration = Duration::from_secs(600);

    /// The folders with `.desktop` files, those of the user among them.
    fn entries() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let own = std::env::var_os("XDG_DATA_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|home| home.join(".local/share")));
        let mut folders: Vec<PathBuf> = [
            "/usr/share",
            "/usr/local/share",
            "/var/lib/flatpak/exports/share",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        if let Some(own) = own {
            folders.push(own.join("flatpak/exports/share"));
            folders.push(own);
        }
        let mut folders: Vec<_> = folders
            .into_iter()
            .map(|folder| folder.join("applications"))
            .collect();
        folders.push("/var/lib/snapd/desktop/applications".into());
        folders
    }

    /// The icon named for `path`: a name in the theme, or a file.
    fn named(path: &str) -> Option<String> {
        static KNOWN: Mutex<Option<(Instant, Programs<String>)>> = Mutex::new(None);
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known
            .as_ref()
            .is_none_or(|(read, _)| read.elapsed() > ENTRIES_FOR)
        {
            let path: Vec<PathBuf> = std::env::var_os("PATH")
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default();
            let icons = Programs::read(&entries(), &path, |entry| entry.icon);
            *known = Some((Instant::now(), icons));
        }
        known.as_ref()?.1.of(path).cloned()
    }

    pub fn icon_for(path: &str) -> Option<String> {
        let icon = named(path)?;
        let file = if icon.starts_with('/') {
            PathBuf::from(icon)
        } else {
            on_main(move || {
                gtk::IconTheme::default()?
                    .lookup_icon(&icon, SIZE, gtk::IconLookupFlags::empty())?
                    .filename()
            })?
        };
        // A drawing becomes a picture here, so that the page only gets those.
        let picture = Pixbuf::from_file_at_size(file, SIZE, SIZE).ok()?;
        let png = picture.save_to_bufferv("png", &[]).ok()?;
        let text = base64::engine::general_purpose::STANDARD.encode(png);
        Some(format!("data:image/png;base64,{text}"))
    }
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
        assert!(is_drive_path(r"C:\x\y.EXE"));
        assert!(is_drive_path(r"d:\Program Files\App\app.exe"));
        assert!(is_drive_path(r"C:\Users\Nimal Perera\Diskörd.exe"));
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
            "C:/x/y.exe",
            r"C:\x/y.exe",
        ] {
            assert!(!is_drive_path(bad), "{bad:?} must be refused");
        }
    }

    #[test]
    fn allowed_paths_on_linux() {
        assert!(is_unix_path("/usr/lib/firefox/firefox"));
        assert!(is_unix_path("/home/nimal/My Apps/Diskörd..AppImage"));
        for bad in ["", "system", "usr/bin/a", "/usr/../a", "/a/..", "/a\nb"] {
            assert!(!is_unix_path(bad), "{bad:?} must be refused");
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

    #[tokio::test]
    async fn refused_path_is_not_cached() {
        // A refused path must not touch the cache, the worker or the
        // filesystem.
        let cache = IconCache::default();
        assert!(lookup(&cache, r"\\server\a.exe").await.is_err());
        assert!(cache.map.lock().unwrap().is_empty());
        assert!(cache.worker.get().is_none(), "worker must not start");
    }

    #[cfg(windows)]
    #[test]
    fn extracts_icon_for_own_exe() {
        let exe = std::env::current_exe().unwrap();
        let url = icon_for(exe.to_str().unwrap()).expect("icon for own exe");
        assert!(url.starts_with("data:image/png;base64,"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn missing_exe_caches_none() {
        let cache = IconCache::default();
        let p = r"C:\definitely\not\here\nope.exe";
        assert!(lookup(&cache, p).await.is_err());
        assert_eq!(cache.map.lock().unwrap().get(p), Some(&None));
    }

    /// The worker thread round-trip: two lookups in flight at once, for
    /// different paths, both complete, and the hit is cached.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn concurrent_lookups_both_complete() {
        let cache = IconCache::default();
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_str().unwrap();
        let missing = r"C:\definitely\not\here\nope.exe";
        let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            tokio::join!(lookup(&cache, exe), lookup(&cache, missing))
        })
        .await
        .expect("both lookups complete");
        assert!(a.unwrap().starts_with("data:image/png;base64,"));
        assert!(b.is_err());
        let map = cache.map.lock().unwrap();
        assert!(matches!(map.get(exe), Some(Some(_))));
        assert_eq!(map.get(missing), Some(&None));
    }
}
