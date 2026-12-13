use crate::imaging::{Adjust, Bg, BgCache, Matte};
use image::RgbaImage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

pub struct Doc {
    pub name: String,
    pub path: PathBuf,
    /// 全分辨率原始图（已按 EXIF 摆正）
    pub original: RgbaImage,
    /// 交互用预览图（最长边 <= 1500）
    pub preview: RgbaImage,
    pub preview_scale: f32,
    pub adjust: Adjust,
    pub matte: Option<Matte>,
    pub bg: Bg,
}

pub struct PoolItem {
    pub id: String,
    pub name: String,
    pub img: RgbaImage,
}

pub struct AppState {
    pub docs: Mutex<HashMap<String, Doc>>,
    pub pool: Mutex<Vec<PoolItem>>,
    pub bg_cache: Mutex<BgCache>,
    seq: AtomicU64,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            docs: Mutex::new(HashMap::new()),
            pool: Mutex::new(Vec::new()),
            bg_cache: Mutex::new(None),
            seq: AtomicU64::new(1),
        }
    }

    pub fn next_id(&self, prefix: &str) -> String {
        format!("{}{}", prefix, self.seq.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// 锁中毒不影响功能，直接取回内部数据。
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
