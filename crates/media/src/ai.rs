//! The picture work around the AI cut-out models: getting a picture ready for a model and turning its answer
//! back into a clean, edge-snapped mask.

use image::{GrayImage, Luma, RgbaImage};

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
pub const U2NET: u32 = 320;

fn rgb_resized(img: &RgbaImage, w: u32, h: u32) -> image::RgbImage {
    let flat = crate::flatten(img, [255, 255, 255]);
    image::imageops::resize(&flat, w, h, image::imageops::FilterType::Triangle)
}

/// NCHW, normalised like ImageNet, `w`×`h`.
fn normalised(img: &image::RgbImage) -> Vec<f32> {
    let (w, h) = img.dimensions();
    let n = (w * h) as usize;
    let mut x = vec![0f32; 3 * n];
    for (i, p) in img.pixels().enumerate() {
        for c in 0..3 {
            x[c * n + i] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    x
}

// ------------------------------------------------------------------------------------------- Background Remover
/// U²-Net's input: 1×3×320×320.
pub fn u2net_input(img: &RgbaImage) -> Vec<f32> {
    normalised(&rgb_resized(img, U2NET, U2NET))
}

/// U²-Net's answer (320×320, any range) as a mask at the picture's size: 255 = subject.
pub fn u2net_mask(pred: &[f32], w: u32, h: u32) -> GrayImage {
    let n = (U2NET * U2NET) as usize;
    let p = &pred[..n.min(pred.len())];
    let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let spread = if hi - lo > 1e-6 { hi - lo } else { 1.0 };
    let small = GrayImage::from_fn(U2NET, U2NET, |x, y| {
        let v = p.get((y * U2NET + x) as usize).copied().unwrap_or(0.0);
        Luma([(((v - lo) / spread) * 255.0).clamp(0.0, 255.0) as u8])
    });
    image::imageops::resize(&small, w, h, image::imageops::FilterType::Triangle)
}

/// How a cut-out model wants its picture: square side, and the per-channel mean and spread to normalise by.
#[derive(Clone, Copy)]
pub struct SegSpec {
    pub size: u32,
    pub mean: [f32; 3],
    pub std: [f32; 3],
}

/// U²-Net family (u2netp, u2net, human seg, silueta).
pub const SEG_U2NET: SegSpec = SegSpec { size: U2NET, mean: MEAN, std: STD };
/// IS-Net (DIS): 1024², finer edges.
pub const SEG_ISNET: SegSpec = SegSpec { size: 1024, mean: [0.5; 3], std: [1.0; 3] };

/// A cut-out model's input: 1×3×size×size.
pub fn seg_input(img: &RgbaImage, s: SegSpec) -> Vec<f32> {
    let small = rgb_resized(img, s.size, s.size);
    let n = (s.size * s.size) as usize;
    let mut x = vec![0f32; 3 * n];
    for (i, p) in small.pixels().enumerate() {
        for c in 0..3 {
            x[c * n + i] = (p[c] as f32 / 255.0 - s.mean[c]) / s.std[c];
        }
    }
    x
}

/// The model's answer as 0..1 at its own size. For video the values are used as they are (not stretched per
/// frame, which makes edges pump in and out).
pub fn seg_prob(pred: &[f32], s: SegSpec, stretch: bool) -> Vec<f32> {
    let n = (s.size * s.size) as usize;
    let p = &pred[..n.min(pred.len())];
    if stretch {
        let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let spread = if hi - lo > 1e-6 { hi - lo } else { 1.0 };
        return p.iter().map(|v| ((v - lo) / spread).clamp(0.0, 1.0)).collect();
    }
    p.iter().map(|v| v.clamp(0.0, 1.0)).collect()
}

/// Box mean of radius r (running sums; edges use what's inside the picture).
fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; w * h];
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut acc = 0f32;
        for v in row.iter().take(r.min(w)) {
            acc += v;
        }
        for x in 0..w {
            if x + r < w {
                acc += row[x + r];
            }
            if x > r {
                acc -= row[x - r - 1];
            }
            let n = (x + r).min(w - 1) - x.saturating_sub(r) + 1;
            tmp[y * w + x] = acc / n as f32;
        }
    }
    let mut out = vec![0f32; w * h];
    for x in 0..w {
        let mut acc = 0f32;
        for y in 0..r.min(h) {
            acc += tmp[y * w + x];
        }
        for y in 0..h {
            if y + r < h {
                acc += tmp[(y + r) * w + x];
            }
            if y > r {
                acc -= tmp[(y - r - 1) * w + x];
            }
            let n = (y + r).min(h - 1) - y.saturating_sub(r) + 1;
            out[y * w + x] = acc / n as f32;
        }
    }
    out
}

