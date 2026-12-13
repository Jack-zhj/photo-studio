use crate::imaging::{Adjust, Matte};
use image::{imageops, GrayImage, Luma, RgbaImage};
use rayon::prelude::*;

/// 几何变换：旋转 + 翻转（先旋转后翻转，与 UI 直觉一致）。
pub fn geometry(img: &RgbaImage, a: &Adjust) -> RgbaImage {
    let mut out = img.clone();
    let rot = ((a.rotate % 360) + 360) % 360;
    out = match rot {
        90 => imageops::rotate90(&out),
        180 => imageops::rotate180(&out),
        270 => imageops::rotate270(&out),
        _ => out,
    };
    if a.flip_h {
        out = imageops::flip_horizontal(&out);
    }
    if a.flip_v {
        out = imageops::flip_vertical(&out);
    }
    out
}

/// 对蒙版施加同一套几何变换，保证与图像尺寸严格一致。
pub fn geometry_matte(m: &Matte, a: &Adjust) -> Matte {
    let mut g: GrayImage = GrayImage::from_raw(m.w, m.h, m.alpha.clone()).unwrap_or_else(|| {
        GrayImage::from_pixel(m.w.max(1), m.h.max(1), Luma([0]))
    });
    let rot = ((a.rotate % 360) + 360) % 360;
    g = match rot {
        90 => imageops::rotate90(&g),
        180 => imageops::rotate180(&g),
        270 => imageops::rotate270(&g),
        _ => g,
    };
    if a.flip_h {
        g = imageops::flip_horizontal(&g);
    }
    if a.flip_v {
        g = imageops::flip_vertical(&g);
    }
    Matte {
        w: g.width(),
        h: g.height(),
        alpha: g.into_raw(),
        bg: m.bg,
    }
}

/// 影调曲线 LUT：曝光 + 对比度（S 曲线）。
pub fn tone_lut(a: &Adjust) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let gain = 2f32.powf(a.exposure.clamp(-3.0, 3.0));
    let c = (a.contrast / 100.0).clamp(-1.0, 1.0);
    for (i, slot) in lut.iter_mut().enumerate() {
        let mut x = ((i as f32 / 255.0) * gain).clamp(0.0, 1.0);
        if c > 0.0 {
            let s = x * x * (3.0 - 2.0 * x);
            x += (s - x) * c;
        } else {
            x += (0.5 - x) * (-c) * 0.55;
        }
        *slot = (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    lut
}

/// 一次遍历完成：影调曲线、白平衡、高光/阴影、饱和度/自然饱和度。
pub fn tone_and_color(img: &mut RgbaImage, a: &Adjust) {
    let w = img.width() as usize;
    if w == 0 {
        return;
    }
    let lut = tone_lut(a);
    let temp = (a.temperature / 100.0).clamp(-1.0, 1.0);
    let tint = (a.tint / 100.0).clamp(-1.0, 1.0);
    let r_gain = 1.0 + temp * 0.22;
    let b_gain = 1.0 - temp * 0.22;
    let g_gain = 1.0 - tint * 0.12;
    let sat = (a.saturation / 100.0).clamp(-1.0, 1.0);
    let vib = (a.vibrance / 100.0).clamp(-1.0, 1.0);
    let sh = (a.shadows / 100.0).clamp(-1.0, 1.0);
    let hl = (a.highlights / 100.0).clamp(-1.0, 1.0);

    let buf: &mut [u8] = &mut *img;
    buf.par_chunks_mut(w * 4).for_each(|row| {
        for px in row.chunks_mut(4) {
            let mut r = lut[px[0] as usize] as f32;
            let mut g = lut[px[1] as usize] as f32;
            let mut b = lut[px[2] as usize] as f32;
            r *= r_gain;
            g *= g_gain;
            b *= b_gain;

            let l = 0.299 * r + 0.587 * g + 0.114 * b;
            let ln = (l / 255.0).clamp(0.0, 1.0);
            let shadow_w = (1.0 - ln) * (1.0 - ln);
            let high_w = ln * ln;
            let gain = 1.0 + sh * 0.55 * shadow_w - hl * 0.45 * high_w;
            r *= gain;
            g *= gain;
            b *= gain;

            let l2 = 0.299 * r + 0.587 * g + 0.114 * b;
            let mut s = 1.0 + sat;
            if vib.abs() > 1e-4 {
                let mx = r.max(g).max(b);
                let mn = r.min(g).min(b);
                let cur = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
                s += vib * (1.0 - cur) * 0.9;
            }
            s = s.max(0.0);
            r = l2 + (r - l2) * s;
            g = l2 + (g - l2) * s;
            b = l2 + (b - l2) * s;

            px[0] = r.clamp(0.0, 255.0) as u8;
            px[1] = g.clamp(0.0, 255.0) as u8;
            px[2] = b.clamp(0.0, 255.0) as u8;
        }
    });
}

// --- 积分图与盒式均值（导引滤波的基础） ---

fn integral(src: &[f32], w: usize, h: usize) -> Vec<f64> {
    let w1 = w + 1;
    let mut it = vec![0f64; w1 * (h + 1)];
    for y in 0..h {
        let mut rowsum = 0f64;
        for x in 0..w {
            rowsum += src[y * w + x] as f64;
            it[(y + 1) * w1 + (x + 1)] = it[y * w1 + (x + 1)] + rowsum;
        }
    }
    it
}

fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let it = integral(src, w, h);
    let w1 = w + 1;
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r + 1).min(h);
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r + 1).min(w);
            let a = it[y0 * w1 + x0];
            let b = it[y0 * w1 + x1];
            let c = it[y1 * w1 + x0];
            let d = it[y1 * w1 + x1];
            let area = ((y1 - y0) * (x1 - x0)).max(1) as f64;
            out[y * w + x] = ((d - b - c + a) / area) as f32;
        }
    }
    out
}

