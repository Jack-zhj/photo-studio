use image::{imageops, RgbaImage};
use std::path::Path;

/// 读取图片并按 EXIF Orientation 摆正，统一转成 RGBA8。
pub fn load_oriented(path: &Path) -> Result<RgbaImage, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读取失败: {e}"))?;
    let dynimg = image::load_from_memory(&bytes).map_err(|e| format!("解码失败: {e}"))?;
    let mut rgba = dynimg.to_rgba8();
    let orientation = jpeg_orientation(&bytes).unwrap_or(1);
    rgba = apply_orientation(rgba, orientation);
    Ok(rgba)
}

/// 等比缩放到最长边不超过 max_dim（不放大）。
pub fn make_preview(img: &RgbaImage, max_dim: u32) -> (RgbaImage, f32) {
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);
    if longest <= max_dim {
        return (img.clone(), 1.0);
    }
    let scale = max_dim as f32 / longest as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let out = imageops::resize(img, nw, nh, imageops::FilterType::Triangle);
    (out, scale)
}

fn apply_orientation(img: RgbaImage, o: u16) -> RgbaImage {
    match o {
        2 => imageops::flip_horizontal(&img),
        3 => imageops::rotate180(&img),
        4 => imageops::flip_vertical(&img),
        5 => imageops::flip_horizontal(&imageops::rotate90(&img)),
        6 => imageops::rotate90(&img),
        7 => imageops::flip_vertical(&imageops::rotate90(&img)),
        8 => imageops::rotate270(&img),
        _ => img,
    }
}

/// 从 JPEG 字节流里读 EXIF Orientation（tag 0x0112）。
fn jpeg_orientation(buf: &[u8]) -> Option<u16> {
    if buf.len() < 4 || buf[0] != 0xFF || buf[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 4 <= buf.len() {
        if buf[i] != 0xFF {
            i += 1;
            continue;
        }
        let mut code = buf[i + 1];
        let mut j = i;
        while code == 0xFF {
            j += 1;
            if j + 1 >= buf.len() {
                return None;
            }
            code = buf[j + 1];
        }
        // 无长度字段的独立标记
        if (0xD0..=0xD9).contains(&code) || code == 0x01 {
            i = j + 2;
            continue;
        }
        if code == 0xDA {
            return None;
        }
        if j + 4 > buf.len() {
            return None;
        }
        let len = u16::from_be_bytes([buf[j + 2], buf[j + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let seg_start = j + 4;
        let seg_end = (j + 2 + len).min(buf.len());
        if code == 0xE1 && seg_end > seg_start + 6 && &buf[seg_start..seg_start + 6] == b"Exif\0\0" {
            if let Some(v) = tiff_orientation(&buf[seg_start + 6..seg_end]) {
                return Some(v);
            }
        }
        i = j + 2 + len;
    }
    None
}

fn tiff_orientation(t: &[u8]) -> Option<u16> {
    if t.len() < 8 {
        return None;
    }
    let little = match &t[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let rd16 = |o: usize| -> Option<u16> {
        t.get(o..o + 2).map(|s| {
            let a = [s[0], s[1]];
            if little {
                u16::from_le_bytes(a)
            } else {
                u16::from_be_bytes(a)
            }
        })
    };
    let rd32 = |o: usize| -> Option<u32> {
        t.get(o..o + 4).map(|s| {
            let a = [s[0], s[1], s[2], s[3]];
            if little {
                u32::from_le_bytes(a)
            } else {
                u32::from_be_bytes(a)
            }
        })
    };
    if rd16(2)? != 42 {
        return None;
    }
    let ifd = rd32(4)? as usize;
    let count = rd16(ifd)? as usize;
    for k in 0..count.min(512) {
        let e = ifd + 2 + k * 12;
        if e + 12 > t.len() {
            break;
        }
        if rd16(e)? == 0x0112 {
            return rd16(e + 8);
        }
    }
    None
}
