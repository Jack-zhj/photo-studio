use crate::panels;
use crate::tray;
use crate::util;
use eframe::egui::{self, Color32, RichText, TextureHandle};
use image::RgbaImage;
use photo_core::imaging::{
    decode, layout, matte, onnx_host, Adjust, Bg, BgCache, Cell, LayoutSpec, Matte, MatteOpts, Stroke,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

const PREVIEW_MAX: u32 = 1400;

/// 把当前线程降到"低于正常"优先级。
///
/// 换底/抠图是纯 CPU 长任务，跑满一个核就能把只有两个核的老机器拖到
/// 界面鼠标都要等一秒。降到 below-normal，Windows 会优先调度 UI 线程，
/// 用户点关闭/切页时立刻有反应 —— 这是"界面卡住"最省事也最有效的解。
#[cfg(windows)]
fn lower_current_thread() {
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(handle: isize, priority: i32) -> i32;
    }
    const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

#[cfg(not(windows))]
fn lower_current_thread() {}

/// 抠一张图的蒙版：太大的先缩到 900 再算，然后把结果放大回原尺寸。
///
/// 大图直接跑洪泛慢三倍不止，而蒙版本身在 900px 上算已经足够准 ——
/// 边缘那点差异会重新被羽化和去溢色吃掉。
fn compute_matte(img: &RgbaImage, opts: &MatteOpts) -> Matte {
    let (w, h) = img.dimensions();
    if w.max(h) > 900 {
        let s = 900.0 / w.max(h) as f32;
        let sw = ((w as f32 * s).round() as u32).max(1);
        let sh = ((h as f32 * s).round() as u32).max(1);
        let small = image::imageops::resize(img, sw, sh, image::imageops::FilterType::Triangle);
        matte::upscale(&matte::auto(&small, opts), w, h)
    } else {
        matte::auto(img, opts)
    }
}

/// 当前屏幕的**工作区**（扣掉任务栏后的可用区域）。
///
/// 为什么不用 egui 的 `monitor_size`：那是整块屏幕，含任务栏。按它算居中，
/// 窗口底部会被任务栏压住一截（小屏 / 125% 缩放的笔记本上特别明显）。
fn work_area(ctx: &egui::Context) -> Option<egui::Rect> {
    #[repr(C)]
    #[derive(Default)]
    struct RectW {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            uiparam: u32,
            pvparam: *mut std::ffi::c_void,
            winini: u32,
        ) -> i32;
    }
    const SPI_GETWORKAREA: u32 = 0x0030;

    let mut r = RectW::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut r as *mut RectW as *mut std::ffi::c_void,
            0,
        )
    };
    if ok == 0 {
        return None;
    }
    // 这一组 API 给的是物理像素，egui 用的是逻辑像素
    let ppp = ctx.pixels_per_point();
    let w = (r.right - r.left) as f32 / ppp;
    let h = (r.bottom - r.top) as f32 / ppp;
    if w < 200.0 || h < 200.0 {
        return None;
    }
    Some(egui::Rect::from_min_size(
        egui::pos2((r.left as f32 / ppp).max(0.0), (r.top as f32 / ppp).max(0.0)),
        egui::vec2(w, h),
    ))
}

/// A4 竖版（mm）。「一键版式」锁定这张纸。
pub const A4_W: f32 = 210.0;
pub const A4_H: f32 = 297.0;

/// 一键版式：张数 → 固定列数 → 网格说明（列 × 行）。
///
/// 照 A4 竖版的印刷排法写死，不让打分函数去猜：4 张 2×2、6 张 3×2、
/// 8 张 4×2、9 张 3×3、10 张 5×2。同一张数每次点出来都是同一个网格。
pub const PRESETS: [(usize, usize, &str); 5] = [
    (4, 2, "2×2"),
    (6, 3, "3×2"),
    (8, 4, "4×2"),
    (9, 3, "3×3"),
    (10, 5, "5×2"),
];

// ---------------------------------------------------------------------------
// 配色：照截图的浅色系（浅灰底 / 白卡片 / 蓝色主色）
// ---------------------------------------------------------------------------

