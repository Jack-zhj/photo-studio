use crate::imaging::{decode, layout, matte, onnx_host, Adjust, Bg, LayoutSpec, MatteOpts, Stroke};
use crate::state::{lock, AppState, Doc, PoolItem};
use base64::Engine;
use image::{ImageEncoder, RgbaImage};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::State;

const PREVIEW_MAX: u32 = 1500;
const LAYOUT_PREVIEW_MAX: u32 = 1200;

#[derive(Serialize, Clone)]
pub struct OpenedImage {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
}

#[derive(Serialize, Clone)]
pub struct PoolItemInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub data_url: String,
}

#[derive(Serialize, Clone)]
pub struct Caps {
    pub onnx: bool,
    pub preview_max: u32,
}

#[tauri::command]
pub fn capabilities() -> Caps {
    Caps {
        onnx: onnx_host::available(),
        preview_max: PREVIEW_MAX,
    }
}

// ---------------------------------------------------------------------------
// 编码与保存
// ---------------------------------------------------------------------------

fn data_url(img: &RgbaImage) -> String {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return String::new();
    }
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    {
        let src = &img[..];
        let dst = &mut rgb[..];
        for i in 0..(w * h) as usize {
            let o = i * 4;
            let a = src[o + 3] as f32 / 255.0;
            if a >= 0.999 {
                dst[i * 3] = src[o];
                dst[i * 3 + 1] = src[o + 1];
                dst[i * 3 + 2] = src[o + 2];
            } else {
                // 透明区域铺棋盘格，预览里才看得出是透明
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                let c = if ((x / 16 + y / 16) % 2) == 0 { 240u8 } else { 206u8 };
                for k in 0..3 {
                    dst[i * 3 + k] =
                        (src[o + k] as f32 * a + c as f32 * (1.0 - a)).round() as u8;
                }
            }
        }
    }
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 88);
    if enc
        .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .is_err()
    {
        return String::new();
    }
    format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&buf)
    )
}

fn save_rgba(img: &RgbaImage, path: &Path, fmt: &str, quality: u8) -> Result<(), String> {
    if fmt == "jpeg" || fmt == "jpg" {
        let (w, h) = img.dimensions();
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        let src = &img[..];
        for i in 0..(w * h) as usize {
            let o = i * 4;
            let a = src[o + 3] as f32 / 255.0;
            for k in 0..3 {
                rgb[i * 3 + k] = (src[o + k] as f32 * a + 255.0 * (1.0 - a)).round() as u8;
            }
        }
        let mut buf = Vec::new();
        let mut enc =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(40, 100));
        enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        std::fs::write(path, buf).map_err(|e| e.to_string())
    } else {
        let mut buf = Vec::new();
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(
                &img[..],
                img.width(),
                img.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())?;
        std::fs::write(path, buf).map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

fn render_preview(state: &AppState, id: &str) -> Result<String, String> {
    let docs = lock(&state.docs);
    let d = docs.get(id).ok_or_else(|| "文档不存在".to_string())?;
    let mut cache = lock(&state.bg_cache);
    let out = crate::imaging::render(&d.preview, &d.adjust, d.matte.as_ref(), &d.bg, &mut cache);
    Ok(data_url(&out))
}

#[tauri::command]
pub fn open_photo(state: State<AppState>) -> Result<Option<OpenedImage>, String> {
    let picked = rfd::FileDialog::new()
        .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"])
        .pick_file();
    let path = match picked {
        Some(p) => p,
        None => return Ok(None),
    };
    let original = decode::load_oriented(&path)?;
    let (preview, scale) = decode::make_preview(&original, PREVIEW_MAX);
    let id = state.next_id("d");
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let info = OpenedImage {
        id: id.clone(),
        name: name.clone(),
        width: original.width(),
        height: original.height(),
        data_url: data_url(&preview),
    };
    lock(&state.docs).insert(
        id,
        Doc {
            name,
            path,
            original,
            preview,
            preview_scale: scale,
            adjust: Adjust::default(),
            matte: None,
            bg: Bg::Keep,
        },
    );
    Ok(Some(info))
}

#[tauri::command]
pub fn render(state: State<AppState>, id: String) -> Result<String, String> {
    render_preview(&state, &id)
}

/// 一次提交修图参数 + 背景方案，避免两次往返。
#[tauri::command]
pub fn apply(state: State<AppState>, id: String, adjust: Adjust, bg: Bg) -> Result<String, String> {
    {
        let mut docs = lock(&state.docs);
        let d = docs.get_mut(&id).ok_or_else(|| "文档不存在".to_string())?;
        d.adjust = adjust;
        d.bg = bg;
    }
    render_preview(&state, &id)
}

#[tauri::command]
pub fn auto_matte(state: State<AppState>, id: String, opts: MatteOpts) -> Result<String, String> {
    {
        let mut docs = lock(&state.docs);
        let d = docs.get_mut(&id).ok_or_else(|| "文档不存在".to_string())?;
        // 优先走 ONNX 模型；不可用或失败时回落到内置洪泛算法
        let matte = match onnx_host::run(&d.preview[..], d.preview.width(), d.preview.height()) {
            Some(alpha) => crate::imaging::Matte {
                w: d.preview.width(),
                h: d.preview.height(),
                bg: estimate_bg(&d.preview),
                alpha,
            },
            None => matte::auto(&d.preview, &opts),
        };
        d.matte = Some(matte);
    }
    render_preview(&state, &id)
}

fn estimate_bg(img: &RgbaImage) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let mut s = [0f64; 3];
    let mut n = 0f64;
    for y in 0..h {
        for x in 0..w {
            if x < 2 || y < 2 || x + 2 >= w || y + 2 >= h {
                let p = img.get_pixel(x, y);
                s[0] += p[0] as f64;
                s[1] += p[1] as f64;
                s[2] += p[2] as f64;
                n += 1.0;
            }
        }
    }
    if n <= 0.0 {
        return [255, 255, 255];
    }
    [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8]
}

