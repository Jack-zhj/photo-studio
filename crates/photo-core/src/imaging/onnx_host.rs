//! 可选的 ONNX 推理后端。
//!
//! 约定：与本程序同目录放置 `matte_onnx.dll`（由 `crates/matte-onnx` 编译产物重命名而来），
//! 该 DLL 导出 C ABI：
//! ```c
//! int32_t matte_onnx_run(const uint8_t* rgba, int32_t w, int32_t h, uint8_t* out_alpha);
//! ```
//! 返回 0 表示成功，out_alpha 为 w*h 的单通道 alpha。
//!
//! 找不到 DLL 时返回 None，上层自动回退到内置的洪泛抠图算法。
//! 这样「装不装模型」都不会让程序启动失败。

use std::path::PathBuf;
use std::sync::OnceLock;

type RunFn = unsafe extern "C" fn(*const u8, i32, i32, *mut u8) -> i32;

struct Host {
    _lib: libloading::Library,
    run: RunFn,
}

static HOST: OnceLock<Option<Host>> = OnceLock::new();

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

fn host() -> &'static Option<Host> {
    HOST.get_or_init(|| unsafe {
        let dir = exe_dir()?;
        let path = dir.join("matte_onnx.dll");
        if !path.exists() {
            return None;
        }
        let lib = libloading::Library::new(&path).ok()?;
        let sym: libloading::Symbol<RunFn> = lib.get(b"matte_onnx_run\0").ok()?;
        let run = *sym;
        Some(Host { _lib: lib, run })
    })
}

pub fn available() -> bool {
    host().is_some()
}

pub fn run(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let host = host().as_ref()?;
    let need = (w as usize).checked_mul(h as usize)?;
    if rgba.len() < need * 4 {
        return None;
    }
    let mut out = vec![0u8; need];
    let code = unsafe { (host.run)(rgba.as_ptr(), w as i32, h as i32, out.as_mut_ptr()) };
    if code == 0 {
        Some(out)
    } else {
        None
    }
}