pub const ACCENT: Color32 = Color32::from_rgb(47, 107, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(234, 242, 255);
pub const INK: Color32 = Color32::from_rgb(31, 35, 41);
pub const MUTED: Color32 = Color32::from_rgb(138, 144, 153);
pub const LINE: Color32 = Color32::from_rgb(228, 231, 238);
pub const CARD: Color32 = Color32::from_rgb(255, 255, 255);
pub const PAGE_BG: Color32 = Color32::from_rgb(245, 246, 248);
/// 预览区（放照片的凹槽）比页面再深一档
pub const CANVAS_BG: Color32 = Color32::from_rgb(237, 238, 243);

/// 证件照常见尺寸（mm，宽 × 高）。
pub const ID_SIZES: [(&str, f32, f32); 4] = [
    ("1寸", 25.0, 35.0),
    ("小2寸", 33.0, 48.0),
    ("2寸", 35.0, 49.0),
    ("大2寸", 35.0, 53.0),
];

/// 证件照常用底色（色板里的前三格，也是快捷按钮用的）。
pub const ID_RED: [u8; 3] = [255, 0, 0];
pub const ID_BLUE: [u8; 3] = [67, 142, 219];
pub const ID_WHITE: [u8; 3] = [255, 255, 255];

/// 编排照片池的底色：`None` = 保留原图，`Some(色)` = 抠图换这个底色。
///
/// 颜色值本身就是 `bg.solid` —— 换背景页和编排页读同一份，所以两处选颜色是
/// 同一件事，不存在「在换背景页设了红底、切到编排页又变回原图」这种割裂。
///
/// `on` 是编排页自己的开关：**默认关**。打开 4 张风景照来排版，不能被默默
/// 抠成白底 —— 用户点了色块才说明他要换底。
pub fn pool_bg_color(bg: &BgParams, on: bool) -> Option<[u8; 3]> {
    if !on {
        return None;
    }
    match bg.kind {
        // 透明在纸上没法体现，按「保留原图」处理；渐变/虚化/图片在编排里
        // 统一取纯色那一格 —— 纸面上要的是一块干净底色，不是效果
        BgKind::Keep | BgKind::Transparent => None,
        _ => Some(bg.solid),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Retouch,
    Background,
    Layout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BgKind {
    Keep,
    Transparent,
    Solid,
    Gradient,
    Blur,
    Image,
}

pub struct BgParams {
    pub kind: BgKind,
    pub solid: [u8; 3],
    pub from: [u8; 3],
    pub to: [u8; 3],
    pub angle: f32,
    pub sigma: f32,
    pub path: String,
    pub img_blur: f32,
}

impl Default for BgParams {
    fn default() -> Self {
        Self {
            kind: BgKind::Solid,
            solid: [255, 255, 255],
            from: [98, 152, 255],
            to: [214, 226, 255],
            angle: 90.0,
            sigma: 18.0,
            path: String::new(),
            img_blur: 0.0,
        }
    }
}

impl BgParams {
    pub fn to_bg(&self) -> Bg {
        match self.kind {
            BgKind::Keep => Bg::Keep,
            BgKind::Transparent => Bg::Transparent,
            BgKind::Solid => Bg::Solid { color: self.solid },
            BgKind::Gradient => Bg::Gradient {
                from: self.from,
                to: self.to,
                angle: self.angle,
            },
            BgKind::Blur => Bg::Blur { sigma: self.sigma },
            BgKind::Image => Bg::Image {
                path: self.path.clone(),
                blur: self.img_blur,
            },
        }
    }
}

/// 「自定义颜色」弹窗这次改的是哪一处颜色。
///
/// 纯色只有一个槽 —— 换背景页的「纯色」和编排页的「背景颜色」共用它，
/// 所以用户在哪边选都算数。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteTarget {
    Solid,
    From,
    To,
}

/// 后台重排照片池的产物。
///
/// 除了成品图，还要把这次新算出来的蒙版带回来 —— 下一次调色就不用重抠了。
struct PoolJob {
    imgs: Vec<(String, RgbaImage)>,
    mattes: Vec<(String, Arc<Matte>)>,
    /// 这次是不是「保留原图」（不抠、不换底）
    plain: bool,
}

pub struct Doc {
    pub path: PathBuf,
    pub name: String,
    pub full: Arc<RgbaImage>,
    pub preview: Arc<RgbaImage>,
}

pub struct PoolItem {
    pub id: String,
    pub name: String,
    pub tex: Option<TextureHandle>,
}

struct Job {
    gen: u64,
    base: Arc<RgbaImage>,
    adjust: Adjust,
    matte: Option<Matte>,
    /// Some(..) = 这个任务要先把蒙版重算一遍（拖动容差/羽化时才需要）
    matte_opts: Option<MatteOpts>,
    bg: Bg,
}

struct Done {
    gen: u64,
    img: RgbaImage,
    /// 这次任务里新算出来的蒙版，主线程要收下（画笔、显示蒙版都依赖它）
    matte: Option<Matte>,
}

struct Worker {
    tx: Sender<Job>,
    rx: Receiver<Done>,
}

impl Worker {
    fn new(ctx: egui::Context) -> Self {
        let (tx, job_rx) = channel::<Job>();
        let (done_tx, rx) = channel::<Done>();
        thread::spawn(move || {
            // 背景图缓存只在这个线程里存活，避免跨线程共享
            let mut cache: BgCache = None;
            while let Ok(mut job) = job_rx.recv() {
                // 参数连续变化时只处理最新的一帧，旧任务直接丢弃
                while let Ok(newer) = job_rx.try_recv() {
                    job = newer;
                }
                // 抠图放这里算，别占 UI 线程 —— 否则拖滑块会一顿一顿的
                let (matte, fresh) = match &job.matte_opts {
                    Some(opts) => {
                        let m = matte::auto(&job.base, opts);
                        (Some(m.clone()), Some(m))
                    }
                    None => (job.matte.clone(), None),
                };
                let img = photo_core::imaging::render(
                    &job.base,
                    &job.adjust,
                    matte.as_ref(),
                    &job.bg,
                    &mut cache,
                );
                if done_tx
                    .send(Done {
                        gen: job.gen,
                        img,
                        matte: fresh,
                    })
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { tx, rx }
    }
}

pub struct PhotoStudio {
    pub mode: Mode,
    pub doc: Option<Doc>,
    pub adjust: Adjust,
    pub bg: BgParams,
    pub matte_opts: MatteOpts,
    pub matte: Option<Matte>,
    pub show_matte: bool,
    /// true = 画笔保留主体（前景），false = 剔除
    pub brush_fg: bool,
    pub brush_r: f32,
    pub brush_hard: f32,

    tex: Option<TextureHandle>,
    matte_tex: Option<TextureHandle>,
    worker: Worker,
    gen: u64,
    shown: u64,
    pub dirty: bool,
    busy: bool,
    /// 下一次 submit 要不要顺带重算蒙版（改容差/羽化时置位）
    pub pending_auto: bool,
    /// 后台正在算蒙版（界面显示「计算中…」，并禁用按钮防重复点）
    pub matte_computing: bool,
    /// matte_tex 里的内容是否过期（蒙版变了 / 刚打开「显示蒙版」）
    matte_tex_dirty: bool,

    pub layout: LayoutSpec,
    pub pool: Vec<PoolItem>,
    pub pool_map: HashMap<String, RgbaImage>,
    pub sel_cell: usize,
    layout_tex: Option<TextureHandle>,
    pub layout_dirty: bool,
    /// 按张数生成版式时的格子间距（mm）
    pub layout_gap: f32,
    /// 当前是不是「一键版式」的固定列数。`None` = 由打分函数自动挑列数。
    /// 换纸、改间距时靠它决定"照原样缩放"还是"重新挑列"。
    pub layout_cols: Option<usize>,
    /// 当前版式是不是「自动铺满」来的（决定按钮高亮，也决定改尺寸时要不要重算张数）
    pub layout_auto: bool,
    /// 排版用的照片物理尺寸（mm）—— 1 寸/2 寸这些，索引 `ID_SIZES`
    pub id_size_idx: usize,
    /// 照片池原图（换底色不覆盖它，切回「原图」能还原）
    pub pool_orig: HashMap<String, Arc<RgbaImage>>,
    /// 编排页要不要给照片池换底色。默认关 —— 只排版不换底是最常见的用法，
    /// 默认开着会把风景照也抠了。
    pub pool_bg_on: bool,
    /// 照片池的抠图蒙版缓存。
    ///
    /// 有了它，「调色滑块动了」只需要重做调色+合成，不用每帧重抠一遍 ——
    /// 10 张 1800px 的图重抠要 900ms，重合成只要 100ms，差别是「能用」和「卡死」。
    pub pool_matte: HashMap<String, Arc<Matte>>,
    /// 「自定义颜色」弹窗开着没有
    pub palette_open: bool,
    /// 弹窗在改哪一处颜色
    pub palette_target: PaletteTarget,
    /// 调色参数最近一次变动的时间：拖动时先压着，停手 320ms 才重排照片池
    adjust_touch: Option<Instant>,
    /// 照片池刚进过新图，需要跟已有的调色 / 底色对齐一次
    pub pool_sync: bool,
    /// 池里现在的图是不是「处理过的」。
    /// 用来兜住「调完色再点全部还原」这一步：参数回到默认，`pool_needs_work`
    /// 会说不必重排，可池子里还是加过对比度的图 —— 得靠这个标记补一次。
    pool_painted: bool,
    /// 后台换底色的结果通道
    pool_bg_rx: Option<std::sync::mpsc::Receiver<(u64, PoolJob)>>,
    /// 换底任务的取消令牌：用户连点红/蓝/白时，旧任务要能立刻停下，
    /// 否则三四个线程一起抢 CPU，界面就"卡住关不掉"了。
    pool_bg_cancel: Option<Arc<AtomicBool>>,
    /// 换底任务的代号，结果回来时对一下，过期的直接丢
    pool_bg_gen: u64,
    pub pool_bg_busy: bool,
    /// 换底进度：已完成张数 / 总张数（状态栏和转圈旁边显示）
    pool_bg_at: Arc<AtomicUsize>,
    pub pool_bg_total: usize,

    pub quality: u8,
    pub zoom: f32,
    pub status: String,

    /// 允许真的关掉窗口（从托盘退出、或自检抓完图时置位）。
    /// 平时点 X 只是收进托盘，进程继续跑。
    allow_close: bool,
    /// 现在是不是"藏在托盘点不出来"的状态
    pub hidden_to_tray: bool,
    /// 是否已经"收过一次托盘" —— 第二次点 X 就直接退出，否则用户永远关不掉
    tucked_once: bool,
    /// 首帧是否已经检查过窗口位置（只查一次，别跟用户手动挪窗口打架）
    positioned: bool,

    /// 自检模式：渲染若干帧后抓取帧缓冲存盘并退出（用于无桌面环境验证 UI）
    selftest: Option<String>,
    frames: u32,
    /// 自检时「画面已稳定」的连续帧数
    settle: u32,
}

/// 启动时状态栏的第一句话。
///
/// 主程序因为 OpenGL 不可用而自动切到 compat 兼容包时，会在环境变量里留个记号，
/// 这里说明一句 —— 否则用户只会觉得"怎么突然变慢了"，不知道发生了什么。
fn status_line() -> String {
    let fallback = std::env::var_os("PS_SOFTWARE_FALLBACK").is_some();
    let mesa = std::env::var_os("GALLIUM_DRIVER").is_some();
    if fallback {
        "已自动切换到兼容模式（纯 CPU 渲染）：功能不变，预览刷新会慢一些".to_string()
    } else if mesa {
        "兼容模式（纯 CPU 渲染）：功能不变，预览刷新会慢一些".to_string()
    } else {
        "打开一张照片开始，或直接把图片拖进窗口".to_string()
    }
}

impl PhotoStudio {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        util::install_fonts(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx);

        let layout = LayoutSpec {
            paper_w: 210.0,
            paper_h: 297.0,
            dpi: 300.0,
            background: [255, 255, 255],
            cells: template("g4", 210.0, 297.0),
        };

        let mut app = Self {
            mode: Mode::Retouch,
            doc: None,
            adjust: Adjust::default(),
            bg: BgParams::default(),
            // 抠图默认档按证件照调：容差 34、边缘收 8、羽化 1。
            // 「换背景」页的滑块调的也是这一份，编排页抠图直接用 —— 三个页面一套参数。
            matte_opts: {
                let mut o = MatteOpts::default();
                o.tolerance = 34.0;
                o.edge = 8.0;
                o.feather = 1.0;
                o
            },
            matte: None,
            show_matte: false,
            brush_fg: true,
            brush_r: 4.0,
            brush_hard: 0.5,

            tex: None,
            matte_tex: None,
            worker: Worker::new(cc.egui_ctx.clone()),
            gen: 0,
            shown: 0,
            dirty: false,
            busy: false,
            pending_auto: false,
            matte_computing: false,
            matte_tex_dirty: false,

            layout,
            pool: Vec::new(),
            pool_map: HashMap::new(),
            sel_cell: 0,
            layout_tex: None,
            layout_dirty: true,
            layout_gap: 3.0,
            layout_cols: None,
            layout_auto: true,
            id_size_idx: 0,
            pool_orig: HashMap::new(),
            pool_bg_on: false,
            pool_matte: HashMap::new(),
            palette_open: false,
            palette_target: PaletteTarget::Solid,
            adjust_touch: None,
            pool_sync: false,
            pool_painted: false,
            pool_bg_rx: None,
            pool_bg_cancel: None,
            pool_bg_gen: 0,
            pool_bg_busy: false,
            pool_bg_at: Arc::new(AtomicUsize::new(0)),
            pool_bg_total: 0,

            quality: 92,
            zoom: 1.0,
            status: status_line(),
            allow_close: false,
            hidden_to_tray: false,
            tucked_once: false,
            positioned: false,
            selftest: std::env::var("PS_SELFTEST").ok(),
            frames: 0,
            settle: 0,
        };

        if app.selftest.is_some() {
            app.load_demo();
        } else {
            // 托盘只存在于真实运行：自检抓图时不需要，也不能留后台进程
            tray::start(cc.egui_ctx.clone());
        }
        app
    }

    /// 自检用的合成图：渐变背景 + 一个椭圆主体，用来验证整条管线。
    ///
    /// 设了 `PS_SELFTEST_IMAGE=<路径>` 就改用真实照片 —— 椭圆的合成图看不出
    /// 耳窝、衣领、发丝上的斑点，验证换底效果必须用真图。
    fn load_demo(&mut self) {
        if let Ok(path) = std::env::var("PS_SELFTEST_IMAGE") {
            if let Ok(img) = decode::load_oriented(std::path::Path::new(&path)) {
                let (preview, _) = decode::make_preview(&img, PREVIEW_MAX);
                self.doc = Some(Doc {
                    path: PathBuf::from(&path),
                    name: std::path::Path::new(&path)
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "fixture.png".to_string()),
                    full: Arc::new(img),
                    preview: Arc::new(preview),
                });
                self.bg.kind = BgKind::Solid;
                self.bg.solid = [232, 244, 232];
                self.mode = Mode::Background;
                self.matte_opts.tolerance = 26.0;
                self.status = "自检模式：已载入外部测试图".to_string();
                self.selftest_scene_setup();
                return;
            }
        }
        let (w, h) = (1200u32, 900u32);
        let mut img = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let t = y as f32 / h as f32;
                let bg = [
                    (108.0 + 40.0 * t) as u8,
                    (146.0 + 30.0 * t) as u8,
                    (206.0 + 20.0 * t) as u8,
                    255,
                ];
                img.put_pixel(x, y, image::Rgba(bg));
            }
        }
        let (cx, cy, rx, ry) = (600.0f32, 470.0f32, 250.0f32, 320.0f32);
        for y in 0..h {
            for x in 0..w {
                let dx = (x as f32 - cx) / rx;
                let dy = (y as f32 - cy) / ry;
                if dx * dx + dy * dy <= 1.0 {
                    let shade = 1.0 - 0.35 * (dy + 1.0) * 0.5;
                    img.put_pixel(
                        x,
                        y,
                        image::Rgba([
                            (232.0 * shade) as u8,
                            (128.0 * shade) as u8,
                            (86.0 * shade) as u8,
                            255,
                        ]),
                    );
                }
            }
        }

        let (preview, _) = decode::make_preview(&img, PREVIEW_MAX);
        self.doc = Some(Doc {
            path: PathBuf::from("demo.png"),
            name: "demo.png".to_string(),
            full: Arc::new(img),
            preview: Arc::new(preview),
        });
        self.selftest_scene_setup();
    }

    /// 自检的场景分支（外部测试图和合成图共用）。
    fn selftest_scene_setup(&mut self) {
        self.bg.kind = BgKind::Solid;
        self.bg.solid = [232, 244, 232];
        self.mode = Mode::Background;
        self.matte_opts.tolerance = 26.0;
        if self.status.is_empty() {
            self.status = "自检模式：合成图已生成".to_string();
        }
        // 自检场景：solid（默认）/ transparent（看棋盘格）/ noalpha（看"未抠图"提示）
        //           layout4 / layout6 / layout8 / layout9 / layout10 / layout19（一键版式）
        let scene = std::env::var("PS_SELFTEST_SCENE").unwrap_or_default();
        // 红/白/蓝底 + 36 色板任选一格：同步算完再抓图（异步线程在自检里等不到结果）
        let id_bg = match scene.as_str() {
            "idred" => Some(ID_RED),
            "idblue" => Some(ID_BLUE),
            "idwhite" => Some(ID_WHITE),
            "idgreen" => Some([58, 167, 109]),
            _ => None,
        };
        if let Some(color) = id_bg {
            self.mode = Mode::Layout;
            self.demo_pool(4);
            self.build_preset(4, 2);
            self.bg.kind = BgKind::Solid;
            self.bg.solid = color;
            self.pool_bg_on = true;
            // PS_SELFTEST_ASYNC=1 时走真实的 repaint_pool 后台链路，
            // 用来验证"换底期间界面还在转、还能操作"这条
            if std::env::var("PS_SELFTEST_ASYNC").is_ok() {
                self.repaint_pool();
                self.dirty = true;
                return;
            }
            let opts = self.matte_opts.clone();
            let adjust = self.adjust.clone();
            let bg = Bg::Solid { color };
            let mut cache: BgCache = None;
            let jobs: Vec<(String, Arc<RgbaImage>)> = self
                .pool_orig
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            for (id, img) in jobs {
                let m = compute_matte(&img, &opts);
                self.pool_matte.insert(id.clone(), Arc::new(m.clone()));
                self.pool_map.insert(
                    id,
                    photo_core::imaging::render(&img, &adjust, Some(&m), &bg, &mut cache),
                );
            }
            for p in self.pool.iter_mut() {
                p.tex = None;
            }
            self.layout_dirty = true;
            self.dirty = true;
            return;
        }
        if scene == "idflip" {
            // 连点三次颜色：验证"取消旧任务 + 只留最新一个"这条链路不会崩、
            // 也不会出现三个线程抢 CPU（用户报的「界面卡住」就是那个）。
            self.mode = Mode::Layout;
            self.demo_pool(4);
            self.build_preset(4, 2);
            self.bg.kind = BgKind::Solid;
            self.pool_bg_on = true;
            self.bg.solid = ID_RED;
            self.repaint_pool();
            self.bg.solid = ID_BLUE;
            self.repaint_pool();
            self.bg.solid = ID_WHITE;
            self.repaint_pool();
            self.dirty = true;
            return;
        }
        if scene == "palette" {
            // 36 色「自定义颜色」弹窗：抓图核对版式与可点区域
            self.mode = Mode::Background;
            self.bg.kind = BgKind::Solid;
            self.palette_target = PaletteTarget::Solid;
            self.palette_open = true;
            self.auto_matte();
            self.dirty = true;
            return;
        }
        if scene == "openflow" {
            // 「打开一张照片 → 编排页已经有它」这条链路：
            // 不造 demo 池，直接走 load 里那句 add_pool_item
            let path = std::env::var("PS_SELFTEST_IMAGE").unwrap_or_default();
            if !path.is_empty() {
                self.load(std::path::PathBuf::from(&path));
            }
            self.mode = Mode::Layout;
            self.bg.kind = BgKind::Solid;
            self.bg.solid = [58, 167, 109];
            self.pool_bg_on = true;
            self.adjust.contrast = 24.0;
            self.adjust.smooth = 30.0;
            self.build_preset(1, 1);
            self.repaint_pool();
            self.dirty = true;
            return;
        }
        if scene == "auto" {
            self.mode = Mode::Layout;
            self.demo_pool(6);
            self.build_auto_sheet();
            self.dirty = true;
            return;
        }
        if let Some(rest) = scene.strip_prefix("layout") {
            let n: usize = rest.parse().unwrap_or(10);
            self.demo_pool(n);
            self.mode = Mode::Layout;
            // 预设张数走「一键版式」，其余走自动挑列数
            match PRESETS.iter().find(|(pn, _, _)| *pn == n) {
                Some((pn, cols, _)) => self.build_preset(*pn, *cols),
                None => self.build_layout(n),
            }
            self.dirty = true;
            return;
        }
        match scene.as_str() {
            "transparent" => {
                self.bg.kind = BgKind::Transparent;
                self.auto_matte();
            }
            "noalpha" => {
                // 故意不抠图，用于核对画布上那条提示是否出现
                self.status = "自检模式：未抠图".to_string();
            }
            "mask" => {
                self.show_matte = true;
                self.auto_matte();
            }
            _ => self.auto_matte(),
        }
        self.dirty = true;
    }

    /// 自检用：造 n 张不同色的合成照片丢进照片池。
    fn demo_pool(&mut self, n: usize) {
        // 载入了真实测试图（PS_SELFTEST_IMAGE）就用它当池子里的每一张 ——
        // 合成色块看不出耳窝/衣领上的斑点，验证换底必须用真人像。
        if let Some(doc) = self.doc.as_ref() {
            let base = Arc::clone(&doc.full);
            let small = Arc::new(util::shrink(&base, 1800));
            for i in 1..=n {
                let id = format!("demo-{i}");
                self.pool_orig.insert(id.clone(), Arc::clone(&small));
                self.pool_map.insert(id.clone(), (*small).clone());
                self.pool.push(PoolItem {
                    id,
                    name: format!("demo-{i}.png"),
                    tex: None,
                });
            }
            self.layout_dirty = true;
            return;
        }
        const HUES: [[u8; 3]; 12] = [
            [228, 108, 80],
            [232, 178, 72],
            [150, 200, 92],
            [86, 190, 168],
            [86, 152, 214],
            [124, 130, 220],
            [186, 122, 206],
            [220, 120, 160],
            [200, 96, 96],
            [120, 148, 120],
            [96, 128, 168],
            [176, 152, 116],
        ];
        let (w, h) = (600u32, 400u32);
        for i in 0..n {
            let base = HUES[i % HUES.len()];
            let mut img = RgbaImage::new(w, h);
            for y in 0..h {
                let t = y as f32 / h as f32;
                let k = 0.75 + 0.5 * t;
                for x in 0..w {
                    let px = [
                        (base[0] as f32 * k) as u8,
                        (base[1] as f32 * k) as u8,
                        (base[2] as f32 * k) as u8,
                        255,
                    ];
                    img.put_pixel(x, y, image::Rgba(px));
                }
            }
            // 中间画个浅色圆，方便一眼看出格子有没有被裁
            let (cx, cy, r) = (300.0f32, 200.0f32, 120.0f32);
            for y in 0..h {
                for x in 0..w {
                    let dx = (x as f32 - cx) / r;
                    let dy = (y as f32 - cy) / r;
                    if dx * dx + dy * dy <= 1.0 {
                        let p = img.get_pixel(x, y).0;
                        img.put_pixel(
                            x,
                            y,
                            image::Rgba([
                                (p[0] as f32 * 0.35 + 210.0) as u8,
                                (p[1] as f32 * 0.35 + 200.0) as u8,
                                (p[2] as f32 * 0.35 + 190.0) as u8,
                                255,
                            ]),
                        );
                    }
                }
            }
            let id = format!("demo-{}", i + 1);
            let small = util::shrink(&img, 1800);
            self.pool_orig.insert(id.clone(), Arc::new(small.clone()));
            self.pool_map.insert(id.clone(), small);
            self.pool.push(PoolItem {
                id,
                name: format!("demo-{}.png", i + 1),
                tex: None,
            });
        }
        self.layout_dirty = true;
    }

    // ---------------- 文件 ----------------
    pub fn open_photo(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"])
            .pick_file();
        if let Some(path) = picked {
            self.load(path);
        }
    }

    pub fn load(&mut self, path: PathBuf) {
        match decode::load_oriented(&path) {
            Ok(full) => {
                let (preview, _scale) = decode::make_preview(&full, PREVIEW_MAX);
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "photo".to_string());
                self.status = format!("已载入 {} · {}×{}", name, full.width(), full.height());
                // 打开的照片顺手进编排照片池：用户从「打开」→ 修图 → 换底 →
                // 切到编排页，照片已经在那儿等着了，不用再选一次。
                self.pool_sync = true;
                self.add_pool_item(path.clone());
                self.doc = Some(Doc {
                    path,
                    name,
                    full: Arc::new(full),
                    preview: Arc::new(preview),
                });
                self.matte = None;
                self.tex = None;
                self.matte_tex = None;
                self.matte_tex_dirty = true;
                self.adjust = Adjust::default();
                self.zoom = 1.0;
                self.dirty = true;
                // 换背景模式下换了照片，直接接着抠，别让用户再点一次
                if self.mode == Mode::Background {
                    self.auto_matte();
                }
            }
            Err(e) => self.status = e,
        }
    }

    pub fn add_pool_item(&mut self, path: PathBuf) {
        let id = path.to_string_lossy().to_string();
        if self.pool_map.contains_key(&id) {
            return;
        }
        match decode::load_oriented(&path) {
            Ok(full) => {
                let small = util::shrink(&full, 1800);
                self.pool_orig.insert(id.clone(), Arc::new(small.clone()));
                self.pool_map.insert(id.clone(), small);
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "photo".to_string());
                self.pool.push(PoolItem {
                    id,
                    name: name.clone(),
                    tex: None,
                });
                self.layout_dirty = true;
                self.pool_sync = true;
                self.status = format!("已加入照片池：{name}");
            }
            Err(e) => self.status = e,
        }
    }

    pub fn pick_pool(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"])
            .pick_files();
        if let Some(paths) = picked {
            for p in paths {
                self.add_pool_item(p);
            }
        }
    }

    // ---------------- 排版：按张数一键生成 ----------------

    /// 照片池前 n 张的平均长宽比，用来决定「横排还是竖排裁得少」。
    fn pool_aspect(&self, n: usize) -> f32 {
        let mut sum = 0.0;
        let mut cnt = 0.0;
        for item in self.pool.iter().take(n.max(1)) {
            if let Some(img) = self.pool_map.get(&item.id) {
                let (w, h) = img.dimensions();
                if w > 0 && h > 0 {
                    sum += w as f32 / h as f32;
                    cnt += 1.0;
                }
            }
        }
        if cnt > 0.0 {
            sum / cnt
        } else {
            1.4 // 没有照片就按 3:2 估
        }
    }

    /// 把照片池按顺序填进当前所有格子（不足的格子留灰底占位）。
    pub fn auto_fill(&mut self) {
        let ids: Vec<String> = self.pool.iter().map(|p| p.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        for (i, c) in self.layout.cells.iter_mut().enumerate() {
            c.image = ids.get(i).cloned().unwrap_or_default();
        }
        self.sel_cell = self.sel_cell.min(self.layout.cells.len().saturating_sub(1));
        self.layout_dirty = true;
    }

    /// 选「几张」→ 直接生成版式并自动填图，不用一格一格点。
    pub fn build_layout(&mut self, n: usize) {
        let n = n.clamp(1, 64);
        let aspect = self.pool_aspect(n);
        self.layout.cells = layout::grid(
            n,
            self.layout.paper_w,
            self.layout.paper_h,
            12.0,
            self.layout_gap,
            aspect,
        );
        self.layout_cols = None;
        self.layout_auto = false;
        self.sel_cell = 0;
        self.layout_dirty = true;
        self.auto_fill();
        let have = self.pool.len().min(n);
        self.status = if self.pool.is_empty() {
            format!("已生成 {n} 格版式（照片池是空的，点「添加照片」）")
        } else if self.pool.len() < n {
            format!("已生成 {n} 格版式，只填了 {have} 张：照片池还差 {} 张", n - have)
        } else {
            format!("已生成 {n} 格版式，按顺序填好 {have} 张")
        };
    }

    /// 「一键版式」：张数 + 固定列数 + 选定的照片尺寸，纸锁回 A4 竖版。
    ///
    /// 关键点：格子的物理尺寸永远是用户选的那个尺寸（1 寸就是 25×35 mm），
    /// 张数只决定排几列几行，整块网格在 A4 里居中 —— 绝不能「张数一变照片就变形」。
    pub fn build_preset(&mut self, n: usize, cols: usize) {
        let mut n = n.clamp(1, 400);
        let cols = cols.clamp(1, n.max(1));
        let (w, h) = self.id_size();
        // 列数×行数超过 A4 能放下的量就截断：宁可少排几格，也不能让照片跑到纸外面
        let (_, max_rows) = layout::fit_grid(A4_W, A4_H, w, h, self.layout_gap, 6.0);
        let cap = (cols * max_rows).max(1);
        if n > cap {
            n = cap;
        }
        self.layout.paper_w = A4_W;
        self.layout.paper_h = A4_H;
        self.layout_cols = Some(cols);
        self.layout_auto = false;
        self.layout.cells = layout::sheet(n, cols, w, h, A4_W, A4_H, self.layout_gap);
        self.sel_cell = 0;
        self.layout_dirty = true;
        self.auto_fill();
        let rows = n.div_ceil(cols);
        let have = self.pool.len().min(n);
        self.status = if self.pool.is_empty() {
            format!(
                "A4 已排好 {n} 张（{cols} 列 × {rows} 行 · {w:.0}×{h:.0} mm），点「添加照片」导入"
            )
        } else if self.pool.len() < n {
            format!(
                "A4 已排好 {n} 张（{cols} 列 × {rows} 行 · {w:.0}×{h:.0} mm），填了 {have} 张：还差 {} 张",
                n - have
            )
        } else {
            format!(
                "A4 已排好 {n} 张（{cols} 列 × {rows} 行 · {w:.0}×{h:.0} mm），按顺序填好 {have} 张"
            )
        };
    }

    /// 当前排版的照片尺寸（mm）。
    pub fn id_size(&self) -> (f32, f32) {
        let (_, w, h) = ID_SIZES[self.id_size_idx.min(ID_SIZES.len() - 1)];
        (w, h)
    }

    /// 「自动铺满」：按选定尺寸算 A4 最多放几列几行，铺满整张纸。
    pub fn build_auto_sheet(&mut self) {
        let (w, h) = self.id_size();
        let (cols, rows) = layout::fit_grid(A4_W, A4_H, w, h, self.layout_gap, 6.0);
        self.build_preset(cols * rows, cols);
        self.layout_auto = true;
        self.status = format!(
            "A4 自动铺满：{cols} 列 × {rows} 行 = {} 张（{w:.0}×{h:.0} mm）",
            cols * rows
        );
    }

    /// 取消正在跑的池任务（用户连点颜色 / 关窗 / 清空照片池时都要调）。
    pub fn cancel_id_bg(&mut self) {
        if let Some(flag) = self.pool_bg_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.pool_bg_rx = None;
        self.pool_bg_busy = false;
        self.pool_bg_at.store(0, Ordering::SeqCst);
        self.pool_bg_total = 0;
    }

    /// 当前换底进度（已完成张数）。界面用它显示 3/10。
    pub fn pool_bg_progress(&self) -> usize {
        self.pool_bg_at.load(Ordering::SeqCst).min(self.pool_bg_total)
    }

    /// 调色参数动了：先记个时间，等用户停手再重排。
    ///
    /// 拖一次滑块会触发几十次 changed，每次都让 10 张 1800px 的图走一遍
    /// 调色 + 合成（每张几十毫秒），界面就跟着一顿一顿的。
    pub fn touch_adjust(&mut self) {
        self.adjust_touch = Some(Instant::now());
    }

    /// 防抖到点没有。到点了返回 true，调用方接着 `repaint_pool`。
    pub fn adjust_settled(&mut self) -> bool {
        let Some(t) = self.adjust_touch else {
            return false;
        };
        if t.elapsed().as_millis() < 320 {
            return false;
        }
        self.adjust_touch = None;
        true
    }

    /// 调色参数是不是还全是默认值。
    fn adjust_is_default(&self) -> bool {
        let d = Adjust::default();
        let a = &self.adjust;
        a.exposure == d.exposure
            && a.contrast == d.contrast
            && a.highlights == d.highlights
            && a.shadows == d.shadows
            && a.saturation == d.saturation
            && a.vibrance == d.vibrance
            && a.temperature == d.temperature
            && a.tint == d.tint
            && a.sharpen == d.sharpen
            && a.smooth == d.smooth
            && a.vignette == d.vignette
            && a.rotate == d.rotate
            && a.flip_h == d.flip_h
            && a.flip_v == d.flip_v
    }

    /// 照片池有没有「非默认」的处理。都没有的话重排只是把原图复制一遍，白费 CPU。
    fn pool_needs_work(&self) -> bool {
        !self.adjust_is_default() || pool_bg_color(&self.bg, self.pool_bg_on).is_some()
    }

    /// 编排页当前该用的底色（面板与状态条都走这里，保证同一份判断）。
    pub fn pool_bg(&self) -> Option<[u8; 3]> {
        pool_bg_color(&self.bg, self.pool_bg_on)
    }

    /// 重排照片池：抠图（有缓存就用缓存）→ 调色 → 换底色。
    ///
    /// 这是「编排不再是孤岛」的核心。`adjust`（修图页的滑块）和 `bg.solid`
    /// （换背景页 / 编排页共用的底色）就是同一份数据，所以修图页拉的对比度、
    /// 换背景页点的红底，到编排页原样生效 —— 三个页面一条管线。
    ///
    /// 三条硬规矩，都是为了"界面不许卡住"：
    ///   1. 只在后台线程算，主线程一帧都不等；
    ///   2. 同一时刻只有一个任务在跑，新任务开始前把旧的取消掉；
    ///   3. 线程降到 below-normal 优先级，UI 线程永远抢得到时间片。
    pub fn repaint_pool(&mut self) {
        if self.pool_orig.is_empty() {
            return;
        }
        self.cancel_id_bg();

        let color = pool_bg_color(&self.bg, self.pool_bg_on);
        let bg_spec = match color {
            Some(c) => Bg::Solid { color: c },
            None => Bg::Keep,
        };
        let need_matte = !matches!(bg_spec, Bg::Keep);

        let jobs: Vec<(String, Arc<RgbaImage>, Option<Arc<Matte>>)> = self
            .pool_orig
            .iter()
            .map(|(k, v)| {
                let m = if need_matte {
                    self.pool_matte.get(k).cloned()
                } else {
                    None
                };
                (k.clone(), v.clone(), m)
            })
            .collect();
        let total = jobs.len();
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.pool_bg_gen += 1;
        let gen = self.pool_bg_gen;
        let at = Arc::clone(&self.pool_bg_at);
        at.store(0, Ordering::SeqCst);
        self.pool_bg_rx = Some(rx);
        self.pool_bg_cancel = Some(Arc::clone(&cancel));
        self.pool_bg_busy = true;
        self.pool_bg_total = total;

        let adjust = self.adjust.clone();
        let opts = self.matte_opts.clone();
        self.status = if need_matte {
            format!(
                "正在处理 {total} 张（抠图 + 换 {}）…",
                crate::palette::hex(color.unwrap_or([255, 255, 255]))
            )
        } else {
            format!("正在处理 {total} 张（调色，不换底）…")
        };

        thread::spawn(move || {
            lower_current_thread();
            let mut cache: BgCache = None;
            let mut imgs = Vec::with_capacity(total);
            let mut fresh: Vec<(String, Arc<Matte>)> = Vec::new();
            let plain = matches!(bg_spec, Bg::Keep);
            for (id, img, cached) in jobs {
                // 每张图开工前先看一眼是不是被取消了：一张 1800px 的图抠+合成
                // 大约两三秒，取消的延迟最多一张，用户感觉不到
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                let m = match cached {
                    Some(m) => Some(m),
                    None if need_matte => {
                        let m = Arc::new(compute_matte(&img, &opts));
                        fresh.push((id.clone(), Arc::clone(&m)));
                        Some(m)
                    }
                    None => None,
                };
                if cancel.load(Ordering::SeqCst) {
                    return;
                }
                // render 一次把几何 / 调色 / 磨皮 / 锐化 / 暗角 / 换底全做完
                let out = photo_core::imaging::render(
                    &img,
                    &adjust,
                    m.as_ref().map(|a| &**a),
                    &bg_spec,
                    &mut cache,
                );
                imgs.push((id, out));
                at.fetch_add(1, Ordering::SeqCst);
                // 让出一下时间片，别把双核老机器整死
                thread::yield_now();
            }
            let _ = tx.send((
                gen,
                PoolJob {
                    imgs,
                    mattes: fresh,
                    plain,
                },
            ));
        });
    }

    /// 构图微调：把选中格按毫米挪一点 / 缩一点，永远夹在纸内。
    ///
    /// 用方向键而不是让用户拖格子：格子本来就在网格上，拖了会歪；
    /// 微调只是「这张脸偏了点，往右挪半毫米」这种修正。
    pub fn nudge(&mut self, dx: f32, dy: f32, ds: f32) {
        let (pw, ph) = (self.layout.paper_w, self.layout.paper_h);
        let Some(c) = self.layout.cells.get_mut(self.sel_cell) else {
            return;
        };
        if ds != 0.0 {
            c.w = (c.w + ds).clamp(8.0, pw);
            c.h = (c.h + ds).clamp(8.0, ph);
        }
        c.x = (c.x + dx).clamp(0.0, (pw - c.w).max(0.0));
        c.y = (c.y + dy).clamp(0.0, (ph - c.h).max(0.0));
        self.layout_dirty = true;
    }

    /// 第一帧检查窗口有没有跑到"看不见的地方"（只查一次，别跟用户手动挪窗口打架）。
    fn heal_window_position(&mut self, ctx: &egui::Context) {
        if self.positioned {
            return;
        }
        self.positioned = true;
        self.ensure_on_screen(ctx);
    }

    /// 窗口在屏幕外就摆回中央。
    ///
    /// 实际踩到过：窗口被摆到 (-25600,-25600) 并缩成 159×27（隐藏窗口的内部约定），
    /// 之后没人再把它放回来 —— 进程活着、托盘图标也在，用户双击却什么都看不到。
    /// 换显示器、改分辨率、远程桌面切回本地之后也可能出现同样情况。
    fn ensure_on_screen(&mut self, ctx: &egui::Context) {
        let (rect, monitor) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
        // 有工作区就用工作区（扣任务栏），拿不到再退回整屏
        let screen = work_area(ctx).unwrap_or_else(|| {
            let s = monitor.unwrap_or(egui::vec2(1600.0, 900.0));
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), s)
        });
        let bad = match rect {
            Some(r) => {
                r.min.x < -2.0
                    || r.min.y < -2.0
                    || r.width() < 320.0
                    || r.height() < 240.0
                    // 比可用区域还大：居中之后标题栏或状态栏会被挤到屏幕外
                    || r.width() > screen.width() + 2.0
                    || r.height() > screen.height() + 2.0
                    || r.max.y > screen.max.y + 2.0
            }
            None => true,
        };
        if !bad {
            return;
        }

        let want = if self.selftest.is_some() {
            egui::vec2(1010.0, 700.0)
        } else {
            egui::vec2(1460.0, 920.0)
        };
        let size = egui::vec2(
            want.x.min((screen.width() * 0.94).max(480.0)),
            want.y.min((screen.height() * 0.92).max(360.0)),
        );
        let pos = egui::pos2(
            screen.center().x - size.x * 0.5,
            (screen.center().y - size.y * 0.5).max(screen.min.y),
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        crate::log(&format!(
            "窗口位置异常，已摆回中央（原 {rect:?}，可用区域 {screen:?}）"
        ));
        if self.selftest.is_none() {
            self.status = format!(
                "窗口位置已修正（可用区域 {:.0}×{:.0}）",
                screen.width(),
                screen.height()
            );
        }
    }

    /// 纸张或间距变了，但格子数量不变 → 只重排不改内容。
    pub fn relayout(&mut self) {
        let n = self.layout.cells.len().max(1);
        let keep: Vec<String> = self.layout.cells.iter().map(|c| c.image.clone()).collect();
        // 一键版式/证件照：格子尺寸固定（1 寸永远是 25×35 mm），换纸或改间距只重算居中
        self.layout.cells = match self.layout_cols {
            Some(cols) => {
                let (w, h) = self.id_size();
                layout::sheet(n, cols.min(n), w, h, self.layout.paper_w, self.layout.paper_h, self.layout_gap)
            }
            None => {
                let aspect = self.pool_aspect(n);
                layout::grid(
                    n,
                    self.layout.paper_w,
                    self.layout.paper_h,
                    12.0,
                    self.layout_gap,
                    aspect,
                )
            }
        };
        for (c, id) in self.layout.cells.iter_mut().zip(keep) {
            c.image = id;
        }
        self.sel_cell = self.sel_cell.min(self.layout.cells.len().saturating_sub(1));
        self.layout_dirty = true;
    }

    // ---------------- 抠图 ----------------

    pub fn auto_matte(&mut self) {
        if self.doc.is_none() {
            return;
        }
        // 自检模式默认走路同步（抓帧时画面必须有内容）；
        // 设 PS_SELFTEST_ASYNC=1 则强制走真实的异步链路，用来验证后台线程那条路。
        if self.selftest.is_some() && std::env::var("PS_SELFTEST_ASYNC").is_err() {
            self.auto_matte_blocking();
            return;
        }
        self.pending_auto = true;
        self.matte_computing = true;
        self.dirty = true;
        self.status = "正在抠图…".to_string();
    }

    /// 同步抠图（自检模式用）。
    fn auto_matte_blocking(&mut self) {
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let (w, h) = (doc.preview.width(), doc.preview.height());
        let (m, engine) = if let Some(alpha) = onnx_host::run(doc.preview.as_raw(), w, h) {
            (
                Matte {
                    w,
                    h,
                    alpha,
                    bg: [255, 255, 255],
                },
                "ONNX 模型",
            )
        } else {
            (matte::auto(&doc.preview, &self.matte_opts), "内置算法")
        };
        self.matte = Some(m);
        self.matte_tex_dirty = true;
        self.pending_auto = false;
        self.matte_computing = false;
        self.dirty = true;
        self.status = format!("抠图完成（{engine}）");
    }

    pub fn clear_matte(&mut self) {
        self.matte = None;
        self.matte_tex = None;
        self.matte_tex_dirty = true;
        self.pending_auto = false;
        self.matte_computing = false;
        self.dirty = true;
        self.status = "已清除蒙版".to_string();
    }

    // ---------------- 几何变换（破坏性，保证蒙版与画面同一个坐标系） ----------------

    pub fn rotate_cw(&mut self) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        doc.full = Arc::new(rotate_cw(&doc.full));
        doc.preview = Arc::new(rotate_cw(&doc.preview));
        if let Some(m) = self.matte.take() {
            self.matte = Some(rotate_matte_cw(&m));
        }
        self.dirty = true;
    }

    pub fn flip_h(&mut self) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        doc.full = Arc::new(image::imageops::flip_horizontal(&*doc.full));
        doc.preview = Arc::new(image::imageops::flip_horizontal(&*doc.preview));
        if let Some(m) = self.matte.take() {
            self.matte = Some(flip_matte_h(&m));
        }
        self.dirty = true;
    }

    pub fn flip_v(&mut self) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        doc.full = Arc::new(image::imageops::flip_vertical(&*doc.full));
        doc.preview = Arc::new(image::imageops::flip_vertical(&*doc.preview));
        if let Some(m) = self.matte.take() {
            self.matte = Some(flip_matte_v(&m));
        }
        self.dirty = true;
    }

    // ---------------- 导出 ----------------

    pub fn export(&mut self) {
        match self.mode {
            Mode::Layout => self.export_layout(),
            _ => self.export_photo(),
        }
    }

    fn export_photo(&mut self) {
        let Some(doc) = self.doc.as_ref() else {
            self.status = "没有可导出的照片".to_string();
            return;
        };
        let stem = doc
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "photo".to_string());
        let suffix = if self.matte.is_some() && self.bg.kind == BgKind::Transparent {
            "_cutout.png"
        } else {
            "_edited.png"
        };
        let picked = rfd::FileDialog::new()
            .set_file_name(format!("{stem}{suffix}"))
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .save_file();
        let Some(path) = picked else {
            return;
        };

        let full = Arc::clone(&doc.full);
        let quality = self.quality;
        let gm = self
            .matte
            .as_ref()
            .map(|m| matte::upscale(m, full.width(), full.height()));
        let mut cache: BgCache = None;
        self.status = "正在导出…".to_string();
        let out = photo_core::imaging::render(
            &full,
            &self.adjust,
            gm.as_ref(),
            &self.bg.to_bg(),
            &mut cache,
        );
        match util::save_img(&out, &path, quality) {
            Ok(()) => {
                self.status = format!(
                    "已导出 {}×{} → {}",
                    out.width(),
                    out.height(),
                    path.display()
                )
            }
            Err(e) => self.status = e,
        }
    }

    fn export_layout(&mut self) {
        if self.pool_map.is_empty() {
            self.status = "照片池是空的，先添加照片".to_string();
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_file_name("layout.png")
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .save_file();
        let Some(path) = picked else {
            return;
        };
        self.status = "正在排版导出…".to_string();
        let out = layout::render(&self.layout, &self.pool_map);
        match util::save_img(&out, &path, self.quality) {
            Ok(()) => {
                self.status = format!(
                    "已导出 {}×{} → {}",
                    out.width(),
                    out.height(),
                    path.display()
                )
            }
            Err(e) => self.status = e,
        }
    }

    // ---------------- 渲染调度 ----------------

    fn submit(&mut self, ctx: &egui::Context) {
        self.dirty = false;
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        self.gen += 1;
        let matte_opts = if self.pending_auto {
            self.pending_auto = false;
            self.matte_computing = true;
            Some(self.matte_opts.clone())
        } else {
            None
        };
        let job = Job {
            gen: self.gen,
            base: Arc::clone(&doc.preview),
            adjust: self.adjust.clone(),
            matte: self.matte.clone(),
            matte_opts,
            bg: self.bg.to_bg(),
        };
        let _ = self.worker.tx.send(job);
        self.busy = true;

        self.refresh_matte_tex(ctx);
    }

    /// 「显示蒙版」开着的时候，把最新蒙版传成纹理；内容没变就不重复上传。
    fn refresh_matte_tex(&mut self, ctx: &egui::Context) {
        if !self.show_matte {
            return;
        }
        if self.matte_tex.is_some() && !self.matte_tex_dirty {
            return;
        }
        let Some(m) = self.matte.as_ref() else {
            return;
        };
        let vis = util::matte_preview(m.w, m.h, &m.alpha);
        util::upload(ctx, &mut self.matte_tex, &vis);
        self.matte_tex_dirty = false;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // 照片池换底的结果（只认当前这一代的，点颜色点太快时旧的直接丢）
        let bg_done = self
            .pool_bg_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
            .filter(|(gen, _)| *gen == self.pool_bg_gen);
        if let Some((_, job)) = bg_done {
            for (id, img) in job.imgs {
                self.pool_map.insert(id, img);
            }
            // 新算出来的蒙版存起来：下一次调色就不用重抠了
            for (id, m) in job.mattes {
                self.pool_matte.insert(id, m);
            }
            for p in self.pool.iter_mut() {
                p.tex = None;
            }
            self.pool_bg_rx = None;
            self.pool_bg_cancel = None;
            self.pool_bg_busy = false;
            self.layout_dirty = true;
            self.pool_painted = !job.plain || !self.adjust_is_default();
            self.status = if job.plain {
                "已恢复原图，排版已同步".to_string()
            } else {
                let c = self.pool_bg().unwrap_or([255, 255, 255]);
                format!("已换成 {} 底色，排版已同步", crate::palette::hex(c))
            };
        }

        let mut latest: Option<Done> = None;
        while let Ok(done) = self.worker.rx.try_recv() {
            latest = Some(done);
        }
        if let Some(done) = latest {
            if done.gen >= self.shown {
                self.shown = done.gen;
                util::upload(ctx, &mut self.tex, &done.img);
            }
            // 只收「当前这一代」算出来的蒙版，过期任务的结果直接丢
            if let Some(m) = done.matte {
                if done.gen == self.gen {
                    self.matte = Some(m);
                    self.matte_tex_dirty = true;
                    self.matte_computing = false;
                    self.status = "抠图完成".to_string();
                    self.refresh_matte_tex(ctx);
                }
            }
            if done.gen == self.gen {
                self.busy = false;
            }
        }
    }

    /// 读回界面并落盘（自检用，正常运行时不会走到）。
    fn capture(&self, ctx: &egui::Context, frame: &eframe::Frame) {
        use glow::HasContext;
        let Some(path) = self.selftest.clone() else {
            return;
        };
        let Some(gl) = frame.gl() else {
            return;
        };
        let size = ctx.screen_rect().size();
        let ppp = ctx.pixels_per_point();
        let (w, h) = (
            (size.x * ppp).round().max(1.0) as i32,
            (size.y * ppp).round().max(1.0) as i32,
        );
        let mut buf = vec![0u8; (w * h * 4) as usize];
        unsafe {
            // 前缓冲 = 已呈现的上一帧完整画面
            gl.read_buffer(glow::FRONT);
            gl.read_pixels(
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(&mut buf),
            );
            gl.read_buffer(glow::BACK);
        }
        let mut img = RgbaImage::new(w as u32, h as u32);
        for y in 0..h as u32 {
            for x in 0..w as u32 {
                let s = (((h as u32 - 1 - y) * w as u32 + x) * 4) as usize;
                img.put_pixel(x, y, image::Rgba([buf[s], buf[s + 1], buf[s + 2], 255]));
            }
        }
        let _ = img.save(&path);
    }

    fn handle_dropped(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        if self.mode == Mode::Layout || dropped.len() > 1 {
            for p in dropped {
                self.add_pool_item(p);
            }
        } else {
            self.load(dropped[0].clone());
        }
    }

    // ---------------- 界面 ----------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top")
            .exact_height(56.0)
            .frame(
                egui::Frame::none()
                    .fill(CARD)
                    .inner_margin(egui::Margin::symmetric(14.0, 0.0)),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect();
                ui.painter()
                    .hline(r.x_range(), r.max.y - 0.5, egui::Stroke::new(1.0, LINE));
                ui.horizontal_centered(|ui| {
                    if panels::primary(ui, "打开照片", 104.0).clicked() {
                        self.open_photo();
                    }
                    ui.add_space(2.0);
                    match self.doc.as_ref() {
                        Some(doc) => {
                            ui.label(
                                RichText::new(doc.name.clone())
                                    .size(12.5)
                                    .color(MUTED),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} × {} px",
                                    doc.full.width(),
                                    doc.full.height()
                                ))
                                .size(11.0)
                                .color(Color32::from_rgb(160, 166, 175)),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new("还没有打开照片，也可以把图片拖进窗口")
                                    .size(12.5)
                                    .color(MUTED),
                            );
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.busy {
                            ui.spinner();
                        }
                        ui.add(
                            egui::DragValue::new(&mut self.quality)
                                .range(60..=100)
                                .prefix("JPEG "),
                        );
                        ui.add_space(4.0);
                        let label = if self.mode == Mode::Layout {
                            "导出 A4 排版"
                        } else {
                            "导出"
                        };
                        if panels::primary(ui, label, 112.0).clicked() {
                            self.export();
                        }
                        if self.mode != Mode::Layout
                            && panels::ghost(ui, "导出单张", 88.0).clicked()
                        {
                            self.export();
                        }
                        if self.mode == Mode::Background
                            && !self.matte_computing
                            && panels::ghost(ui, "重新抠图", 88.0).clicked()
                        {
                            self.auto_matte();
                        }
                    });
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&self.status)
                            .size(11.0)
                            .color(Color32::from_rgb(140, 145, 155)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("{:.0}%", self.zoom * 100.0))
                                .size(11.0)
                                .color(Color32::from_rgb(120, 125, 135)),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.zoom, 0.2..=3.0)
                                .show_value(false)
                                .trailing_fill(true),
                        );
                        ui.label(RichText::new("缩放").size(11.0));
                    });
                });
            });
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        let items = [
            (Mode::Retouch, "修图", "影调 / 色彩 / 磨皮"),
            (Mode::Background, "换背景", "抠图 / 合成 / 修边"),
            (Mode::Layout, "编排", "多图排版出图"),
        ];
        for (mode, label, tip) in items {
            let selected = self.mode == mode;
            let btn = egui::Button::new(
                RichText::new(label)
                    .size(13.0)
                    .color(if selected { ACCENT } else { INK }),
            )
            .fill(if selected { ACCENT_SOFT } else { CARD })
            .stroke(if selected {
                egui::Stroke::new(1.0, ACCENT)
            } else {
                egui::Stroke::new(1.0, LINE)
            })
            .rounding(egui::Rounding::same(10.0));
            let resp = ui.add_sized([72.0, 54.0], btn);
            if resp.clicked() {
                self.mode = mode;
                if mode == Mode::Layout {
                    self.layout_dirty = true;
                }
                // 进「换背景」就直接先抠一张 —— 否则用户改了背景色却看不到任何变化
                if mode == Mode::Background
                    && self.matte.is_none()
                    && self.doc.is_some()
                    && !self.matte_computing
                {
                    self.auto_matte();
                }
            }
            resp.on_hover_text(tip);
            ui.add_space(2.0);
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, CANVAS_BG);

        if self.mode == Mode::Layout {
            self.canvas_layout(ui, rect);
            return;
        }

        if self.doc.is_none() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "打开一张照片开始，或把图片拖进窗口",
                egui::FontId::proportional(14.0),
                MUTED,
            );
            return;
        }

        let overlay_matte = self.show_matte && self.matte_tex.is_some();
        let source = if overlay_matte {
            self.matte_tex.clone()
        } else {
            self.tex.clone()
        };
        let Some(tex) = source else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "渲染中…",
                egui::FontId::proportional(14.0),
                MUTED,
            );
            return;
        };

        let size = tex.size();
        let (iw, ih) = (size[0] as f32, size[1] as f32);
        if iw <= 0.0 || ih <= 0.0 {
            return;
        }
        let fit = ((rect.width() - 56.0) / iw).min((rect.height() - 56.0) / ih);
        let scale = (fit * self.zoom).max(0.01);
        let draw = egui::Rect::from_center_size(rect.center(), egui::vec2(iw * scale, ih * scale));

        painter.rect_filled(draw.expand(2.0), 0.0, Color32::from_rgb(48, 50, 56));
        // 背景透明 / 还没抠图时铺棋盘格：否则透明区域看着就是一块深灰，根本判断不出
        // 是"抠干净了"还是"没生效"。
        let transparent_bg = self.mode == Mode::Background
            && matches!(self.bg.kind, BgKind::Transparent)
            && self.matte.is_some()
            && !overlay_matte;
        if transparent_bg {
            draw_checker(&painter, draw, 12.0);
        }
        painter.image(
            tex.id(),
            draw,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        // 换背景模式下还没有蒙版：直接在画布上说清楚为什么改了参数没变化
        if self.mode == Mode::Background && self.matte.is_none() && !overlay_matte {
            let msg = if self.matte_computing {
                "正在抠图…"
            } else {
                "还没有主体蒙版 —— 换背景不会生效\n右侧点「自动抠图」开始"
            };
            let galley = painter.layout_no_wrap(
                msg.to_string(),
                egui::FontId::proportional(13.0),
                Color32::from_rgb(255, 214, 138),
            );
            let box_rect = egui::Rect::from_center_size(
                draw.center(),
                galley.size() + egui::vec2(24.0, 16.0),
            );
            painter.rect_filled(box_rect, 6.0, Color32::from_rgba_unmultiplied(0, 0, 0, 190));
            let pos = box_rect.center() - galley.size() * 0.5;
            painter.galley(pos, galley, Color32::WHITE);
        }

        // 画笔修边
        if self.mode == Mode::Background && self.matte.is_some() && !overlay_matte {
            if resp.is_pointer_button_down_on() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if draw.contains(pos) {
                        let u = (pos.x - draw.min.x) / draw.width();
                        let v = (pos.y - draw.min.y) / draw.height();
                        let stroke = Stroke {
                            x: u * iw,
                            y: v * ih,
                            r: (self.brush_r * 0.01 * iw).max(2.0),
                            mode: if self.brush_fg { "fg".into() } else { "bg".into() },
                            hardness: self.brush_hard,
                        };
                        if let Some(m) = self.matte.as_mut() {
                            photo_core::imaging::matte::stroke(m, &stroke);
                        }
                        self.dirty = true;
                    }
                }
            }
            // 笔刷光标
            if let Some(pos) = resp.hover_pos() {
                if draw.contains(pos) {
                    let r = (self.brush_r * 0.01 * draw.width()).max(2.0);
                    painter.circle_stroke(
                        pos,
                        r,
                        egui::Stroke::new(1.0, Color32::from_rgb(255, 255, 255)),
                    );
                }
            }
        }
    }

    fn canvas_layout(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        if self.layout_dirty {
            self.layout_dirty = false;
            let mut spec = self.layout.clone();
            // 预览用低 DPI，别用 300 去算 A4
            spec.dpi = 80.0;
            let img = layout::render(&spec, &self.pool_map);
            util::upload(ui.ctx(), &mut self.layout_tex, &img);
        }

        let painter = ui.painter_at(rect);
        let Some(tex) = self.layout_tex.clone() else {
            return;
        };
        let size = tex.size();
        let (iw, ih) = (size[0] as f32, size[1] as f32);
        if iw <= 0.0 || ih <= 0.0 {
            return;
        }
        // 下方留一条给「A4 · 210 × 297 mm · 300 DPI · 5 列 × 2 行 = 10 张」说明
        let fit = ((rect.width() - 80.0) / iw).min((rect.height() - 108.0) / ih);
        let scale = fit.max(0.01);
        let page = egui::Rect::from_center_size(
            rect.center() - egui::vec2(0.0, 16.0),
            egui::vec2(iw * scale, ih * scale),
        );
        // 三层淡淡的投影：浅色底上也能看出"这是一张纸"
        for i in 0..3 {
            let g = 5.0 + i as f32 * 5.0;
            painter.rect_filled(
                page.translate(egui::vec2(0.0, 2.0 + i as f32 * 1.5)).expand(g),
                3.0,
                Color32::from_black_alpha(7 - i as u8 * 2),
            );
        }
        painter.rect_filled(page, 0.0, Color32::WHITE);
        painter.image(
            tex.id(),
            page,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        // 纸张尺寸 / 分辨率 / 网格 —— 和截图底部那一行同款
        let cols = self.layout_cols.unwrap_or_else(|| {
            let mut xs: Vec<i32> = self
                .layout
                .cells
                .iter()
                .map(|c| (c.x * 4.0).round() as i32)
                .collect();
            xs.sort_unstable();
            xs.dedup();
            xs.len()
        });
        let rows = if cols > 0 {
            self.layout.cells.len().div_ceil(cols)
        } else {
            0
        };
        let paper = if (self.layout.paper_w - A4_W).abs() < 0.5
            && (self.layout.paper_h - A4_H).abs() < 0.5
        {
            "A4".to_string()
        } else {
            format!("{:.0} mm 纸", self.layout.paper_w)
        };
        let (iw_mm, ih_mm) = self.id_size();
        let info = format!(
            "{paper} · {:.0} × {:.0} mm · {:.0} DPI · {:.0}×{:.0} mm · {cols} 列 × {rows} 行 = {} 张",
            self.layout.paper_w,
            self.layout.paper_h,
            self.layout.dpi,
            iw_mm,
            ih_mm,
            self.layout.cells.len()
        );
        painter.text(
            egui::pos2(rect.center().x, rect.max.y - 24.0),
            egui::Align2::CENTER_CENTER,
            info,
            egui::FontId::proportional(12.5),
            MUTED,
        );

        // 标出当前选中格
        if let Some(cell) = self.layout.cells.get(self.sel_cell) {
            let sx = page.width() / self.layout.paper_w;
            let sy = page.height() / self.layout.paper_h;
            let r = egui::Rect::from_min_size(
                egui::pos2(page.min.x + cell.x * sx, page.min.y + cell.y * sy),
                egui::vec2(cell.w * sx, cell.h * sy),
            );
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(2.0, Color32::from_rgb(92, 160, 255)),
            );
        }
    }
}