#[tauri::command]
pub fn reset_matte(state: State<AppState>, id: String) -> Result<String, String> {
    {
        let mut docs = lock(&state.docs);
        let d = docs.get_mut(&id).ok_or_else(|| "文档不存在".to_string())?;
        d.matte = None;
    }
    render_preview(&state, &id)
}

/// 画笔坐标是「显示坐标」（已旋转/翻转），这里反解回原图坐标。
fn inverse_geom(
    x: f32,
    y: f32,
    rot: i32,
    fh: bool,
    fv: bool,
    raw_w: u32,
    raw_h: u32,
) -> (f32, f32) {
    let r = ((rot % 360) + 360) % 360;
    let (tw, th) = if r == 90 || r == 270 {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    let mut tx = x;
    let mut ty = y;
    if fv {
        ty = th as f32 - ty;
    }
    if fh {
        tx = tw as f32 - tx;
    }
    match r {
        90 => (ty, raw_h as f32 - tx),
        180 => (raw_w as f32 - tx, raw_h as f32 - ty),
        270 => (raw_w as f32 - ty, tx),
        _ => (tx, ty),
    }
}

#[tauri::command]
pub fn brush(state: State<AppState>, id: String, stroke: Stroke) -> Result<String, String> {
    {
        let mut docs = lock(&state.docs);
        let d = docs.get_mut(&id).ok_or_else(|| "文档不存在".to_string())?;
        let (rw, rh) = (d.preview.width(), d.preview.height());
        let a = d.adjust.clone();
        let (nx, ny) = inverse_geom(stroke.x, stroke.y, a.rotate, a.flip_h, a.flip_v, rw, rh);
        let s = Stroke {
            x: nx,
            y: ny,
            r: stroke.r,
            mode: stroke.mode,
            hardness: stroke.hardness,
        };
        if d.matte.is_none() {
            d.matte = Some(crate::imaging::Matte {
                w: rw,
                h: rh,
                bg: estimate_bg(&d.preview),
                alpha: vec![255u8; (rw * rh) as usize],
            });
        }
        if let Some(m) = d.matte.as_mut() {
            matte::stroke(m, &s);
        }
    }
    render_preview(&state, &id)
}

#[tauri::command]
pub fn pick_background_image() -> Result<Option<String>, String> {
    Ok(rfd::FileDialog::new()
        .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"])
        .pick_file()
        .map(|p| p.to_string_lossy().to_string()))
}

// ---------------------------------------------------------------------------
// 照片池（编排放多张图）
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn pick_pool(state: State<AppState>) -> Result<Vec<PoolItemInfo>, String> {
    let picked = rfd::FileDialog::new()
        .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"])
        .pick_files();
    let paths = match picked {
        Some(p) => p,
        None => return Ok(Vec::new()),
    };
    let mut added = Vec::new();
    let mut pool = lock(&state.pool);
    for path in paths {
        let Ok(img) = decode::load_oriented(&path) else {
            continue;
        };
        let (small, _) = decode::make_preview(&img, LAYOUT_PREVIEW_MAX);
        let id = state.next_id("p");
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        added.push(PoolItemInfo {
            id: id.clone(),
            name: name.clone(),
            width: img.width(),
            height: img.height(),
            data_url: data_url(&small),
        });
        pool.push(PoolItem {
            id,
            name,
            img,
        });
    }
    Ok(added)
}

#[tauri::command]
pub fn clear_pool(state: State<AppState>) -> Result<(), String> {
    lock(&state.pool).clear();
    Ok(())
}

// ---------------------------------------------------------------------------
// 编排
// ---------------------------------------------------------------------------

fn pool_map(state: &AppState) -> HashMap<String, RgbaImage> {
    let pool = lock(&state.pool);
    pool.iter()
        .map(|p| (p.id.clone(), p.img.clone()))
        .collect::<HashMap<String, RgbaImage>>()
}

#[tauri::command]
pub fn render_layout(state: State<AppState>, spec: LayoutSpec) -> Result<String, String> {
    let map = pool_map(&state);
    let full = layout::render(&spec, &map);
    let (small, _) = decode::make_preview(&full, LAYOUT_PREVIEW_MAX);
    Ok(data_url(&small))
}

#[tauri::command]
pub fn export_photo(
    state: State<AppState>,
    id: String,
    format: String,
    quality: u8,
) -> Result<Option<String>, String> {
    let (original, adjust_p, matte_full, bg_p) = {
        let docs = lock(&state.docs);
        let d = docs.get(&id).ok_or_else(|| "文档不存在".to_string())?;
        // 蒙版是在预览分辨率上算的，导出时双线性放大回原图
        let m = d.matte.as_ref().map(|m| {
            if m.w == d.original.width() && m.h == d.original.height() {
                m.clone()
            } else {
                matte::upscale(m, d.original.width(), d.original.height())
            }
        });
        (d.original.clone(), d.adjust.clone(), m, d.bg.clone())
    };
    let mut cache = lock(&state.bg_cache);
    let out = crate::imaging::render(&original, &adjust_p, matte_full.as_ref(), &bg_p, &mut cache);
    drop(cache);

    let ext = if format == "jpeg" || format == "jpg" { "jpg" } else { "png" };
    let path = rfd::FileDialog::new()
        .set_file_name(format!("output.{ext}"))
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file();
    let Some(path) = path else {
        return Ok(None);
    };
    save_rgba(&out, &path, &format, quality)?;
    Ok(Some(path.to_string_lossy().to_string()))
}

#[tauri::command]
pub fn export_layout(
    state: State<AppState>,
    spec: LayoutSpec,
    format: String,
    quality: u8,
) -> Result<Option<String>, String> {
    let map = pool_map(&state);
    let out = layout::render(&spec, &map);
    let ext = if format == "jpeg" || format == "jpg" { "jpg" } else { "png" };
    let path: Option<PathBuf> = rfd::FileDialog::new()
        .set_file_name(format!("layout.{ext}"))
        .add_filter(ext.to_uppercase(), &[ext])
        .save_file();
    let Some(path) = path else {
        return Ok(None);
    };
    save_rgba(&out, &path, &format, quality)?;
    Ok(Some(path.to_string_lossy().to_string()))
}
