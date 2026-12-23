//! Photoshop files: the flattened picture that Photoshop stores in every PSD.

use image::RgbaImage;

struct R<'a>(&'a [u8], usize);

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let e = self.1.checked_add(n).filter(|e| *e <= self.0.len()).ok_or("This PSD file is damaged (it ends early).")?;
        let s = &self.0[self.1..e];
        self.1 = e;
        Ok(s)
    }
    fn u16(&mut self) -> Result<usize, String> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    }
    fn u32(&mut self) -> Result<usize, String> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }
}

pub fn read(b: &[u8]) -> Result<RgbaImage, String> {
    let mut r = R(b, 0);
    if r.take(4)? != b"8BPS" {
        return Err("This isn't a Photoshop file.".into());
    }
    let big = match r.u16()? {
        1 => false,
        2 => true,
        _ => return Err("This PSD version isn't supported.".into()),
    };
    r.take(6)?;
    let channels = r.u16()?;
    let (h, w) = (r.u32()?, r.u32()?);
    let depth = r.u16()?;
    let mode = r.u16()?;
    if w == 0 || h == 0 || w as u64 * h as u64 > crate::MAX_PIXELS || channels == 0 || channels > 56 {
        return Err(format!("This PSD is too big or damaged ({w} × {h})."));
    }
    if depth != 8 && depth != 16 {
        return Err(format!("{depth}-bit PSD files aren't supported - save it as 8 or 16 bits per channel."));
    }
    let n = r.u32()?;
    let palette = r.take(n)?.to_vec();
    let n = r.u32()?;
    r.take(n)?;
    // the layer section: a negative layer count means the first extra channel is the picture's transparency
    let n = if big { r.u32()?; r.u32()? } else { r.u32()? };
    let layers = r.take(n)?;
    let mut has_alpha = false;
    if layers.len() > 6 {
        let mut l = R(layers, 0);
        let m = if big { l.u32()?; l.u32()? } else { l.u32()? };
        if m >= 2 {
            has_alpha = (l.u16()? as u16 as i16) < 0;
        }
    }
    let comp = r.u16()?;
    let bps = depth / 8;
    let row = w * bps;
    let colour = match mode { 3 => 3, 1 | 8 | 2 => 1, 4 => 4, 9 => 3, _ => return Err("This PSD's colour mode isn't supported - convert it to RGB in Photoshop.".into()) };
    if channels < colour {
        return Err("This PSD file is damaged (channels).".into());
    }
    let want = (colour + has_alpha as usize).min(channels);
    let mut planes: Vec<Vec<u8>> = Vec::with_capacity(want);
    match comp {
        0 => {
            for _ in 0..want {
                let p = r.take(row * h)?;
                planes.push(p.chunks_exact(bps).map(|c| c[0]).collect());
            }
        }
        1 => {
            let mut lens = Vec::with_capacity(channels * h);
            for _ in 0..channels * h {
                lens.push(if big { r.u32()? } else { r.u16()? });
            }
            for c in 0..want {
                let mut plane = Vec::with_capacity(w * h);
                for y in 0..h {
                    let src = r.take(lens[c * h + y])?;
                    let mut out = Vec::with_capacity(row);
                    let mut i = 0;
                    while i < src.len() && out.len() < row {
                        let k = src[i] as i8 as i32;
                        i += 1;
                        if k >= 0 {
                            let e = (i + k as usize + 1).min(src.len());
                            out.extend_from_slice(&src[i..e]);
                            i = e;
                        } else if k > -128 {
                            let v = *src.get(i).unwrap_or(&0);
                            i += 1;
                            out.extend(std::iter::repeat_n(v, (1 - k) as usize));
                        }
                    }
                    out.resize(row, 0);
                    plane.extend(out.chunks_exact(bps).map(|c| c[0]));
                }
                planes.push(plane);
            }
        }
        _ => return Err("This PSD uses a compression that isn't supported - re-save it in Photoshop.".into()),
    }
    let alpha = (planes.len() > colour).then(|| planes[colour].clone());
    let mut img = RgbaImage::new(w as u32, h as u32);
    for (i, px) in img.pixels_mut().enumerate() {
        let a = alpha.as_ref().map_or(255, |p| p[i]);
        let v = |c: usize| planes[c][i];
        let rgb = match mode {
            3 => [v(0), v(1), v(2)],
            1 | 8 => [v(0); 3],
            2 => {
                let k = v(0) as usize;
                [0, 256, 512].map(|o| palette.get(o + k).copied().unwrap_or(0))
            }
            4 => {
                // stored inverted: 255 = no ink
                let k = v(3) as u32;
                [0, 1, 2].map(|c| (v(c) as u32 * k / 255) as u8)
            }
            _ => lab(v(0), v(1), v(2)),
        };
        // Photoshop blends see-through areas onto white
        let un = |c: u8| if a == 0 || a == 255 { c } else { ((c as i32 - 255) * 255 / a as i32 + 255).clamp(0, 255) as u8 };
        px.0 = [un(rgb[0]), un(rgb[1]), un(rgb[2]), a];
    }
    Ok(img)
}

fn lab(l: u8, a: u8, b: u8) -> [u8; 3] {
    let (l, a, b) = (l as f32 / 255.0 * 100.0, a as f32 - 128.0, b as f32 - 128.0);
    let fy = (l + 16.0) / 116.0;
    let g = |t: f32| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f32 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    let (x, y, z) = (0.9642 * g(fy + a / 500.0), g(fy), 0.8249 * g(fy - b / 200.0));
    let m = [3.1339 * x - 1.6169 * y - 0.4906 * z, -0.9788 * x + 1.9161 * y + 0.0335 * z, 0.0719 * x - 0.2290 * y + 1.4052 * z];
    m.map(|v: f32| {
        let v = v.clamp(0.0, 1.0);
        ((if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_raw_and_packed() {
        for comp in [0u16, 1] {
            let (w, h) = (5u32, 3u32);
            let mut b = b"8BPS".to_vec();
            b.extend(1u16.to_be_bytes());
            b.extend([0; 6]);
            b.extend(3u16.to_be_bytes());
            b.extend(h.to_be_bytes());
            b.extend(w.to_be_bytes());
            b.extend(8u16.to_be_bytes());
            b.extend(3u16.to_be_bytes());
            b.extend([0; 12]);
            b.extend(comp.to_be_bytes());
            if comp == 1 {
                for _ in 0..9 { b.extend(2u16.to_be_bytes()); }
                for v in [10u8, 20, 30] { for _ in 0..3 { b.extend([(-4i8) as u8, v]); } }
            } else {
                for v in [10u8, 20, 30] { b.extend([v; 15]); }
            }
            let img = super::read(&b).unwrap();
            assert_eq!(img.dimensions(), (5, 3));
            assert_eq!(img.get_pixel(4, 2).0, [10, 20, 30, 255]);
            for cut in [10, 30, b.len() - 3] { assert!(super::read(&b[..cut]).is_err()); }
        }
    }
}
