//! What the look of the page changes outside it: the window's title bar, and
//! what the tray needs to know while there is no window. And the fonts of this
//! PC to choose from.

use serde::{Deserialize, Serialize};

/// A colour, `#RRGGBB` to the page.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub [u8; 3]);

impl TryFrom<String> for Rgb {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let digits = text
            .strip_prefix('#')
            .filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()));
        let number = digits.and_then(|d| u32::from_str_radix(d, 16).ok());
        let [_, r, g, b] = number.ok_or("not a colour")?.to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

impl From<Rgb> for String {
    fn from(Rgb([r, g, b]): Rgb) -> Self {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

/// The colours of traffic coming in and going out.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    pub down: Rgb,
    pub up: Rgb,
}

/// The part of the look that the tray wears before any window is open.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct TrayLook {
    /// For a light taskbar and for a dark one.
    pub light: Flow,
    pub dark: Flow,
    /// Text size in percent, which the popup grows with.
    pub size: u16,
}

impl Default for TrayLook {
    fn default() -> Self {
        // The Estuary theme, as in themes.ts.
        Self {
            light: Flow {
                down: Rgb([0x0b, 0x63, 0x9c]),
                up: Rgb([0xc4, 0x65, 0x0f]),
            },
            dark: Flow {
                down: Rgb([0x47, 0xa4, 0xe5]),
                up: Rgb([0xd5, 0x81, 0x3a]),
            },
            size: 100,
        }
    }
}

impl TrayLook {
    /// What the page sent, with a text size that it can have.
    pub fn checked(self) -> Self {
        Self {
            size: self.size.clamp(90, 150),
            ..self
        }
    }

    pub fn on(&self, light_taskbar: bool) -> Flow {
        if light_taskbar {
            self.light
        } else {
            self.dark
        }
    }
}

/// Whether the taskbar is light. It has a setting of its own, apart from the
/// one for apps, and is dark where Windows does not say. Linux desktops do not
/// say at all, and most have a dark one.
#[cfg(windows)]
pub fn light_taskbar() -> bool {
    use windows_sys::core::w;
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both names are NUL-terminated, and the value has room for the
    // number that the flag asks for.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut light).cast(),
            &mut size,
        )
    };
    read == 0 && light != 0
}

#[cfg(not(windows))]
pub fn light_taskbar() -> bool {
    false
}

/// What the title bar is painted with.
#[derive(Deserialize, Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Tint {
    water: Rgb,
    ink: Rgb,
    /// Its buttons are drawn for a dark ground.
    dark: bool,
}

/// Paints the title bar of the window like the page under it. `None` gives it
/// back to Windows. Windows 10 only takes light or dark. On Linux the title bar
/// is the desktop's own.
#[tauri::command]
pub fn window_tint(window: tauri::WebviewWindow, tint: Option<Tint>) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
        };

        let Ok(hwnd) = window.hwnd() else { return };
        let set = |attribute: i32, value: u32| {
            // SAFETY: a window of ours, and all three attributes are 4 bytes.
            // An older Windows refuses those it does not know.
            unsafe {
                DwmSetWindowAttribute(hwnd.0, attribute as u32, (&raw const value).cast(), 4)
            };
        };
        if let Some(tint) = tint {
            set(DWMWA_USE_IMMERSIVE_DARK_MODE, tint.dark.into());
        }
        let colour = |of: fn(Tint) -> Rgb| tint.map_or(DWMWA_COLOR_DEFAULT, |t| colorref(of(t)));
        set(DWMWA_CAPTION_COLOR, colour(|t| t.water));
        set(DWMWA_TEXT_COLOR, colour(|t| t.ink));
    }
    #[cfg(not(windows))]
    let _ = (window, tint);
}

/// The families of the fonts on this PC, in the order of the alphabet.
#[tauri::command]
pub async fn fonts_list() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(installed_fonts)
        .await
        .unwrap_or_default()
}

/// As Windows wants a colour.
#[cfg_attr(not(windows), allow(dead_code))]
fn colorref(Rgb([r, g, b]): Rgb) -> u32 {
    u32::from_le_bytes([r, g, b, 0])
}

/// Whether a font that Windows lists is one a page can use. `kind` is the font
/// type that comes with it.
#[cfg_attr(not(windows), allow(dead_code))]
fn usable(family: &str, charset: u8, kind: u32) -> bool {
    const SYMBOLS: u8 = 2;
    const OEM: u8 = 255;
    const RASTER: u32 = 1;
    /// A name this long may have lost its end.
    const CUT_OFF: usize = 31;
    kind & RASTER == 0
        && charset != SYMBOLS
        // All that the old fonts made of lines have.
        && charset != OEM
        // The same font once more, for text from top to bottom.
        && !family.starts_with('@')
        && family.encode_utf16().count() < CUT_OFF
        && fits_a_style(family)
}

/// Whether a family can be put between quotes in a style.
fn fits_a_style(family: &str) -> bool {
    !family.is_empty() && !family.contains(|c: char| c.is_control() || "\"'\\;{}<>".contains(c))
}

