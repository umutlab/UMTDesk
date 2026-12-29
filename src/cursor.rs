//! Mouse cursors: reading files, turning pictures into cursors, and the Windows setting.

use image::{RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

const KEY: PCWSTR = w!(r"Control Panel\Cursors");
const SCHEME: &str = "UMTDesk";
const SCHEME_SOURCE: PCWSTR = w!("Scheme Source");
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_PICTURE: u32 = 4096;
/// Windows picks the closest one for the screen's scaling and the pointer size setting.
const SIZES: [u32; 4] = [32, 48, 64, 96];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Arrow,
    Hand,
    IBeam,
    Wait,
    AppStarting,
    Help,
    Crosshair,
    No,
    SizeAll,
    SizeNS,
    SizeWE,
    SizeNWSE,
    SizeNESW,
    UpArrow,
    NWPen,
    Pin,
    Person,
}

impl Role {
    pub const ALL: [Self; 17] = [
        Self::Arrow,
        Self::Hand,
        Self::IBeam,
        Self::Wait,
        Self::AppStarting,
        Self::Help,
        Self::Crosshair,
        Self::No,
        Self::SizeAll,
        Self::SizeNS,
        Self::SizeWE,
        Self::SizeNWSE,
        Self::SizeNESW,
        Self::UpArrow,
        Self::NWPen,
        Self::Pin,
        Self::Person,
    ];

    /// The registry value, and the file Windows ships for it.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Arrow => ("Arrow", "aero_arrow.cur"),
            Self::Hand => ("Hand", "aero_link.cur"),
            Self::IBeam => ("IBeam", ""),
            Self::Wait => ("Wait", "aero_busy.ani"),
            Self::AppStarting => ("AppStarting", "aero_working.ani"),
            Self::Help => ("Help", "aero_helpsel.cur"),
            Self::Crosshair => ("Crosshair", ""),
            Self::No => ("No", "aero_unavail.cur"),
            Self::SizeAll => ("SizeAll", "aero_move.cur"),
            Self::SizeNS => ("SizeNS", "aero_ns.cur"),
            Self::SizeWE => ("SizeWE", "aero_ew.cur"),
            Self::SizeNWSE => ("SizeNWSE", "aero_nwse.cur"),
            Self::SizeNESW => ("SizeNESW", "aero_nesw.cur"),
            Self::UpArrow => ("UpArrow", "aero_up.cur"),
            Self::NWPen => ("NWPen", "aero_pen.cur"),
            Self::Pin => ("Pin", "aero_pin.cur"),
            Self::Person => ("Person", "aero_person.cur"),
        }
    }

    /// Guesses from the usual names in cursor packs, English or Turkish.
    pub fn guess(path: &Path) -> Option<Self> {
        let stem = path.file_stem()?.to_str()?;
        let mut spaced = String::new();
        for c in stem.chars() {
            if c.is_uppercase() && spaced.ends_with(char::is_lowercase) {
                spaced.push(' '); // "BlueLink" is two words
            }
            spaced.push(c);
        }
        let spaced = spaced.to_lowercase();
        let words: Vec<&str> = spaced.split(|c: char| !c.is_alphanumeric()).collect();
        let name = stem.to_lowercase();
        let rules: [(&[&str], Self); 17] = [
            (&["nwse", "sizenwse", "diagonal1", "dgn1"], Self::SizeNWSE),
            (&["nesw", "sizenesw", "diagonal2", "dgn2"], Self::SizeNESW),
            (&["vert", "ns", "sizens"], Self::SizeNS),
            (&["horz", "horiz", "ew", "sizewe"], Self::SizeWE),
            (&["move", "sizeall"], Self::SizeAll),
            (&["working", "appstarting", "background"], Self::AppStarting),
            (&["busy", "wait", "bekle"], Self::Wait),
            (&["help", "yardım"], Self::Help),
            (&["unavail", "forbidden", "yasak"], Self::No),
            (&["precision", "cross"], Self::Crosshair),
            (&["ibeam", "text", "beam", "metin"], Self::IBeam),
            (&["link", "hand", "bağlantı"], Self::Hand),
            (&["pen", "handwriting"], Self::NWPen),
            (&["person"], Self::Person),
            (&["pin", "location"], Self::Pin),
            (&["alternate", "uparrow"], Self::UpArrow),
            (&["arrow", "normal", "pointer", "default"], Self::Arrow),
        ];
        // "handwriting" is a pen, although it starts with "hand".
        if name.contains("handwriting") {
            return Some(Self::NWPen);
        }
        // Short words are found in many others, like "pin" in "spinning".
        let matches = |rule: &&str| match rule.len() {
            0..=3 => words.iter().any(|w| w.trim_end_matches(|c: char| c.is_ascii_digit()) == *rule),
            4 => words.iter().any(|w| w.starts_with(rule)),
            _ => name.contains(rule),
        };
        rules.iter().find(|(names, _)| names.iter().any(&matches)).map(|r| r.1)
    }
}