/// The cut-out mask at full size from the model's small answer, with its edge snapped to the picture's real
/// edges (a guided filter: hair, fingers and outlines follow the photo instead of a blurry upscale).
pub fn seg_refine(img: &RgbaImage, prob: &[f32], s: SegSpec) -> GrayImage {
    let (w, h) = img.dimensions();
    let (wu, hu) = (w as usize, h as usize);
    let n = s.size as usize;
    // bilinear upscale of the answer
    let mut p = vec![0f32; wu * hu];
    for y in 0..hu {
        let fy = ((y as f32 + 0.5) * n as f32 / hu as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let (y0, ay) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(n - 1);
        for x in 0..wu {
            let fx = ((x as f32 + 0.5) * n as f32 / wu as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            let (x0, ax) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(n - 1);
            let g = |xx: usize, yy: usize| prob[yy * n + xx];
            p[y * wu + x] = (g(x0, y0) * (1.0 - ax) + g(x1, y0) * ax) * (1.0 - ay) + (g(x0, y1) * (1.0 - ax) + g(x1, y1) * ax) * ay;
        }
    }
    // how much the answer changes nearby (at the model's size, then scaled up like the answer)
    let mut range = vec![0f32; n * n];
    let rr = 2usize;
    for y in 0..n {
        for x in 0..n {
            let (mut lo, mut hi) = (1f32, 0f32);
            for yy in y.saturating_sub(rr)..=(y + rr).min(n - 1) {
                for xx in x.saturating_sub(rr)..=(x + rr).min(n - 1) {
                    let v = prob[yy * n + xx];
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            range[y * n + x] = hi - lo;
        }
    }
    let mut band = vec![0f32; wu * hu];
    for y in 0..hu {
        let fy = ((y as f32 + 0.5) * n as f32 / hu as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let (y0, ay) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(n - 1);
        for x in 0..wu {
            let fx = ((x as f32 + 0.5) * n as f32 / wu as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            let (x0, ax) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(n - 1);
            let g = |xx: usize, yy: usize| range[yy * n + xx];
            band[y * wu + x] = (g(x0, y0) * (1.0 - ax) + g(x1, y0) * ax) * (1.0 - ay) + (g(x0, y1) * (1.0 - ax) + g(x1, y1) * ax) * ay;
        }
    }
    let i: Vec<f32> = img.pixels().map(|q| (q[0] as f32 * 0.299 + q[1] as f32 * 0.587 + q[2] as f32 * 0.114) / 255.0).collect();
    // the radius follows how coarse the model's answer is next to the picture
    let r = ((w.max(h) as f32 / n as f32) * 1.5).round().clamp(2.0, 16.0) as usize;
    // a gentle filter: only real edges of the photo pull the outline, not texture inside the subject
    let eps = 0.01f32;
    let ip: Vec<f32> = i.iter().zip(&p).map(|(a, b)| a * b).collect();
    let ii: Vec<f32> = i.iter().map(|a| a * a).collect();
    let (mi, mp, mip, mii) = (box_mean(&i, wu, hu, r), box_mean(&p, wu, hu, r), box_mean(&ip, wu, hu, r), box_mean(&ii, wu, hu, r));
    let mut a = vec![0f32; wu * hu];
    let mut b = vec![0f32; wu * hu];
    for k in 0..wu * hu {
        let var = mii[k] - mi[k] * mi[k];
        let cov = mip[k] - mi[k] * mp[k];
        a[k] = cov / (var + eps);
        b[k] = mp[k] - a[k] * mi[k];
    }
    let (ma, mb) = (box_mean(&a, wu, hu, r), box_mean(&b, wu, hu, r));
    GrayImage::from_fn(w, h, |x, y| {
        let k = y as usize * wu + x as usize;
        let q = (ma[k] * i[k] + mb[k]).clamp(0.0, 1.0);
        // only a strip along the outline (where the answer flips between subject and background) is refined:
        // texture inside the subject never leaks into the mask
        let sure = 1.0 - ((band[k] - 0.35) / 0.3).clamp(0.0, 1.0);
        Luma([((q * (1.0 - sure) + p[k] * sure).clamp(0.0, 1.0) * 255.0).round() as u8])
    })
}

/// The cut-out: the picture with the mask as its alpha. `hardness` 0..100 makes soft edges crisper (50 = as
/// the model gave it); `shrink` (pixels, may be negative) pulls the edge in to drop background halos.
pub fn cutout(img: &RgbaImage, mask: &GrayImage, hardness: f32, shrink: i32) -> RgbaImage {
    let mut m = mask.clone();
    if shrink != 0 {
        m = morph(&m, shrink.unsigned_abs(), shrink < 0);
    }
    let k = ((hardness.clamp(0.0, 100.0) - 50.0) / 50.0 * 4.0).exp2(); // 1/16..16
    let mut out = img.clone();
    for (p, a) in out.pixels_mut().zip(m.pixels()) {
        let t = a[0] as f32 / 255.0;
        let t = ((t - 0.5) * k + 0.5).clamp(0.0, 1.0);
        p[3] = (p[3] as f32 * t).round() as u8;
    }
    out
}

/// Grow (`grow` = true) or shrink a mask by r pixels (square).
pub fn morph(m: &GrayImage, r: u32, grow: bool) -> GrayImage {
    if r == 0 {
        return m.clone();
    }
    let (w, h) = m.dimensions();
    let pick = |a: u8, b: u8| if grow { a.max(b) } else { a.min(b) };
    let mut tmp = m.clone();
    for y in 0..h {
        for x in 0..w {
            let mut v = m.get_pixel(x, y)[0];
            for xx in x.saturating_sub(r)..=(x + r).min(w - 1) {
                v = pick(v, m.get_pixel(xx, y)[0]);
            }
            tmp.put_pixel(x, y, Luma([v]));
        }
    }
    let mut out = tmp.clone();
    for y in 0..h {
        for x in 0..w {
            let mut v = tmp.get_pixel(x, y)[0];
            for yy in y.saturating_sub(r)..=(y + r).min(h - 1) {
                v = pick(v, tmp.get_pixel(x, yy)[0]);
            }
            out.put_pixel(x, y, Luma([v]));
        }
    }
    out
}
