//! File types, open/save windows and writing results without ever overwriting something by accident.

use crate::settings::write_atomic;
use std::path::{Path, PathBuf};

/// "Convert from" choices, common ones first.
pub const FORMATS: &[(&str, &[&str])] = &[
    ("JPG / JPEG", &["jpg", "jpeg"]), ("PNG", &["png"]), ("BMP", &["bmp"]), ("GIF", &["gif"]), ("TIFF", &["tif", "tiff"]), ("ICO", &["ico"]),
    ("PSD", &["psd", "psb"]), ("WEBP", &["webp"]), ("HEIC / HEIF", &["heic", "heif"]), ("AVIF", &["avif"]),
    ("CR2 (Canon RAW)", &["cr2"]), ("CR3 (Canon RAW)", &["cr3"]), ("CRW (Canon RAW)", &["crw"]), ("NEF (Nikon RAW)", &["nef"]), ("ARW (Sony RAW)", &["arw"]),
    ("DNG (Adobe RAW)", &["dng"]), ("RAF (Fujifilm RAW)", &["raf"]), ("RW2 (Panasonic RAW)", &["rw2"]), ("ORF (Olympus RAW)", &["orf"]),
    ("PEF (Pentax RAW)", &["pef"]), ("DCR (Kodak RAW)", &["dcr"]), ("MRW (Minolta RAW)", &["mrw"]), ("MOS (Leaf RAW)", &["mos"]),
    ("3FR (Hasselblad RAW)", &["3fr"]), ("X3F (Sigma RAW)", &["x3f"]), ("ERF (Epson RAW)", &["erf"]), ("RAW (generic)", &["raw"]),
];

pub fn all_images() -> Vec<&'static str> {
    FORMATS.iter().flat_map(|f| f.1.iter().copied()).collect()
}

pub fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}
pub fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
pub fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}
pub fn format_of(p: &Path) -> Option<usize> {
    let e = ext(p);
    FORMATS.iter().position(|f| f.1.contains(&e.as_str()))
}

/// `path`, or "name (2).ext" and so on if something is already there.
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let (s, e) = (stem(path), path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (2..10_000).map(|n| path.with_file_name(format!("{s} ({n}){e}"))).find(|p| !p.exists()).unwrap_or_else(|| path.to_path_buf())
}

/// Write next to the source under a free name; returns where it went.
pub fn save_beside(source: &Path, new_name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let p = unique(&source.with_file_name(new_name));
    write(&p, bytes)?;
    Ok(p)
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic(path, bytes).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Windows won't let Praxel write to {}. Use Save To and pick another folder.", path.parent().unwrap_or(path).display()),
        _ => format!("Couldn't save {}: {e}", path.display()),
    })
}

fn start(last: &Path) -> rfd::FileDialog {
    let d = rfd::FileDialog::new();
    if last.is_dir() { d.set_directory(last) } else { d }
}

pub fn pick(title: &str, kind: &str, exts: &[&str], many: bool, last: &mut PathBuf) -> Vec<PathBuf> {
    let d = start(last).set_title(title).add_filter(kind, exts).add_filter("All files", &["*"]);
    let got = if many { d.pick_files().unwrap_or_default() } else { d.pick_file().into_iter().collect() };
    if let Some(p) = got.first().and_then(|p| p.parent()) {
        *last = p.to_path_buf();
    }
    got
}

pub fn pick_folder(title: &str, last: &mut PathBuf) -> Option<PathBuf> {
    let p = start(last).set_title(title).pick_folder()?;
    *last = p.clone();
    Some(p)
}

/// Where to save; the right extension is always on the end.
pub fn save_as(suggest: &Path, ext: &str) -> Option<PathBuf> {
    let d = rfd::FileDialog::new().set_title("Save as").set_file_name(name(suggest)).add_filter(ext.to_uppercase(), &[ext]);
    let d = match suggest.parent().filter(|p| p.is_dir()) {
        Some(p) => d.set_directory(p),
        None => d,
    };
    let p = d.save_file()?;
    Some(if self::ext(&p) == ext { p } else { PathBuf::from(format!("{}.{ext}", p.display())) })
}

/// Move a file to the Recycle Bin.
pub fn recycle(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
        let full = std::path::absolute(path).map_err(|e| e.to_string())?;
        let from: Vec<u16> = full.as_os_str().encode_wide().chain([0, 0]).collect();
        // SAFETY: a zeroed struct is valid here; `from` is double-NUL-terminated and outlives the call.
        let r = unsafe {
            let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
            op.wFunc = FO_DELETE;
            op.pFrom = from.as_ptr();
            op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
            SHFileOperationW(&mut op)
        };
        if r == 0 { Ok(()) } else { Err(format!("Couldn't move {} to the Recycle Bin.", name(path))) }
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_overwrites() {
        let d = std::env::temp_dir().join(format!("praxel-files-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("cat.webp");
        let a = save_beside(&src, "cat.gif", b"1").unwrap();
        let b = save_beside(&src, "cat.gif", b"2").unwrap();
        assert_eq!((name(&a), name(&b)), ("cat.gif".into(), "cat (2).gif".into()));
        assert_eq!(std::fs::read(a).unwrap(), b"1");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn formats() {
        assert_eq!(FORMATS.len(), 27);
        assert_eq!(FORMATS[format_of(Path::new("A.HEIC")).unwrap()].0, "HEIC / HEIF");
        assert!(format_of(Path::new("a.txt")).is_none());
    }
}