impl eframe::App for PhotoStudio {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.heal_window_position(ctx);
        self.pump_tray(ctx);
        self.poll(ctx);
        self.handle_dropped(ctx);
        self.top_bar(ctx);
        self.status_bar(ctx);
        egui::SidePanel::left("rail")
            .exact_width(92.0)
            .resizable(false)
            .show(ctx, |ui| self.rail(ui));
        egui::SidePanel::right("params")
            .exact_width(324.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.mode {
                        Mode::Retouch => panels::retouch(ui, self),
                        Mode::Background => panels::background(ui, self),
                        Mode::Layout => panels::layout_panel(ui, self),
                    });
            });
        egui::CentralPanel::default().show(ctx, |ui| self.canvas(ui));

        // 36 色「自定义颜色」弹窗：浮在所有面板之上
        self.palette_window(ctx);

        if self.dirty {
            self.submit(ctx);
        }

        // 照片池有新图、或者调色停手了 —— 跟已有参数对齐一次。
        // 判断放在这里而不是在每个按钮里，是因为「打开照片 / 拖滑块 / 拖完手」
        // 三条路都会走到这一处，只需要一条同步逻辑。
        if (self.pool_sync || self.adjust_settled())
            && !self.pool_orig.is_empty()
            && (self.pool_needs_work() || self.pool_painted)
        {
            self.pool_sync = false;
            self.repaint_pool();
        }

        // 后台有活在跑：每 60ms 醒一次。
        // 不醒的话 egui 会一直睡到下一个鼠标事件 —— 用户看到的就是
        // "状态栏写着正在换底，然后整个窗口一动不动，点关闭也没反应"。
        // 这一行是"界面卡住"最直接的解药。
        if self.pool_bg_busy || self.matte_computing || self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        if self.selftest.is_some() {
            self.frames += 1;
            // 等到「没有在算 + 已有纹理」再连拍几帧：读的是前缓冲（上一帧已呈现的画面），
            // 所以要保证最新画面至少已经呈现过两次，否则抓到的是旧的或半成品。
            let ready = !self.busy
                && !self.matte_computing
                && !self.pool_bg_busy
                && self.tex.is_some();
            if ready {
                self.settle += 1;
            }
            if (self.settle >= 3 && self.frames >= 4) || self.frames > 600 {
                self.capture(ctx, frame);
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint();
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // 不管怎么退出的，托盘图标都要摘掉，否则通知区会留一个点不动的僵尸图标
        tray::shutdown();
    }
}