#[cfg(windows)]
fn installed_fonts() -> Vec<String> {
    use std::collections::BTreeMap;

    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW, TEXTMETRICW,
    };

    type Names = BTreeMap<String, String>;

    /// Called for each family, once for every script it has.
    unsafe extern "system" fn found(
        font: *const LOGFONTW,
        _: *const TEXTMETRICW,
        kind: u32,
        names: LPARAM,
    ) -> i32 {
        // SAFETY: Windows hands over a font for the time of this call, and
        // `names` is the map below, which nothing else holds meanwhile.
        let (font, names) = unsafe { (&*font, &mut *(names as *mut Names)) };
        let name = font.lfFaceName.split(|&c| c == 0).next().unwrap_or(&[]);
        let family = String::from_utf16_lossy(name);
        if usable(&family, font.lfCharSet, kind) {
            names.insert(family.to_lowercase(), family);
        }
        1 // go on
    }

    let mut names = Names::new();
    // SAFETY: all-zero is a valid LOGFONTW. No name in it asks for every font.
    let mut every: LOGFONTW = unsafe { std::mem::zeroed() };
    every.lfCharSet = DEFAULT_CHARSET;
    // SAFETY: the screen's device context is given back, and `found` gets the
    // map it expects, which outlives the call.
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExW(screen, &every, Some(found), &raw mut names as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), screen);
    }
    names.into_values().collect()
}

#[cfg(not(windows))]
fn installed_fonts() -> Vec<String> {
    use gtk::pango::prelude::FontFamilyExt;

    let families = crate::gtk_main::on_main(|| {
        let fonts = gtk::gdk::pango_context_get()?.list_families();
        Some(fonts.iter().map(|f| f.name().to_string()).collect())
    });
    let mut families: Vec<String> = families.unwrap_or_default();
    families.retain(|family| fits_a_style(family));
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup();
    families
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_reads_as_the_page_writes_it() {
        let read = |text: &str| serde_json::from_str::<Rgb>(&format!("\"{text}\"")).ok();
        assert_eq!(read("#0B639C"), Some(Rgb([0x0b, 0x63, 0x9c])));
        assert_eq!(read("#0b639c"), Some(Rgb([0x0b, 0x63, 0x9c])));
        for bad in [
            "", "#", "0B639C", "#0B639", "#0B639C0", "#+B639C", "red", "#ÄB63",
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
        let written = serde_json::to_string(&Rgb([0x0b, 0x63, 0x9c])).unwrap();
        assert_eq!(written, "\"#0B639C\"");
    }

    #[test]
    fn windows_wants_blue_first() {
        assert_eq!(colorref(Rgb([0x12, 0x34, 0x56])), 0x0056_3412);
    }

    #[test]
    fn without_a_choice_the_tray_wears_the_first_theme() {
        let themes = include_str!("../../src/look/themes.ts");
        let first = &themes[themes.find("export const THEMES").unwrap()..];
        let line = |mode: &str| {
            let from = first.find(&format!("{mode}: palette(")).unwrap();
            &first[from..from + first[from..].find('\n').unwrap()]
        };
        let look = TrayLook::default();
        for (mode, flow) in [("light", look.light), ("dark", look.dark)] {
            let (down, up) = (String::from(flow.down), String::from(flow.up));
            let wanted = format!("\"{down}\", \"{up}\", \"");
            assert!(line(mode).contains(&wanted), "{mode}: {wanted}");
        }
        assert_eq!(look.size, 100);
        assert_eq!(look.on(true), look.light);
        assert_eq!(look.on(false), look.dark);
    }

    #[test]
    fn a_text_size_from_the_page_is_kept_within_reason() {
        let sized = |size| {
            TrayLook {
                size,
                ..TrayLook::default()
            }
            .checked()
            .size
        };
        assert_eq!(sized(0), 90);
        assert_eq!(sized(125), 125);
        assert_eq!(sized(u16::MAX), 150);
    }

    #[test]
    fn only_fonts_a_page_can_use_are_offered() {
        const TRUETYPE: u32 = 4;
        assert!(usable("Segoe UI", 0, TRUETYPE));
        assert!(usable("Source Sans 3", 0, 0)); // OpenType with PostScript outlines
        assert!(!usable("@Malgun Gothic", 129, TRUETYPE)); // for vertical text
        assert!(!usable("Wingdings", 2, TRUETYPE)); // symbols
        assert!(!usable("Courier", 0, 1)); // a picture for each letter
        assert!(!usable("Modern", 255, 0)); // lines
        assert!(!usable("", 0, TRUETYPE));
        // Windows cuts names off here, and a page would not find the font.
        assert!(!usable("A Name With Exactly Thirty-One C", 0, TRUETYPE));
        assert!(!usable("Bad \"Quote", 0, TRUETYPE));
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_has_fonts() {
        let fonts = installed_fonts();
        assert!(fonts.iter().any(|f| f == "Segoe UI"), "{fonts:?}");
        assert!(fonts.is_sorted_by_key(|f| f.to_lowercase()));
        let mut once = fonts.clone();
        once.dedup();
        assert_eq!(once, fonts);
    }
}