/// Where the click happens on a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tip {
    TopLeft,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Unsupported,
    Damaged,
    Disk,
}

/// The cursor values exactly as they were; `None` for a value that did not exist.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    values: BTreeMap<String, Option<(u32, String)>>,
    source: Option<u32>,
}

/// Checks `path` and copies it, converted when it is a picture, into `folder`.
pub fn import(path: &Path, folder: &Path, tip: Tip) -> Result<PathBuf, Problem> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let picture = match ext.as_str() {
        "cur" | "ani" => false,
        "png" => true,
        _ => return Err(Problem::Unsupported),
    };
    if fs::metadata(path).map_err(|_| Problem::Damaged)?.len() > MAX_FILE {
        return Err(Problem::Damaged);
    }
    let bytes = fs::read(path).map_err(|_| Problem::Damaged)?;
    let (bytes, ext) =
        if picture { (encode_cur(&decode(&bytes)?, tip), "cur") } else { (bytes, ext.as_str()) };

    fs::create_dir_all(folder).map_err(|_| Problem::Disk)?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let dest = (1..)
        .map(|n| folder.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .ok_or(Problem::Disk)?;
    fs::write(&dest, bytes).map_err(|_| Problem::Disk)?;
    if preview(&dest, 32).is_none() {
        let _ = fs::remove_file(&dest);
        return Err(Problem::Damaged);
    }
    Ok(dest)
}

fn decode(bytes: &[u8]) -> Result<RgbaImage, Problem> {
    let mut reader = image::ImageReader::with_format(io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PICTURE);
    limits.max_image_height = Some(MAX_PICTURE);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| Problem::Damaged)?.into_rgba8();
    trim(&image).ok_or(Problem::Damaged)
}

/// Cuts transparent borders off, so that the tip of an arrow is where the click happens.
fn trim(image: &RgbaImage) -> Option<RgbaImage> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in image.enumerate_pixels() {
        if p[3] > 16 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    (x0 < x1).then(|| imageops::crop_imm(image, x0, y0, x1 - x0, y1 - y0).to_image())
}

