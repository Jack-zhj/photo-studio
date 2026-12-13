pub mod adjust;
pub mod decode;
pub mod layout;
pub mod matte;
pub mod onnx_host;

use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// 修图参数。所有滑块在 UI 上是 -100..100（exposure 是 -2..2 档）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Adjust {
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub sharpen: f32,
    pub smooth: f32,
    pub vignette: f32,
    pub rotate: i32,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for Adjust {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            temperature: 0.0,
            tint: 0.0,
            sharpen: 0.0,
            smooth: 0.0,
            vignette: 0.0,
            rotate: 0,
            flip_h: false,
            flip_v: false,
        }
    }
}

/// 背景方案。内部标签 kind，与前端 TypeScript 联合类型一一对应。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Bg {
    Keep,
    Transparent,
    Solid {
        color: [u8; 3],
    },
    Gradient {
        from: [u8; 3],
        to: [u8; 3],
        angle: f32,
    },
    Blur {
        sigma: f32,
    },
    Image {
        path: String,
        blur: f32,
    },
}

impl Default for Bg {
    fn default() -> Self {
        Bg::Keep
    }
}

/// 透明通道蒙版，尺寸与「已应用几何变换的预览图」一致。
#[derive(Clone, Debug)]
pub struct Matte {
    pub w: u32,
    pub h: u32,
    pub alpha: Vec<u8>,
    /// 估计出的原背景色，用于边缘去溢色（decontamination）。
    pub bg: [u8; 3],
}

impl Matte {
    pub fn get(&self, x: u32, y: u32) -> u8 {
        if x >= self.w || y >= self.h {
            return 0;
        }
        self.alpha[(y * self.w + x) as usize]
    }
}

/// 画笔修边。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stroke {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// "fg" 保留主体 / "bg" 剔除背景
    pub mode: String,
    pub hardness: f32,
}

/// 抠图参数。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MatteOpts {
    pub tolerance: f32,
    pub edge: f32,
    pub feather: f32,
    /// 清理杂点：断开渗漏通道、填回被围住的空洞、去掉背景里的孤立小块。
    /// 默认开启，关掉会保留原图所有细节，但红底/蓝底上容易出现残留斑点。
    #[serde(default = "default_true")]
    pub clean: bool,
    #[serde(default)]
    pub mode: String,
}

fn default_true() -> bool {
    true
}

impl Default for MatteOpts {
    fn default() -> Self {
        Self {
            tolerance: 30.0,
            edge: 0.0,
            feather: 35.0,
            clean: true,
            mode: "auto".into(),
        }
    }
}

// ---------------------------------------------------------------------------
// 编排（排版）模型
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cell {
    /// 毫米坐标，原点在纸张左上角
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 照片池里的图片 id，空串表示占位格
    pub image: String,
    /// "cover" | "contain"
    pub fit: String,
    pub rotation: f32,
    pub border: f32,
    pub radius: f32,
    pub shadow: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayoutSpec {
    pub paper_w: f32,
    pub paper_h: f32,
    pub dpi: f32,
    pub background: [u8; 3],
    pub cells: Vec<Cell>,
}

/// 背景图缓存：(path, w, h, pixels)
pub type BgCache = Option<(String, u32, u32, RgbaImage)>;

/// 完整渲染管线：几何 → 调色 → 磨皮 → 锐化 → 暗角 → 换背景
pub fn render(
    base: &RgbaImage,
    adjust: &Adjust,
    matte: Option<&Matte>,
    bg: &Bg,
    cache: &mut BgCache,
) -> RgbaImage {
    let geo_matte = matte.map(|m| adjust::geometry_matte(m, adjust));
    let img = adjust::process(base, adjust, geo_matte.as_ref());
    // 残渣修补（换底后旧底色残留在主体上）在 compose 内部处理 —— 放在这里
    // 走一遍、compose 里再走一遍纯属浪费。
    matte::compose(&img, geo_matte.as_ref(), bg, cache)
}