/// 导引滤波磨皮：保边平滑，比双边滤波快一个数量级。
/// 存在蒙版时只对主体（前景）生效，背景不会被糊掉。
pub fn smooth(img: &mut RgbaImage, amount: f32, matte: Option<&Matte>) {
    let strength = (amount / 100.0).clamp(0.0, 1.0);
    if strength <= 0.001 {
        return;
    }
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w < 8 || h < 8 {
        return;
    }
    let n = w * h;

    let mut ch: [Vec<f32>; 3] = [vec![0f32; n], vec![0f32; n], vec![0f32; n]];
    let mut luma = vec![0f32; n];
    {
        let raw: &[u8] = img.as_raw();
        for i in 0..n {
            let b = i * 4;
            let r = raw[b] as f32 / 255.0;
            let g = raw[b + 1] as f32 / 255.0;
            let bl = raw[b + 2] as f32 / 255.0;
            ch[0][i] = r;
            ch[1][i] = g;
            ch[2][i] = bl;
            luma[i] = 0.299 * r + 0.587 * g + 0.114 * bl;
        }
    }

    let radius = 8usize;
    let mean_i = box_mean(&luma, w, h, radius);
    let mut sq = vec![0f32; n];
    for i in 0..n {
        sq[i] = luma[i] * luma[i];
    }
    let corr_i = box_mean(&sq, w, h, radius);
    let mut var_i = vec![0f32; n];
    for i in 0..n {
        var_i[i] = (corr_i[i] - mean_i[i] * mean_i[i]).max(0.0);
    }
    // eps 越大越保边（越不平滑细节）
    let eps = 0.0004 + 0.0040 * (1.0 - strength);

    let mut out: [Vec<f32>; 3] = [vec![0f32; n], vec![0f32; n], vec![0f32; n]];
    for c in 0..3 {
        let mean_p = box_mean(&ch[c], w, h, radius);
        let mut ip = vec![0f32; n];
        for i in 0..n {
            ip[i] = luma[i] * ch[c][i];
        }
        let corr_ip = box_mean(&ip, w, h, radius);
        let mut ak = vec![0f32; n];
        let mut bk = vec![0f32; n];
        for i in 0..n {
            let cov = corr_ip[i] - mean_i[i] * mean_p[i];
            let a = cov / (var_i[i] + eps);
            ak[i] = a;
            bk[i] = mean_p[i] - a * mean_i[i];
        }
        let ma = box_mean(&ak, w, h, radius);
        let mb = box_mean(&bk, w, h, radius);
        for i in 0..n {
            out[c][i] = ma[i] * luma[i] + mb[i];
        }
    }

    let matte_ok = matte
        .map(|m| m.w as usize == w && m.h as usize == h)
        .unwrap_or(false);

    let buf: &mut [u8] = &mut *img;
    buf.par_chunks_mut(w * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.chunks_mut(4).enumerate() {
                let i = y * w + x;
                let mut k = strength;
                if let (true, Some(m)) = (matte_ok, matte) {
                    let ka = m.alpha[i] as f32 / 255.0;
                    k *= ka.sqrt();
                }
                if k <= 0.001 {
                    continue;
                }
                for c in 0..3 {
                    let orig = ch[c][i];
                    let v = orig + (out[c][i] - orig) * k;
                    px[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            }
        });
}

/// 5 抽头高斯（[1,4,6,4,1]/16）可分离卷积，原地。
pub(crate) fn gauss5(img: &mut RgbaImage) {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w < 5 || h < 5 {
        return;
    }
    let src = img.as_raw().clone();
    let k = [1f32, 4.0, 6.0, 4.0, 1.0];
    let mut tmp = vec![0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                let mut s = 0f32;
                for (i, kw) in k.iter().enumerate() {
                    let xi = (x as isize + i as isize - 2).clamp(0, w as isize - 1) as usize;
                    s += src[(y * w + xi) * 4 + c] as f32 * kw;
                }
                tmp[(y * w + x) * 3 + c] = s / 16.0;
            }
        }
    }
    let dst: &mut [u8] = &mut *img;
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                let mut s = 0f32;
                for (i, kw) in k.iter().enumerate() {
                    let yi = (y as isize + i as isize - 2).clamp(0, h as isize - 1) as usize;
                    s += tmp[(yi * w + x) * 3 + c] * kw;
                }
                dst[(y * w + x) * 4 + c] = (s / 16.0).clamp(0.0, 255.0).round() as u8;
            }
        }
    }
}

