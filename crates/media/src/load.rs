//! Opening any picture Praxel supports, whatever its extension says it is.

use crate::Anim;
use image::RgbaImage;
use std::path::Path;

pub const RAW_EXTS: &[&str] = &["cr2", "cr3", "crw", "nef", "arw", "dng", "raf", "rw2", "orf", "pef", "dcr", "mrw", "mos", "3fr", "x3f", "erf", "raw"];

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// HEIF-family brand ("heic", "avif", …) of an ISO file.
fn brand(b: &[u8]) -> Option<&'static str> {
    if b.len() < 16 || &b[4..8] != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let end = size.clamp(16, 256).min(b.len());
    let brands: Vec<&[u8]> = std::iter::once(&b[8..12]).chain(b[16..end].chunks_exact(4)).collect();
    if brands.iter().any(|x| *x == b"avif" || *x == b"avis") {
        Some("avif")
    } else if brands.iter().any(|x| matches!(*x, b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1")) {
        Some("heic")
    } else {
        None
    }
}

/// What the file really is, as a short upper-case name ("PNG", "HEIC", …).
pub fn kind(bytes: &[u8], path: Option<&Path>) -> String {
    if let Some(b) = brand(bytes) {
        return b.to_uppercase();
    }
    if bytes.starts_with(b"8BPS") {
        return "PSD".into();
    }
    let e = path.map(ext).unwrap_or_default();
    if RAW_EXTS.contains(&e.as_str()) {
        return e.to_uppercase();
    }
    crate::sniff(bytes).map(str::to_uppercase).unwrap_or_else(|| e.to_uppercase())
}

