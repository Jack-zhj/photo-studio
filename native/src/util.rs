use eframe::egui::{self, TextureHandle};
use image::{ImageEncoder, RgbaImage};
use std::path::Path;

/// 上传/更新一张纹理，复用同一个 handle 避免纹理泄漏。
pub fn upload(ctx: &egui::Context, slot: &mut Option<TextureHandle>, img: &RgbaImage) {
    let data = egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    );
    match slot {
        Some(handle) => handle.set(data, egui::TextureOptions::LINEAR),
        None => *slot = Some(ctx.load_texture("photo", data, egui::TextureOptions::LINEAR)),
    }
}

/// 从系统字体里装一份中文字体。找不到就保持 egui 默认字体（中文会显示为方块）。
pub fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\msyhl.ttc",
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let mut fonts = egui::FontDefinitions::default();
        let mut data = egui::FontData::from_owned(bytes);
        data.index = 0;
        fonts.font_data.insert("cjk".to_owned(), data);

        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "cjk".to_owned());
        }
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.push("cjk".to_owned());
        }
        ctx.set_fonts(fonts);
        return;
    }
}

/// 应用图标（标题栏 / 任务栏）。编译期把 PNG 打进 exe。
///
/// 与 exe 资源里的图标同源，都出自 `python scripts/make_icons.py`；
/// 那个脚本只跑一次，之后这里只引用文件，不再重画。
pub fn load_icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../../assets/icons/photostudio-256.png");
    let img = image::load_from_memory(PNG).ok()?.to_rgba8();
    Some(egui::IconData {
        rgba: img.as_raw().clone(),
        width: img.width(),
        height: img.height(),
    })
}

/// 按扩展名保存。jpg 走质量编码，其余按原样无损写出（PNG 保留 alpha）。
pub fn save_img(img: &RgbaImage, path: &Path, quality: u8) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();

    if ext == "jpg" || ext == "jpeg" {
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        let file = std::fs::File::create(path).map_err(|e| format!("创建文件失败: {e}"))?;
        let mut writer = std::io::BufWriter::new(file);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality.clamp(1, 100))
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("JPEG 编码失败: {e}"))?;
        return Ok(());
    }

    img.save(path).map_err(|e| format!("保存失败: {e}"))
}

/// 把蒙版画成灰度图，用于「显示蒙版」预览。
pub fn matte_preview(w: u32, h: u32, alpha: &[u8]) -> RgbaImage {
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let a = alpha.get(i).copied().unwrap_or(0);
            // 保留区偏白、剔除区偏暗红，比纯灰度更容易看清边缘
            let px = if a > 128 {
                image::Rgba([a, a, a, 255])
            } else {
                image::Rgba([a / 3, 0, 0, 255])
            };
            out.put_pixel(x, y, px);
        }
    }
    out
}

/// 缩略图：等比缩到最长边不超过 max_dim。
pub fn shrink(img: &RgbaImage, max_dim: u32) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);
    if longest <= max_dim {
        return img.clone();
    }
    let scale = max_dim as f32 / longest as f32;
    image::imageops::resize(
        img,
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
        image::imageops::FilterType::Triangle,
    )
}

pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(
        egui::RichText::new(title)
            .size(12.0)
            .strong()
            .color(crate::app::INK),
    );
    ui.add_space(4.0);
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(11.0)
            .color(crate::app::MUTED),
    );
}