/// A `.cur` file with one 32-bit picture for each size.
fn encode_cur(image: &RgbaImage, tip: Tip) -> Vec<u8> {
    let mut entries = Vec::new();
    let mut data = Vec::new();
    for size in SIZES {
        let scale = f64::from(size) / f64::from(image.width().max(image.height()));
        let fit = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(1, size);
        let (w, h) = (fit(image.width()), fit(image.height()));
        let small = imageops::resize(image, w, h, imageops::FilterType::Lanczos3);
        let hot = if tip == Tip::Center { (w / 2, h / 2) } else { (0, 0) };

        let start = data.len();
        for v in [40, size, size * 2] {
            data.extend(v.to_le_bytes()); // BITMAPINFOHEADER; the height counts the mask too
        }
        data.extend(1u16.to_le_bytes());
        data.extend(32u16.to_le_bytes());
        data.extend([0; 24]);
        let pixel = |x: u32, y: u32| if x < w && y < h { small.get_pixel(x, y).0 } else { [0; 4] };
        for y in (0..size).rev() {
            for x in 0..size {
                let [r, g, b, a] = pixel(x, y);
                data.extend([b, g, r, a]);
            }
        }
        let stride = size.div_ceil(32) as usize * 4;
        for y in (0..size).rev() {
            let mut row = vec![0u8; stride];
            for x in 0..size {
                if pixel(x, y)[3] == 0 {
                    row[x as usize / 8] |= 0x80 >> (x % 8);
                }
            }
            data.extend(row);
        }
        entries.push((size, hot, data.len() - start, start));
    }
    let mut out = Vec::new();
    for v in [0u16, 2, entries.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let first = 6 + 16 * entries.len();
    for (size, hot, len, start) in entries {
        out.extend([size as u8, size as u8, 0, 0]);
        out.extend((hot.0 as u16).to_le_bytes());
        out.extend((hot.1 as u16).to_le_bytes());
        out.extend((len as u32).to_le_bytes());
        out.extend(((first + start) as u32).to_le_bytes());
    }
    out.extend(data);
    out
}

/// Draws the cursor file at `size`, or `None` when Windows cannot load it.
pub fn preview(path: &Path, size: u32) -> Option<RgbaImage> {
    let name = HSTRING::from(path);
    let side = size as i32;
    // SAFETY: the loaded cursor is destroyed after drawing.
    unsafe {
        let cursor = HCURSOR(LoadImageW(None, &name, IMAGE_CURSOR, side, side, LR_LOADFROMFILE).ok()?.0);
        let image = draw(cursor, size);
        let _ = DestroyCursor(cursor);
        image
    }
}

fn draw(cursor: HCURSOR, size: u32) -> Option<RgbaImage> {
    let side = size as i32;
    // SAFETY: `cursor` is valid; every other handle is released before returning; `bits` points at size*size
    // 32-bit pixels for as long as the bitmap lives.
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let mut image = None;
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, bitmap.into());
            let count = size as usize * size as usize;
            // Old cursors have no alpha, so it is measured by drawing on black and on white.
            let draw = |background: u8| {
                std::ptr::write_bytes(bits.cast::<u8>(), background, count * 4);
                let ok = DrawIconEx(dc, 0, 0, HICON(cursor.0), side, side, 0, None, DI_NORMAL).is_ok();
                let _ = GdiFlush();
                ok.then(|| std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), count).to_vec())
            };
            if let (Some(black), Some(white)) = (draw(0), draw(255)) {
                let pixels = black.iter().zip(&white).flat_map(|(b, w)| unblend(*b, *w)).collect();
                image = RgbaImage::from_raw(size, size, pixels);
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
        image
    }
}

/// The cursor Windows draws itself when a role has no file.
pub fn preview_builtin(role: Role, size: u32) -> Option<RgbaImage> {
    let name = match role {
        Role::IBeam => IDC_IBEAM,
        Role::Crosshair => IDC_CROSS,
        _ => return None,
    };
    // SAFETY: a shared system cursor, which must not be destroyed.
    draw(unsafe { LoadCursorW(None, name) }.ok()?, size)
}

/// Moves the visible part to the middle, for showing it in a list.
pub fn centered(image: &RgbaImage) -> RgbaImage {
    let (w, h) = image.dimensions();
    let seen = image.enumerate_pixels().filter(|p| p.2.0[3] > 0).map(|(x, y, _)| (x, y));
    let area = seen.fold(None, |a: Option<[u32; 4]>, (x, y)| {
        let [l, t, r, b] = a.unwrap_or([x, y, x, y]);
        Some([l.min(x), t.min(y), r.max(x), b.max(y)])
    });
    let Some([l, t, r, b]) = area else { return image.clone() };
    let part = image::imageops::crop_imm(image, l, t, r - l + 1, b - t + 1).to_image();
    let mut out = RgbaImage::new(w, h);
    let at = (i64::from((w - part.width()) / 2), i64::from((h - part.height()) / 2));
    image::imageops::replace(&mut out, &part, at.0, at.1);
    out
}

