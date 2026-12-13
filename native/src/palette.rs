//! 36 色板 + 「自定义颜色」弹窗。
//!
//! 换背景页的「纯色」和编排页的「背景颜色」读的是**同一份** `bg.solid`，
//! 所以两处选颜色本来就是同一件事 —— 这也是「编排不再是孤岛」的一半。
//! 36 格一眼能扫完，不用拖三个滑块去凑一个证件照蓝。

use crate::app::{ACCENT, CARD, LINE, MUTED};
use eframe::egui::{self, Color32, RichText, Vec2};

/// 6 列 × 6 行 = 36 色。
///
/// 第一行是证件照最高频的红 / 蓝 / 白（外加深红、深蓝、浅蓝），
/// 后面按「灰阶 → 蓝绿 → 暖色 → 粉紫 → 中性底色」分块，找颜色不用眼睛乱扫。
pub const PALETTE: [[u8; 3]; 36] = [
    // 证件照常用三色 + 深/浅变体
    [255, 0, 0],
    [67, 142, 219],
    [255, 255, 255],
    [200, 0, 0],
    [11, 76, 140],
    [214, 233, 251],
    // 灰阶
    [245, 245, 245],
    [217, 217, 217],
    [191, 191, 191],
    [140, 140, 140],
    [64, 64, 64],
    [0, 0, 0],
    // 蓝绿
    [110, 180, 240],
    [42, 166, 201],
    [0, 176, 192],
    [143, 217, 196],
    [58, 167, 109],
    [44, 110, 73],
    // 暖色
    [245, 152, 60],
    [245, 200, 76],
    [253, 243, 208],
    [245, 230, 204],
    [139, 94, 60],
    [78, 52, 46],
    // 粉紫
    [247, 182, 194],
    [224, 69, 123],
    [251, 227, 232],
    [142, 90, 200],
    [195, 177, 225],
    [230, 220, 245],
    // 中性 / 常用底色
    [232, 240, 248],
    [144, 164, 196],
    [250, 243, 232],
    [237, 232, 227],
    [234, 245, 234],
    [253, 251, 238],
];

/// 面板里内联的 12 个常用色（6 列 × 2 行）。
///
/// 36 格全铺在面板里太高，把下面的步骤全推出屏幕 —— 一共 12 个够日常用，
/// 要别的点「自定义…」，弹窗里才是完整 36 格。
pub const QUICK: [[u8; 3]; 12] = [
    // 证件照三主色 + 深浅变体
    [255, 0, 0],
    [67, 142, 219],
    [255, 255, 255],
    [214, 233, 251],
    [11, 76, 140],
    [245, 245, 245],
    // 绿 / 米 / 粉 / 紫 / 深灰
    [58, 167, 109],
    [234, 245, 234],
    [250, 243, 232],
    [247, 182, 194],
    [142, 90, 200],
    [64, 64, 64],
];

/// 浅色格子的描边（不然白格在白卡片上等于隐形）
const HAIR: Color32 = Color32::from_rgb(206, 211, 220);

pub fn to_c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// 接受 `#RRGGBB` / `RRGGBB` / `#RGB`，认不出来就返回 `None`。
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    let full = match t.len() {
        3 => format!(
            "{0}{0}{1}{1}{2}{2}",
            &t[0..1],
            &t[1..2],
            &t[2..3]
        ),
        6 => t.to_string(),
        _ => return None,
    };
    let r = u8::from_str_radix(&full[0..2], 16).ok()?;
    let g = u8::from_str_radix(&full[2..4], 16).ok()?;
    let b = u8::from_str_radix(&full[4..6], 16).ok()?;
    Some([r, g, b])
}

pub fn luma(c: [u8; 3]) -> u32 {
    (c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114) / 1000
}

/// 色块（单格）。返回点击响应。
fn cell_ui(ui: &mut egui::Ui, side: f32, c: [u8; 3], on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::click());
    let p = ui.painter().clone();
    let rr = egui::Rounding::same(5.0);
    p.rect_filled(rect.shrink(0.5), rr, to_c32(c));
    if on {
        // 选中：蓝框 + 内圈留白，深色浅色格子都看得见
        p.rect_stroke(rect.shrink(0.5), rr, egui::Stroke::new(2.0, ACCENT));
    } else if luma(c) > 230 {
        p.rect_stroke(rect.shrink(0.5), rr, egui::Stroke::new(1.0, HAIR));
    }
    if resp.hovered() {
        p.rect_stroke(
            rect.shrink(1.5),
            rr,
            egui::Stroke::new(1.5, ACCENT.gamma_multiply(0.55)),
        );
    }
    resp.on_hover_text(hex(c))
}

