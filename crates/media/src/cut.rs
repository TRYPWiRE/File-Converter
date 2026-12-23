//! Cutting a background out by colour: magic wand, clear-from-the-edges, brushes and edge tidying.
//! The picture's colours are never touched - only its mask (255 = kept, 0 = see-through) changes.

use image::{GrayImage, RgbaImage};

/// The picture's own transparency as a mask.
pub fn mask_of(img: &RgbaImage) -> GrayImage {
    GrayImage::from_raw(img.width(), img.height(), img.as_raw().chunks_exact(4).map(|p| p[3]).collect()).expect("size")
}

pub fn apply(img: &RgbaImage, mask: &GrayImage) -> RgbaImage {
    let mut out = img.clone();
    for (p, m) in out.as_mut().chunks_exact_mut(4).zip(mask.as_raw()) {
        p[3] = *m;
    }
    out
}

/// Which pixels are within `tol` of `c` on every channel (or already see-through).
fn alike(img: &RgbaImage, mask: &GrayImage, c: [u8; 3], tol: u8) -> Vec<bool> {
    let t = tol as i16;
    img.as_raw().chunks_exact(4).zip(mask.as_raw())
        .map(|(p, m)| *m == 0 || (0..3).all(|k| (p[k] as i16 - c[k] as i16).abs() <= t)).collect()
}

/// The connected patch of `ok` pixels around (x, y): whole spans at a time, so big pictures stay quick.
fn flood(ok: &[bool], w: usize, h: usize, x: usize, y: usize, hit: &mut [bool]) {
    if !ok[y * w + x] || hit[y * w + x] {
        return;
    }
    let mut stack = vec![(x, y)];
    while let Some((x, y)) = stack.pop() {
        let row = y * w;
        if hit[row + x] {
            continue;
        }
        let mut l = x;
        while l > 0 && ok[row + l - 1] && !hit[row + l - 1] {
            l -= 1;
        }
        let mut r = x;
        while r + 1 < w && ok[row + r + 1] && !hit[row + r + 1] {
            r += 1;
        }
        hit[row + l..=row + r].fill(true);
        for ny in [y.wrapping_sub(1), y + 1] {
            if ny >= h {
                continue;
            }
            let nr = ny * w;
            let mut on = false;
            for i in l..=r {
                let k = ok[nr + i] && !hit[nr + i];
                if k && !on {
                    stack.push((i, ny));
                }
                on = k;
            }
        }
    }
}

fn clear(mask: &mut GrayImage, hit: &[bool]) -> usize {
    let mut n = 0;
    for (m, h) in mask.iter_mut().zip(hit) {
        if *h {
            *m = 0;
            n += 1;
        }
    }
    n
}

/// Magic wand at (x, y): clears the connected patch, or that colour everywhere. Returns how many pixels.
pub fn wand(img: &RgbaImage, mask: &mut GrayImage, x: u32, y: u32, tol: u8, connected: bool) -> usize {
    if x >= img.width() || y >= img.height() {
        return 0;
    }
    let p = img.get_pixel(x, y);
    let ok = alike(img, mask, [p[0], p[1], p[2]], tol);
    let hit = if connected {
        let mut hit = vec![false; ok.len()];
        flood(&ok, img.width() as usize, img.height() as usize, x as usize, y as usize, &mut hit);
        hit
    } else {
        ok
    };
    clear(mask, &hit)
}

/// Clear everything joined to the four corners that matches them.
pub fn from_edges(img: &RgbaImage, mask: &mut GrayImage, tol: u8) -> usize {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut all = vec![false; w * h];
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        if all[y * w + x] {
            continue;
        }
        let p = img.get_pixel(x as u32, y as u32);
        let ok = alike(img, mask, [p[0], p[1], p[2]], tol);
        let mut hit = vec![false; w * h];
        flood(&ok, w, h, x, y, &mut hit);
        all.iter_mut().zip(hit).for_each(|(a, b)| *a |= b);
    }
    clear(mask, &all)
}