/// The colour that gives `black` over black and `white` over white (both BGRA).
fn unblend(black: [u8; 4], white: [u8; 4]) -> [u8; 4] {
    let alpha = 255 - white[1].saturating_sub(black[1]);
    let full = |c: u8| if alpha == 0 { 0 } else { (u32::from(c) * 255 / u32::from(alpha)).min(255) as u8 };
    [full(black[2]), full(black[1]), full(black[0]), alpha]
}

pub fn snapshot() -> Snapshot {
    snapshot_at(KEY)
}

/// The file Windows uses for `role` now; `None` for the built-in one.
pub fn current(role: Role) -> Option<PathBuf> {
    let (_, text) = read(KEY, role.names().0)?;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let path = match text.get(..12) {
        Some(start) if start.eq_ignore_ascii_case("%SystemRoot%") => format!("{root}{}", &text[12..]),
        _ => text,
    };
    (!path.is_empty()).then(|| path.into())
}

/// Sets the given roles and leaves the others as they are.
pub fn apply(files: &BTreeMap<Role, PathBuf>) -> io::Result<()> {
    apply_at(KEY, files)?;
    refresh()
}

/// Whether the cursors in use were set by `apply`.
pub fn is_ours() -> bool {
    read(KEY, "").is_some_and(|(_, scheme)| scheme == SCHEME)
}

pub fn restore(saved: &Snapshot) -> io::Result<()> {
    restore_at(KEY, saved)?;
    refresh()
}

pub fn windows_default() -> io::Result<()> {
    restore(&default_snapshot())
}

fn refresh() -> io::Result<()> {
    // SAFETY: SPI_SETCURSORS takes no pointer.
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE) }.map_err(io::Error::other)
}

fn default_snapshot() -> Snapshot {
    let mut values = BTreeMap::from([(String::new(), Some((REG_SZ.0, "Windows Default".to_owned())))]);
    for (name, file) in Role::ALL.map(Role::names) {
        let path = if file.is_empty() { String::new() } else { format!(r"%SystemRoot%\cursors\{file}") };
        values.insert(name.into(), Some((REG_EXPAND_SZ.0, path)));
    }
    Snapshot { values, source: Some(2) }
}

fn snapshot_at(key: PCWSTR) -> Snapshot {
    let names = [""].into_iter().chain(Role::ALL.map(|r| r.names().0));
    let values = names.map(|n| (n.to_owned(), read(key, n))).collect();
    let (mut source, mut size) = (0u32, 4u32);
    // SAFETY: the buffer is four bytes, as `size` says.
    let status = unsafe {
        let out = Some((&raw mut source).cast());
        RegGetValueW(HKEY_CURRENT_USER, key, SCHEME_SOURCE, RRF_RT_REG_DWORD, None, out, Some(&mut size))
    };
    Snapshot { values, source: status.is_ok().then_some(source) }
}

/// Reads a string value without expanding it. The empty name is the key's default value.
fn read(key: PCWSTR, name: &str) -> Option<(u32, String)> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let mut kind = REG_VALUE_TYPE(0);
    // SAFETY: `size` is the buffer's size in bytes; the result is always terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            Some(&mut kind),
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then(|| (kind.0, crate::monitors::from_wide(&buffer)))
}

fn write(key: PCWSTR, name: &str, kind: u32, text: &str) -> io::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let bytes = size_of_val(wide.as_slice()) as u32;
    // SAFETY: a terminated wide string and its length in bytes.
    let status = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name), kind, Some(wide.as_ptr().cast()), bytes)
    };
    status.ok().map_err(io::Error::other)
}

fn apply_at(key: PCWSTR, files: &BTreeMap<Role, PathBuf>) -> io::Result<()> {
    for (role, path) in files {
        write(key, role.names().0, REG_EXPAND_SZ.0, &path.to_string_lossy())?;
    }
    write(key, "", REG_SZ.0, SCHEME)?;
    set_source(key, Some(0))
}