/// 一组色块排成网格。返回被点中的颜色。`cur` 用于画选中框。
pub fn grid_of(
    ui: &mut egui::Ui,
    id: &str,
    cols: usize,
    side: f32,
    cur: [u8; 3],
    list: &[[u8; 3]],
) -> Option<[u8; 3]> {
    let cols = cols.clamp(1, list.len());
    let mut picked = None;
    egui::Grid::new(id)
        .spacing(egui::vec2(6.0, 6.0))
        .show(ui, |ui| {
            for (i, c) in list.iter().enumerate() {
                if cell_ui(ui, side, *c, *c == cur).clicked() {
                    picked = Some(*c);
                }
                if (i + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
    picked
}

/// 完整 36 格（弹窗里用）。
pub fn grid(ui: &mut egui::Ui, id: &str, cols: usize, side: f32, cur: [u8; 3]) -> Option<[u8; 3]> {
    grid_of(ui, id, cols, side, cur, &PALETTE)
}

/// 面板内联的 12 个常用色（6 列 × 2 行）。
pub fn quick_grid(ui: &mut egui::Ui, id: &str, side: f32, cur: [u8; 3]) -> Option<[u8; 3]> {
    grid_of(ui, id, 6, side, cur, &QUICK)
}

/// 「自定义颜色」弹窗：36 格大色板 + RGB 滑块 + 十六进制输入。
///
/// 直接在 `cur` 上改，返回 true 表示颜色变了。`open` 由外部持有，
/// 点右上角 × 或「关闭」都会写回 false。
pub fn window(ctx: &egui::Context, open: &mut bool, cur: &mut [u8; 3], title: &str) -> bool {
    if !*open {
        return false;
    }
    let before = *cur;
    let mut win_open = true;
    let mut hexbuf = hex(*cur);

    egui::Window::new(title)
        .open(&mut win_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(CARD)
                .stroke(egui::Stroke::new(1.0, LINE))
                .rounding(egui::Rounding::same(12.0)),
        )
        .show(ctx, |ui| {
            ui.set_width(300.0);

            // 36 格，一格 38px —— 够大，点得准
            if let Some(c) = grid(ui, "palette_win_grid", 6, 38.0, *cur) {
                *cur = c;
            }

            ui.add_space(10.0);
            ui.label(RichText::new("精细调整").size(11.5).color(MUTED));
            ui.add_space(2.0);
            for (label, idx) in [("R", 0usize), ("G", 1), ("B", 2)] {
                let mut v = cur[idx] as f32;
                if ui
                    .add(
                        egui::Slider::new(&mut v, 0.0..=255.0)
                            .text(label)
                            .integer(),
                    )
                    .changed()
                {
                    cur[idx] = v.round().clamp(0.0, 255.0) as u8;
                }
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("十六进制").size(11.5).color(MUTED));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut hexbuf)
                        .desired_width(96.0)
                        .font(egui::TextStyle::Monospace),
                );
                if r.changed() {
                    if let Some(c) = parse_hex(&hexbuf) {
                        *cur = c;
                    }
                }
                // 色块预览：一眼确认选出来的是什么
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(52.0, 22.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, egui::Rounding::same(5.0), to_c32(*cur));
                ui.painter().rect_stroke(
                    rect,
                    egui::Rounding::same(5.0),
                    egui::Stroke::new(1.0, HAIR),
                );
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(hex(*cur)).size(11.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("完成").size(12.5).color(Color32::WHITE))
                                .fill(ACCENT)
                                .stroke(egui::Stroke::NONE)
                                .rounding(egui::Rounding::same(6.0))
                                .min_size(Vec2::new(64.0, 28.0)),
                        )
                        .clicked()
                    {
                        *open = false;
                    }
                });
            });
        });

    if !win_open {
        *open = false;
    }
    before != *cur
}