/// Paint a round brush from `a` to `b`; returns the rectangle that changed (x0, y0, x1, y1), exclusive.
pub fn stroke(mask: &mut GrayImage, a: (f32, f32), b: (f32, f32), size: f32, value: u8) -> Option<(u32, u32, u32, u32)> {
    let r = (size / 2.0).max(0.5);
    let (w, h) = (mask.width() as f32, mask.height() as f32);
    let x0 = (a.0.min(b.0) - r - 1.0).max(0.0) as u32;
    let y0 = (a.1.min(b.1) - r - 1.0).max(0.0) as u32;
    let x1 = (a.0.max(b.0) + r + 2.0).clamp(0.0, w) as u32;
    let y1 = (a.1.max(b.1) + r + 2.0).clamp(0.0, h) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let mw = mask.width() as usize;
    let buf: &mut [u8] = mask;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
            let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
            let d = ((px - dx * t).powi(2) + (py - dy * t).powi(2)).sqrt();
            // one soft pixel at the rim
            let k = (r + 0.5 - d).clamp(0.0, 1.0);
            if k > 0.0 {
                let m = &mut buf[y as usize * mw + x as usize];
                let v = (*m as f32 + (value as f32 - *m as f32) * k).round() as u8;
                *m = if value == 0 { v.min(*m) } else { v.max(*m) };
            }
        }
    }
    Some((x0, y0, x1, y1))
}

/// Blur the cut edge slightly (Gaussian, 1.2 px).
pub fn soften(mask: &GrayImage) -> GrayImage {
    let s: f32 = 1.2;
    let k: Vec<f32> = (-4i32..=4).map(|i| (-(i * i) as f32 / (2.0 * s * s)).exp()).collect();
    let sum: f32 = k.iter().sum();
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    let src = mask.as_raw();
    let mut tmp = vec![0f32; w * h];
    use rayon::prelude::*;
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = k.iter().enumerate().map(|(i, k)| src[y * w + (x as i32 + i as i32 - 4).clamp(0, w as i32 - 1) as usize] as f32 * k).sum::<f32>() / sum;
        }
    });
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            *o = (k.iter().enumerate().map(|(i, k)| tmp[(y as i32 + i as i32 - 4).clamp(0, h as i32 - 1) as usize * w + x] * k).sum::<f32>() / sum).round() as u8;
        }
    });
    GrayImage::from_raw(mask.width(), mask.height(), out).expect("size")
}

/// Shave a pixel off the edge (removes a halo of background colour).
pub fn tighten(mask: &GrayImage) -> GrayImage {
    crate::ai::morph(mask, 1, false)
}

/// The box around everything that's still visible.
pub fn bounds(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in mask.enumerate_pixels() {
        if p[0] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > x0).then_some((x0, y0, x1, y1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn pic() -> RgbaImage {
        // white, with a red box holding a white hole
        RgbaImage::from_fn(60, 40, |x, y| {
            let boxed = (15..45).contains(&x) && (10..30).contains(&y);
            let hole = (25..35).contains(&x) && (16..24).contains(&y);
            Rgba(if boxed && !hole { [200, 20, 20, 255] } else { [250, 250, 250, 255] })
        })
    }

    #[test]
    fn wand_connected_and_everywhere() {
        let p = pic();
        let mut m = mask_of(&p);
        let n = wand(&p, &mut m, 0, 0, 20, true);
        assert_eq!(n, 60 * 40 - 30 * 20);
        assert_eq!(m.get_pixel(30, 20)[0], 255, "the hole isn't joined on");
        let mut m = mask_of(&p);
        assert_eq!(wand(&p, &mut m, 0, 0, 20, false), 60 * 40 - 30 * 20 + 80);
        let mut m = mask_of(&p);
        assert_eq!(from_edges(&p, &mut m, 20), 60 * 40 - 30 * 20);
        assert_eq!(bounds(&m), Some((15, 10, 45, 30)));
        assert_eq!(bounds(&tighten(&m)), Some((16, 11, 44, 29)));
        let s = soften(&m);
        let v = s.get_pixel(15, 20)[0];
        assert!(v > 100 && v < 200, "{v}");
    }

    #[test]
    fn brush_erases_and_restores() {
        let mut m = GrayImage::from_pixel(50, 50, image::Luma([255]));
        stroke(&mut m, (10.0, 25.0), (40.0, 25.0), 8.0, 0);
        assert_eq!(m.get_pixel(25, 25)[0], 0);
        assert_eq!(m.get_pixel(25, 35)[0], 255);
        stroke(&mut m, (25.0, 25.0), (25.0, 25.0), 6.0, 255);
        assert_eq!(m.get_pixel(25, 25)[0], 255);
        assert!(stroke(&mut m, (-90.0, -90.0), (-80.0, -90.0), 5.0, 0).is_none());
    }
}