impl PhotoStudio {
    /// 「自定义颜色」弹窗：按 `palette_target` 改对应字段。
    ///
    /// 纯色只有一个槽，换背景页的「纯色」和编排页的「背景颜色」共用它，
    /// 所以在弹窗里选完颜色，两边同时生效 —— 不需要再点一次什么同步按钮。
    fn palette_window(&mut self, ctx: &egui::Context) {
        if !self.palette_open {
            return;
        }
        let mut cur = match self.palette_target {
            PaletteTarget::Solid => self.bg.solid,
            PaletteTarget::From => self.bg.from,
            PaletteTarget::To => self.bg.to,
        };
        let mut open = self.palette_open;
        let changed = crate::palette::window(ctx, &mut open, &mut cur, "自定义颜色");
        self.palette_open = open;
        if !changed {
            return;
        }
        match self.palette_target {
            PaletteTarget::Solid => {
                self.bg.solid = cur;
                // 选了颜色就说明要用纯色，别再让用户回去点一次「纯色」
                self.bg.kind = BgKind::Solid;
            }
            PaletteTarget::From => self.bg.from = cur,
            PaletteTarget::To => self.bg.to = cur,
        }
        self.dirty = true;
        self.pool_sync = true;
    }

    /// 托盘 ↔ 主窗口的胶水：处理「查看 / 退出」，以及把 X 按钮改成收进托盘。
    fn pump_tray(&mut self, ctx: &egui::Context) {
        if self.selftest.is_some() {
            return;
        }
        if tray::take_quit() {
            self.allow_close = true;
            tray::shutdown();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if tray::take_show() {
            self.hidden_to_tray = false;
            // 从托盘叫回来时也检查一次位置：显示器换了、分辨率变了、
            // 或者窗口在隐藏期间被挪走，都会让窗口"显示出来了但看不见"。
            self.ensure_on_screen(ctx);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // 窗口藏起来以后，winit 不一定还会有事件把界面叫醒，
        // 所以藏起来的时候主动每 300ms 醒一次来查托盘标志。
        if self.hidden_to_tray {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            // 点 X 的语义：
            //   第一次 → 收进托盘，气泡说明"仍在后台运行"；
            //   之后再点 → 真的退出。
            // 只做"永远收托盘"是不行的：用户唤回来再点 X，还是收托盘，
            // 永远退不掉，看起来就是"这个程序关不掉"。
            // hidden_to_tray 那个判断是兜底：万一隐藏指令没生效（窗口还在屏幕上），
            // 用户再点一次也得能退出去。
            if self.tucked_once || self.hidden_to_tray {
                self.cancel_id_bg();
                self.allow_close = true;
                tray::shutdown();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hidden_to_tray = true;
            self.tucked_once = true;
            self.status = "已收进右下角托盘，仍在后台运行；再点一次关闭即退出".to_string();
            // 第一次收进去容易以为程序被关掉了，弹一次气泡说明情况
            tray::balloon_once(
                "PhotoStudio 已收进托盘，仍在后台运行。左键图标打开；再点一次关闭按钮即退出。",
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 画布辅助
// ---------------------------------------------------------------------------

/// 透明区域的棋盘格底衬（Photoshop 那种）。
/// 没有它的话，透明背景在深色画布上就是一片深灰，看不出"到底抠干净没有"。
fn draw_checker(painter: &egui::Painter, rect: egui::Rect, base_cell: f32) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(252, 252, 253));

    // 格子数量控制一下：太大的画布自动放大格子，别每帧堆几千个矩形
    let mut cell = base_cell;
    while (rect.width() / cell) * (rect.height() / cell) > 3600.0 {
        cell *= 1.5;
    }
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    let dark = Color32::from_rgb(232, 234, 240);
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 0 {
                continue;
            }
            let x = rect.min.x + c as f32 * cell;
            let y = rect.min.y + r as f32 * cell;
            let rr = egui::Rect::from_min_size(
                egui::pos2(x, y),
                egui::vec2(cell.min(rect.max.x - x), cell.min(rect.max.y - y)),
            );
            painter.rect_filled(rr, 0.0, dark);
        }
    }
}

// ---------------------------------------------------------------------------
// 主题
// ---------------------------------------------------------------------------

fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = PAGE_BG;
    visuals.window_fill = CARD;
    visuals.extreme_bg_color = CANVAS_BG;
    visuals.faint_bg_color = Color32::from_rgb(246, 247, 250);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
    visuals.hyperlink_color = ACCENT;

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, LINE);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, INK);