/// USM 锐化。
pub fn sharpen(img: &mut RgbaImage, amount: f32) {
    let k = (amount / 100.0).clamp(0.0, 1.0);
    if k <= 0.001 {
        return;
    }
    let mut blurred = img.clone();
    gauss5(&mut blurred);
    let w = img.width() as usize;
    let gain = k * 1.7;
    let buf: &mut [u8] = &mut *img;
    let blur_raw = blurred.as_raw();
    buf.par_chunks_mut(w * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.chunks_mut(4).enumerate() {
                let bi = (y * w + x) * 4;
                for c in 0..3 {
                    let o = px[c] as f32;
                    let d = o - blur_raw[bi + c] as f32;
                    px[c] = (o + d * gain).clamp(0.0, 255.0) as u8;
                }
            }
        });
}

/// 暗角：负值压暗四角，正值提亮四角。
pub fn vignette(img: &mut RgbaImage, amount: f32) {
    let k = (amount / 100.0).clamp(-1.0, 1.0);
    if k.abs() < 0.005 {
        return;
    }
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w == 0 || h == 0 {
        return;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let maxd = (cx * cx + cy * cy).sqrt().max(1.0);
    let buf: &mut [u8] = &mut *img;
    buf.par_chunks_mut(w * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let dy = y as f32 - cy;
            for (x, px) in row.chunks_mut(4).enumerate() {
                let dx = x as f32 - cx;
                let d = (dx * dx + dy * dy).sqrt() / maxd;
                let f = 1.0 + k * d * d * 0.92;
                if (f - 1.0).abs() < 1e-4 {
                    continue;
                }
                for c in 0..3 {
                    px[c] = (px[c] as f32 * f).clamp(0.0, 255.0) as u8;
                }
            }
        });
}

/// 完整调色流程（不含换背景）。
pub fn process(base: &RgbaImage, a: &Adjust, matte: Option<&Matte>) -> RgbaImage {
    let mut img = geometry(base, a);
    tone_and_color(&mut img, a);
    smooth(&mut img, a.smooth, matte);
    sharpen(&mut img, a.sharpen);
    vignette(&mut img, a.vignette);
    img
}