/// Read a picture or animation from disk.
pub fn file(path: &Path, max_frames: usize) -> Result<Anim, String> {
    let e = ext(path);
    if RAW_EXTS.contains(&e.as_str()) {
        return raw(path).map(Anim::still);
    }
    let meta = std::fs::metadata(path).map_err(|e| format!("Couldn't open {}: {e}", path.display()))?;
    if meta.len() > 2 << 30 {
        return Err("This file is over 2 GB - too big for a picture.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    self::bytes(&bytes, max_frames)
}

/// Read a picture or animation from memory (everything but camera RAW).
pub fn bytes(b: &[u8], max_frames: usize) -> Result<Anim, String> {
    match brand(b) {
        Some("avif") => avif(b).map(Anim::still),
        Some(_) => heic(b).map(Anim::still),
        None if b.starts_with(b"8BPS") => crate::psd::read(b).map(Anim::still),
        None => crate::decode(b, max_frames),
    }
}

fn check(w: usize, h: usize) -> Result<(), String> {
    if w == 0 || h == 0 || w as u64 * h as u64 > crate::MAX_PIXELS {
        return Err(format!("This picture is too big ({w} × {h})."));
    }
    Ok(())
}

fn heic(b: &[u8]) -> Result<RgbaImage, String> {
    let e = |e: String| format!("This HEIC photo can't be read ({e}).");
    let img = heic_decoder::decode(b).map_err(|x| e(x.to_string()))?;
    check(img.width as usize, img.height as usize)?;
    if img.alpha.is_some() {
        let p = img.to_rgba8().map_err(|x| e(x.to_string()))?;
        return RgbaImage::from_raw(p.width as u32, p.height as u32, p.data).ok_or_else(|| e("size".into()));
    }
    let p = img.to_rgb8().map_err(|x| e(x.to_string()))?;
    let rgb = image::RgbImage::from_raw(p.width as u32, p.height as u32, p.data).ok_or_else(|| e("size".into()))?;
    Ok(image::DynamicImage::ImageRgb8(rgb).into_rgba8())
}

fn avif(b: &[u8]) -> Result<RgbaImage, String> {
    use avif_decode::Image as I;
    let e = |e: avif_decode::Error| format!("This AVIF can't be read ({e}).");
    let img = avif_decode::Decoder::from_avif(b).map_err(e)?.to_image().map_err(e)?;
    fn go<P: Copy>(v: &imgref::ImgVec<P>, f: impl Fn(P) -> [u8; 4]) -> Result<RgbaImage, String> {
        check(v.width(), v.height())?;
        let data: Vec<u8> = v.pixels().flat_map(f).collect();
        RgbaImage::from_raw(v.width() as u32, v.height() as u32, data).ok_or_else(|| "This AVIF is damaged.".into())
    }
    // 10- and 12-bit pictures come back scaled to 16 bits
    let n = |v: u16| (v >> 8) as u8;
    match img {
        I::Rgb8(v) => go(&v, |p| [p.r, p.g, p.b, 255]),
        I::Rgba8(v) => go(&v, |p| [p.r, p.g, p.b, p.a]),
        I::Rgb16(v) => go(&v, |p| [n(p.r), n(p.g), n(p.b), 255]),
        I::Rgba16(v) => go(&v, |p| [n(p.r), n(p.g), n(p.b), n(p.a)]),
        I::Gray8(v) => go(&v, |p| [p.value(), p.value(), p.value(), 255]),
        I::Gray16(v) => go(&v, |p| [n(p.value()), n(p.value()), n(p.value()), 255]),
    }
}

/// Camera RAW: developed properly where the camera is known, else the full-size preview the camera stored.
fn raw(path: &Path) -> Result<RgbaImage, String> {
    let p = path.to_path_buf();
    let go = std::panic::catch_unwind(move || {
        let params = rawler::decoders::RawDecodeParams::default();
        rawler::analyze::raw_to_srgb(&p, &params).map_err(|e| e.to_string())
            .or_else(|why| rawler::analyze::extract_full_pixels(&p, &params).or_else(|_| rawler::analyze::extract_preview_pixels(&p, &params)).map_err(|_| why))
    });
    let img = match go {
        Ok(Ok(i)) => i.into_rgba8(),
        other => {
            // last resort: the biggest JPEG inside the file
            let b = std::fs::read(path).map_err(|e| e.to_string())?;
            match biggest_jpeg(&b) {
                Some(i) => i,
                None => return Err(match other {
                    Ok(Err(e)) => format!("This camera RAW file can't be read ({e})."),
                    _ => "This camera RAW file can't be read.".into(),
                }),
            }
        }
    };
    check(img.width() as usize, img.height() as usize)?;
    Ok(img)
}

fn biggest_jpeg(b: &[u8]) -> Option<RgbaImage> {
    let mut starts: Vec<usize> = b.windows(3).enumerate().filter(|(_, w)| *w == [0xFF, 0xD8, 0xFF]).map(|(i, _)| i).collect();
    starts.truncate(24);
    let mut best: Option<(u64, usize)> = None;
    for s in starts {
        if let Ok((w, h)) = image::ImageReader::with_format(std::io::Cursor::new(&b[s..]), image::ImageFormat::Jpeg).into_dimensions() {
            let n = w as u64 * h as u64;
            if w >= 320 && best.is_none_or(|(m, _)| n > m) {
                best = Some((n, s));
            }
        }
    }
    let (_, s) = best?;
    image::load_from_memory_with_format(&b[s..], image::ImageFormat::Jpeg).ok().map(|i| i.into_rgba8())
}

/// Write AVIF (one picture). Quality 1-100.
pub fn encode_avif(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let px: Vec<rgb::RGBA8> = img.pixels().map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3])).collect();
    let opaque = px.iter().all(|p| p.a == 255);
    // big pictures use a quicker setting: the size difference is a few per cent, the wait isn't
    let speed = if img.width() as u64 * img.height() as u64 > 4_000_000 { 8 } else { 7 };
    let enc = ravif::Encoder::new().with_quality(quality.clamp(1, 100) as f32).with_alpha_quality(quality.max(80) as f32).with_speed(speed);
    let (w, h) = (img.width() as usize, img.height() as usize);
    let r = if opaque {
        let rgb: Vec<rgb::RGB8> = px.iter().map(|p| rgb::RGB8::new(p.r, p.g, p.b)).collect();
        enc.encode_rgb(imgref::Img::new(rgb.as_slice(), w, h))
    } else {
        enc.encode_rgba(imgref::Img::new(px.as_slice(), w, h))
    };
    r.map(|r| r.avif_file).map_err(|e| format!("Couldn't write the AVIF: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avif_round_trip_keeps_transparency() {
        let img = RgbaImage::from_fn(96, 64, |x, y| image::Rgba([(x * 2) as u8, (y * 3) as u8, 90, if x < 20 { 0 } else { 255 }]));
        let b = encode_avif(&img, 90).unwrap();
        assert_eq!(kind(&b, None), "AVIF");
        let back = bytes(&b, 1).unwrap().frames.remove(0);
        assert_eq!(back.dimensions(), (96, 64));
        assert!(back.get_pixel(5, 30)[3] < 20 && back.get_pixel(60, 30)[3] > 235);
        let (p, q) = (back.get_pixel(60, 30), img.get_pixel(60, 30));
        assert!((0..3).all(|c| (p[c] as i32 - q[c] as i32).abs() < 14), "{p:?} {q:?}");
    }

    #[test]
    fn rubbish_never_panics() {
        for b in [&b""[..], b"8BPS", b"\0\0\0\x18ftypheic\0\0\0\0heicmif1", b"\0\0\0\x18ftypavif\0\0\0\0avifmif1", b"GIF89a", b"RIFF\0\0\0\0WEBP"] {
            assert!(bytes(b, 10).is_err());
        }
    }
}