    visuals.widgets.inactive.bg_fill = CARD;
    visuals.widgets.inactive.weak_bg_fill = CARD;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, LINE);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, INK);

    visuals.widgets.hovered.bg_fill = ACCENT_SOFT;
    visuals.widgets.hovered.weak_bg_fill = ACCENT_SOFT;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(150, 185, 255));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, ACCENT);

    visuals.widgets.active.bg_fill = Color32::from_rgb(222, 234, 255);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(222, 234, 255);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, ACCENT);

    visuals.window_stroke = egui::Stroke::new(1.0, LINE);
    visuals.window_rounding = egui::Rounding::same(10.0);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.slider_width = 150.0;
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional(13.0),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(15.0));
    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// 几何变换（与蒙版严格同步，所以不用 imageops 而是自己写）
// ---------------------------------------------------------------------------

fn rotate_cw(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    let mut out = RgbaImage::new(h, w);
    for y in 0..h {
        for x in 0..w {
            let p = src.get_pixel(x, y);
            out.put_pixel(h - 1 - y, x, *p);
        }
    }
    out
}

fn rotate_matte_cw(m: &Matte) -> Matte {
    let (w, h) = (m.w, m.h);
    let mut alpha = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            alpha[((x) as u64 * h as u64 + (h - 1 - y) as u64) as usize] =
                m.alpha[(y * w + x) as usize];
        }
    }
    Matte {
        w: h,
        h: w,
        alpha,
        bg: m.bg,
    }
}

