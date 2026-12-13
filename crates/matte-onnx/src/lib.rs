//! PhotoStudio 的可选 AI 抠图后端。
//!
//! 编译：
//!   cd crates/matte-onnx
//!   cargo build --release
//! 产出 target/release/matte_onnx.dll，复制到 PhotoStudio 的 exe 同目录，
//! 旁边的 `matte.onnx` 即被加载。
//!
//! 模型约定（默认按 BiRefNet / RMBG 系列）：
//!   输入   名 "input"，形状 [1,3,SIZE,SIZE]，RGB，ImageNet 归一化
//!   输出   名 "output"（或取第 0 个输出），形状 [1,1,SIZE,SIZE]，0..1 的 alpha
//! 若你的模型不同，只改下面三个常量即可。

use std::ffi::CString;
use std::os::raw::{c_char, c_int};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

const INPUT_NAME: &str = "input";
const INPUT_SIZE: usize = 1024;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

struct Ctx {
    session: Session,
}

static CTX: OnceLock<Mutex<Option<Ctx>>> = OnceLock::new();

fn ctx_slot() -> &'static Mutex<Option<Ctx>> {
    CTX.get_or_init(|| Mutex::new(None))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

fn ensure_session() -> bool {
    let mut slot = match ctx_slot().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if slot.is_some() {
        return true;
    }
    let Some(dir) = exe_dir() else {
        return false;
    };
    let model = dir.join("matte.onnx");
    if !model.exists() {
        return false;
    }
    let built = Session::builder()
        .and_then(|b| b.with_optimization_level(GraphOptimizationLevel::Level3))
        .and_then(|b| b.with_intra_threads(4))
        .and_then(|b| b.commit_from_file(model.to_string_lossy().as_ref()));
    match built {
        Ok(s) => {
            *slot = Some(Ctx { session: s });
            true
        }
        Err(_) => false,
    }
}

/// 双线性缩放单通道浮点图
fn resize_f32(src: &[f32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<f32> {
    let mut out = vec![0f32; dw * dh];
    let rx = sw as f32 / dw as f32;
    let ry = sh as f32 / dh as f32;
    for y in 0..dh {
        let fy = (y as f32 + 0.5) * ry - 0.5;
        let y0 = fy.floor().max(0.0) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..dw {
            let fx = (x as f32 + 0.5) * rx - 0.5;
            let x0 = fx.floor().max(0.0) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let tx = (fx - x0 as f32).clamp(0.0, 1.0);
            let p00 = src[y0 * sw + x0];
            let p10 = src[y0 * sw + x1];
            let p01 = src[y1 * sw + x0];
            let p11 = src[y1 * sw + x1];
            let top = p00 * (1.0 - tx) + p10 * tx;
            let bot = p01 * (1.0 - tx) + p11 * tx;
            out[y * dw + x] = top * (1.0 - ty) + bot * ty;
        }
    }
    out
}

/// RGBA8 -> 归一化 CHW
fn to_chw(rgba: &[u8], w: usize, h: usize) -> Vec<f32> {
    let s = INPUT_SIZE;
    let mut chw = vec![0f32; 3 * s * s];
    let rx = w as f32 / s as f32;
    let ry = h as f32 / s as f32;
    for y in 0..s {
        let sy = ((y as f32 + 0.5) * ry - 0.5).clamp(0.0, h as f32 - 1.0) as usize;
        for x in 0..s {
            let sx = ((x as f32 + 0.5) * rx - 0.5).clamp(0.0, w as f32 - 1.0) as usize;
            let o = (sy * w + sx) * 4;
            for c in 0..3 {
                let v = rgba[o + c] as f32 / 255.0;
                chw[c * s * s + y * s + x] = (v - MEAN[c]) / STD[c];
            }
        }
    }
    chw
}

fn infer(session: &mut Session, rgba: &[u8], w: usize, h: usize) -> Option<Vec<f32>> {
    let s = INPUT_SIZE;
    let chw = to_chw(rgba, w, h);
    let tensor = Tensor::from_array(([1usize, 3, s, s], chw)).ok()?;
    let outputs = session
        .run(ort::inputs![INPUT_NAME => tensor].into())
        .ok()?;
    let out = outputs.get(0)?;
    let (shape, data) = out.try_extract_tensor::<f32>().ok()?;
    let total = shape.iter().product::<i64>().max(0) as usize;
    if total == 0 || data.len() < total {
        return None;
    }
    // 取最后一个通道作为 alpha（[1,1,S,S] 时就是它本身）
    let plane = total / (shape.first().copied().unwrap_or(1).max(1) as usize);
    let take = plane.min(data.len());
    Some(data[data.len() - take..].to_vec())
}

/// C ABI 入口。返回 0 成功。
#[no_mangle]
pub unsafe extern "C" fn matte_onnx_run(
    rgba: *const u8,
    w: c_int,
    h: c_int,
    out_alpha: *mut u8,
) -> c_int {
    if rgba.is_null() || out_alpha.is_null() || w <= 0 || h <= 0 {
        return -1;
    }
    if !ensure_session() {
        return -2;
    }
    let (wu, hu) = (w as usize, h as usize);
    let src = std::slice::from_raw_parts(rgba, wu * hu * 4);
    let dst = std::slice::from_raw_parts_mut(out_alpha, wu * hu);

    let mut slot = match ctx_slot().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let Some(ctx) = slot.as_mut() else {
        return -3;
    };

    let Some(mut alpha) = infer(&mut ctx.session, src, wu, hu) else {
        return -4;
    };

    // 归一化到 0..1（有些模型直接输出 0..255 或带负值）
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for v in alpha.iter() {
        if v.is_finite() {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
    }
    if !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() < 1e-6 {
        lo = 0.0;
        hi = 1.0;
    }
    let span = (hi - lo).max(1e-6);
    for v in alpha.iter_mut() {
        *v = ((*v - lo) / span).clamp(0.0, 1.0);
    }

    let scaled = resize_f32(&alpha, INPUT_SIZE, INPUT_SIZE, wu, hu);
    for i in 0..wu * hu {
        dst[i] = (scaled[i] * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    0
}

/// 预留：让调用方可以显式探测能力。
#[no_mangle]
pub extern "C" fn matte_onnx_ready() -> c_int {
    if ensure_session() {
        1
    } else {
        0
    }
}

#[allow(dead_code)]
fn _unused(_: CString, _: *const c_char) {}