fn set_source(key: PCWSTR, source: Option<u32>) -> io::Result<()> {
    // SAFETY: a four byte value and its size.
    let status = unsafe {
        match source {
            Some(v) => {
                let data = Some((&raw const v).cast());
                RegSetKeyValueW(HKEY_CURRENT_USER, key, SCHEME_SOURCE, REG_DWORD.0, data, 4)
            }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, key, SCHEME_SOURCE),
        }
    };
    if status == ERROR_FILE_NOT_FOUND { Ok(()) } else { status.ok().map_err(io::Error::other) }
}

fn restore_at(key: PCWSTR, saved: &Snapshot) -> io::Result<()> {
    for (name, value) in &saved.values {
        match value {
            Some((kind, text)) => write(key, name, *kind, text)?,
            None => {
                // SAFETY: only names this module knows are ever saved.
                let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(name)) };
                if status != ERROR_FILE_NOT_FOUND {
                    status.ok().map_err(io::Error::other)?;
                }
            }
        }
    }
    set_source(key, saved.source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("umt-cursor-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A red block with a transparent border.
    fn picture() -> RgbaImage {
        RgbaImage::from_fn(80, 60, |x, y| {
            if (10..70).contains(&x) && (10..40).contains(&y) { Rgba([255, 0, 0, 255]) } else { Rgba([0; 4]) }
        })
    }

    fn hotspot(path: &Path, size: i32) -> (u32, u32) {
        let mut info = ICONINFO::default();
        // SAFETY: handles are released below.
        unsafe {
            let h =
                LoadImageW(None, &HSTRING::from(path), IMAGE_CURSOR, size, size, LR_LOADFROMFILE).unwrap();
            GetIconInfo(HICON(h.0), &mut info).unwrap();
            let _ = DeleteObject(info.hbmMask.into());
            let _ = DeleteObject(info.hbmColor.into());
            DestroyCursor(HCURSOR(h.0)).unwrap();
        }
        (info.xHotspot, info.yHotspot)
    }

    #[test]
    fn a_picture_becomes_a_cursor_windows_can_load() {
        let dir = temp("png");
        picture().save(dir.join("ok.png")).unwrap();
        let cur = import(&dir.join("ok.png"), &dir.join("out"), Tip::TopLeft).unwrap();
        assert_eq!(cur.file_name().unwrap(), "ok.cur");
        let shown = preview(&cur, 32).unwrap();
        assert_eq!(shown.get_pixel(2, 2).0, [255, 0, 0, 255], "the border was trimmed");
        assert_eq!(shown.get_pixel(2, 30).0[3], 0, "below the block it stays transparent");
        assert_eq!((hotspot(&cur, 32), hotspot(&cur, 64)), ((0, 0), (0, 0)));

        let again = import(&dir.join("ok.png"), &dir.join("out"), Tip::Center).unwrap();
        assert_ne!(again, cur, "an existing cursor is never overwritten");
        assert_eq!((hotspot(&again, 32), hotspot(&again, 64)), ((16, 8), (32, 16)));
        assert_eq!(import(&cur, &dir.join("copy"), Tip::TopLeft).unwrap(), dir.join("copy").join("ok.cur"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn roles_without_a_file_still_have_a_picture() {
        for role in [Role::IBeam, Role::Crosshair] {
            let image = preview_builtin(role, 64).expect("Windows draws it");
            assert!(image.pixels().any(|p| p.0[3] > 200 && p.0[0] > 200), "visible on a dark page");
        }
    }

    #[test]
    fn list_pictures_are_centred() {
        let mut image = RgbaImage::new(20, 20);
        image.put_pixel(0, 0, Rgba([9, 9, 9, 255]));
        image.put_pixel(3, 1, Rgba([9, 9, 9, 255]));
        let out = centered(&image);
        assert_eq!(
            (out.dimensions(), out.get_pixel(8, 9).0[3], out.get_pixel(0, 0).0[3]),
            ((20, 20), 255, 0)
        );
        assert_eq!(centered(&RgbaImage::new(4, 4)), RgbaImage::new(4, 4), "an empty picture is fine");
    }

    #[test]
    fn bad_files_are_refused_and_leave_nothing_behind() {
        let dir = temp("bad");
        let out = dir.join("out");
        for name in ["a.cur", "a.ani", "a.png"] {
            fs::write(dir.join(name), b"not a cursor").unwrap();
            assert_eq!(import(&dir.join(name), &out, Tip::TopLeft), Err(Problem::Damaged), "{name}");
        }
        assert_eq!(import(Path::new("a.exe"), &out, Tip::TopLeft), Err(Problem::Unsupported));
        RgbaImage::new(8, 8).save(dir.join("empty.png")).unwrap();
        assert_eq!(import(&dir.join("empty.png"), &out, Tip::TopLeft), Err(Problem::Damaged));
        RgbaImage::from_pixel(MAX_PICTURE + 1, 1, Rgba([9; 4])).save(dir.join("wide.png")).unwrap();
        assert_eq!(import(&dir.join("wide.png"), &out, Tip::TopLeft), Err(Problem::Damaged));
        assert_eq!(fs::read_dir(&out).map_or(0, Iterator::count), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn earlier_cursors_come_back_exactly() {
        let path = HSTRING::from(format!(r"Software\UMTDesk\Test-{}", std::process::id()));
        let key = PCWSTR(path.as_ptr());
        write(key, "Arrow", REG_EXPAND_SZ.0, r"%SystemRoot%\Cursors\mac\Normal.cur").unwrap();
        write(key, "Hand", REG_SZ.0, r"C:\özel\el.cur").unwrap();
        write(key, "", REG_SZ.0, "Benim setim").unwrap();
        write(key, "Grab", REG_SZ.0, "baska").unwrap();
        let before = snapshot_at(key);
        let stored: Snapshot = serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();

        let files = BTreeMap::from([(Role::Arrow, PathBuf::from("a.cur")), (Role::Wait, "w.ani".into())]);
        apply_at(key, &files).unwrap();
        assert_eq!(read(key, "Arrow").unwrap().1, "a.cur");
        assert_eq!(read(key, "Hand").unwrap().1, r"C:\özel\el.cur", "other roles stay");
        assert_ne!(snapshot_at(key), before);

        restore_at(key, &stored).unwrap();
        assert_eq!(snapshot_at(key), before);
        assert_eq!(read(key, "Wait"), None, "a value that was missing is missing again");
        assert_eq!(read(key, "Grab").unwrap().1, "baska", "unknown values are never touched");
        // SAFETY: removes only the key made by this test.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, key) }.ok().unwrap();
    }

    #[test]
    fn windows_defaults_exist_on_this_computer() {
        let folder = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("cursors");
        for role in Role::ALL {
            let file = role.names().1;
            assert!(file.is_empty() || folder.join(file).is_file(), "{file}");
        }
    }

    #[test]
    fn pack_file_names_are_recognised() {
        for (name, role) in [
            ("Normal.cur", Role::Arrow),
            ("aero_link.cur", Role::Hand),
            ("Handwriting.cur", Role::NWPen),
            ("Text.cur", Role::IBeam),
            ("Working.ani", Role::AppStarting),
            ("Busy.ani", Role::Wait),
            ("aero_nwse.cur", Role::SizeNWSE),
            ("Diagonal2.cur", Role::SizeNESW),
            ("Vertical.cur", Role::SizeNS),
            ("uparrow.cur", Role::UpArrow),
            ("Unavailable.cur", Role::No),
        ] {
            assert_eq!(Role::guess(Path::new(name)), Some(role), "{name}");
        }
        for name in ["kedi.png", "Spinning.ani", "penguin.png", "open.cur", "context.cur", "shand.cur"] {
            assert_eq!(Role::guess(Path::new(name)), None, "{name}");
        }
        for (name, role) in [
            ("Pin.cur", Role::Pin),
            ("aero_pen.cur", Role::NWPen),
            ("Pen1.cur", Role::NWPen),
            ("ns 2.cur", Role::SizeNS),
            ("Pin2.cur", Role::Pin),
            ("BlueLink.cur", Role::Hand),
        ] {
            assert_eq!(Role::guess(Path::new(name)), Some(role), "{name}");
        }
    }
}