fn flip_matte_h(m: &Matte) -> Matte {
    let (w, h) = (m.w, m.h);
    let mut alpha = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            alpha[(y * w + (w - 1 - x)) as usize] = m.alpha[(y * w + x) as usize];
        }
    }
    Matte {
        w,
        h,
        alpha,
        bg: m.bg,
    }
}

fn flip_matte_v(m: &Matte) -> Matte {
    let (w, h) = (m.w, m.h);
    let mut alpha = vec![0u8; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            alpha[((h - 1 - y) * w + x) as usize] = m.alpha[(y * w + x) as usize];
        }
    }
    Matte {
        w,
        h,
        alpha,
        bg: m.bg,
    }
}

// ---------------------------------------------------------------------------
// 排版模板
// ---------------------------------------------------------------------------

fn cell(x: f32, y: f32, w: f32, h: f32) -> Cell {
    Cell {
        x,
        y,
        w,
        h,
        image: String::new(),
        fit: "cover".to_string(),
        rotation: 0.0,
        border: 0.0,
        radius: 0.0,
        shadow: false,
    }
}

pub fn template(kind: &str, pw: f32, ph: f32) -> Vec<Cell> {
    let m = 12.0;
    let g = 6.0;
    let cw = pw - m * 2.0;
    let ch = ph - m * 2.0;
    match kind {
        "single" => vec![cell(m, m, cw, ch)],
        "v2" => vec![
            cell(m, m, cw, (ch - g) / 2.0),
            cell(m, m + (ch + g) / 2.0, cw, (ch - g) / 2.0),
        ],
        "h2" => vec![
            cell(m, m, (cw - g) / 2.0, ch),
            cell(m + (cw + g) / 2.0, m, (cw - g) / 2.0, ch),
        ],
        "g4" => {
            let w = (cw - g) / 2.0;
            let h = (ch - g) / 2.0;
            vec![
                cell(m, m, w, h),
                cell(m + w + g, m, w, h),
                cell(m, m + h + g, w, h),
                cell(m + w + g, m + h + g, w, h),
            ]
        }
        "g9" => {
            let w = (cw - g * 2.0) / 3.0;
            let h = (ch - g * 2.0) / 3.0;
            let mut v = Vec::with_capacity(9);
            for r in 0..3 {
                for c in 0..3 {
                    v.push(cell(
                        m + c as f32 * (w + g),
                        m + r as f32 * (h + g),
                        w,
                        h,
                    ));
                }
            }
            v
        }
        // 一大两小
        _ => {
            let big = ch * 0.62;
            let small = ch - big - g;
            let w = (cw - g) / 2.0;
            vec![
                cell(m, m, cw, big),
                cell(m, m + big + g, w, small),
                cell(m + w + g, m + big + g, w, small),
            ]
        }
    }
}
