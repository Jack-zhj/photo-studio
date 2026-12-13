use crate::app::{
    template, BgKind, PaletteTarget, PhotoStudio, ACCENT, ACCENT_SOFT, CARD, INK, LINE, MUTED,
};
use crate::palette;
use crate::util::{hint, section};
use eframe::egui::{self, Color32, RichText};

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).size(15.0).strong().color(INK));
    ui.add_space(4.0);
}

fn sl(ui: &mut egui::Ui, v: &mut f32, r: std::ops::RangeInclusive<f32>, text: &str) -> bool {
    ui.add(egui::Slider::new(v, r).text(text)).changed()
}

/// 拖动中不重排（每帧重算整页会卡），松手或直接输入才应用。
fn settle(resp: &egui::Response) -> bool {
    (resp.changed() && !resp.dragged()) || resp.drag_stopped()
}

// ---------------------------------------------------------------------------
// 通用控件（照截图的浅色风格：白卡片 + 编号步骤 + 大按钮）
// ---------------------------------------------------------------------------

/// 实心主按钮：蓝底白字。
pub fn primary(ui: &mut egui::Ui, text: &str, w: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0).color(Color32::WHITE))
            .fill(ACCENT)
            .stroke(egui::Stroke::NONE)
            .rounding(egui::Rounding::same(8.0))
            .min_size(egui::vec2(w, 34.0)),
    )
}

/// 描边按钮：白底黑字。
pub fn ghost(ui: &mut egui::Ui, text: &str, w: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0).color(INK))
            .fill(CARD)
            .stroke(egui::Stroke::new(1.0, LINE))
            .rounding(egui::Rounding::same(8.0))
            .min_size(egui::vec2(w, 34.0)),
    )
}

/// 白卡片：圆角 12、细边框、内边距。
fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    egui::Frame::none()
        .fill(CARD)
        .stroke(egui::Stroke::new(1.0, LINE))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin::symmetric(12.0, 11.0))
        .show(ui, |ui| {
            ui.set_width((w - 26.0).max(140.0));
            add(ui);
        });
    ui.add_space(8.0);
}

/// 步骤标题：浅蓝圆圈里的序号 + 深色标题。
fn step(ui: &mut egui::Ui, num: u8, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 9.0, ACCENT_SOFT);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            num.to_string(),
            egui::FontId::proportional(11.0),
            ACCENT,
        );
        ui.add_space(2.0);
        ui.label(RichText::new(text).size(13.0).strong().color(INK));
    });
    ui.add_space(9.0);
}

/// 两行文字的选项按钮（尺寸那种：上面「1寸」，下面「25×35 mm」）。
fn tile2(ui: &mut egui::Ui, w: f32, label: &str, sub: &str, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 46.0), egui::Sense::click());
    let p = ui.painter();
    let stroke = if active {
        egui::Stroke::new(1.5, ACCENT)
    } else {
        egui::Stroke::new(1.0, LINE)
    };
    let fill = if active {
        ACCENT_SOFT
    } else if resp.hovered() {
        Color32::from_rgb(248, 250, 253)
    } else {
        CARD
    };
    p.rect(rect, egui::Rounding::same(8.0), fill, stroke);
    p.text(
        egui::pos2(rect.center().x, rect.center().y - 8.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if active { ACCENT } else { INK },
    );
    p.text(
        egui::pos2(rect.center().x, rect.center().y + 9.5),
        egui::Align2::CENTER_CENTER,
        sub,
        egui::FontId::proportional(10.5),
        if active {
            Color32::from_rgb(96, 140, 220)
        } else {
            MUTED
        },
    );
    resp
}

/// 「保留原图」色块：白底 + 一道红斜线，表示不换底。
fn keep_tile(ui: &mut egui::Ui, w: f32, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 52.0), egui::Sense::click());
    let p = ui.painter();
    let chip = egui::Rect::from_min_size(
        egui::pos2(rect.center().x - 15.0, rect.min.y + 1.0),
        egui::vec2(30.0, 30.0),
    );
    let stroke = if active {
        egui::Stroke::new(2.0, ACCENT)
    } else {
        egui::Stroke::new(1.0, LINE)
    };
    p.rect(chip, egui::Rounding::same(7.0), Color32::WHITE, stroke);
    p.line_segment(
        [
            chip.left_bottom() + egui::vec2(4.0, -4.0),
            chip.right_top() + egui::vec2(-4.0, 4.0),
        ],
        egui::Stroke::new(1.5, Color32::from_rgb(190, 80, 80)),
    );
    p.text(
        egui::pos2(rect.center().x, rect.max.y - 9.0),
        egui::Align2::CENTER_CENTER,
        "原图",
        egui::FontId::proportional(10.5),
        if active { ACCENT } else { MUTED },
    );
    resp
}

/// 选项大按钮（截图里那排「4 张 · 2×2」）。
fn tile(ui: &mut egui::Ui, w: f32, label: &str, active: bool) -> egui::Response {
    let text = if active {
        RichText::new(label).size(13.0).strong().color(ACCENT)
    } else {
        RichText::new(label).size(13.0).color(INK)
    };
    ui.add(
        egui::Button::new(text)
            .fill(if active { ACCENT_SOFT } else { CARD })
            .stroke(if active {
                egui::Stroke::new(1.5, ACCENT)
            } else {
                egui::Stroke::new(1.0, LINE)
            })
            .rounding(egui::Rounding::same(8.0))
            .min_size(egui::vec2(w, 34.0)),
    )
}

// ---------------------------------------------------------------------------
// 修图
// ---------------------------------------------------------------------------

pub fn retouch(ui: &mut egui::Ui, app: &mut PhotoStudio) {
    title(ui, "修图");
    if app.doc.is_none() {
        hint(ui, "先打开一张照片");
    }
    let mut changed = false;

    hint(ui, "这里的参数会带进「编排」：批量出片不用一张张重调");
    section(ui, "影调");
    {
        let a = &mut app.adjust;
        changed |= sl(ui, &mut a.exposure, -2.0..=2.0, "曝光");
        changed |= sl(ui, &mut a.contrast, -100.0..=100.0, "对比度");
        changed |= sl(ui, &mut a.highlights, -100.0..=100.0, "高光");
        changed |= sl(ui, &mut a.shadows, -100.0..=100.0, "阴影");
    }

    section(ui, "色彩");
    {
        let a = &mut app.adjust;
        changed |= sl(ui, &mut a.saturation, -100.0..=100.0, "饱和度");
        changed |= sl(ui, &mut a.vibrance, -100.0..=100.0, "自然饱和");
        changed |= sl(ui, &mut a.temperature, -100.0..=100.0, "色温");
        changed |= sl(ui, &mut a.tint, -100.0..=100.0, "色调");
    }

    section(ui, "质感");
    {
        let a = &mut app.adjust;
        changed |= sl(ui, &mut a.smooth, 0.0..=100.0, "磨皮");
        changed |= sl(ui, &mut a.sharpen, 0.0..=100.0, "锐化");
        changed |= sl(ui, &mut a.vignette, 0.0..=100.0, "暗角");
    }
    if app.adjust.smooth > 0.0 {
        hint(ui, "有蒙版时磨皮只作用于主体，背景不会被糊掉");
    }

    section(ui, "几何");
    ui.horizontal(|ui| {
        if ui.button("旋转 90°").clicked() {
            app.rotate_cw();
        }
        if ui.button("水平翻转").clicked() {
            app.flip_h();
        }
        if ui.button("垂直翻转").clicked() {
            app.flip_v();
        }
    });

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if ui.button("重置全部").clicked() {
            app.adjust = Default::default();
            changed = true;
        }
        if ui.button("导出").clicked() {
            app.export();
        }
    });

    if changed {
        app.dirty = true;
        // 编排页读的是同一份 adjust，所以这里一动，照片池也要跟上
        app.touch_adjust();
    }
}

// ---------------------------------------------------------------------------
// 换背景
// ---------------------------------------------------------------------------

pub fn background(ui: &mut egui::Ui, app: &mut PhotoStudio) {
    title(ui, "换背景");
    if app.doc.is_none() {
        hint(ui, "先打开一张照片");
        return;
    }
    let mut dirty = false;
    let mut want_matte = false;

    // ---------------- 背景方案：最常用的事放最上面 ----------------
    // 以前这儿先摆「抠图 + 三个滑块 + 画笔」，一屏全被工具占满，
    // 真正要选的「背景方案」得滚下去才看得见 —— 顺序本身就让人以为功能很复杂。
    section(ui, "背景方案");
    let mains = [
        (BgKind::Keep, "原背景"),
        (BgKind::Transparent, "透明"),
        (BgKind::Solid, "纯色"),
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let bw = ((ui.available_width() - 12.0) / 3.0).max(56.0);
        for (kind, label) in mains {
            if tile(ui, bw, label, app.bg.kind == kind).clicked() {
                app.bg.kind = kind;
                dirty = true;
                if kind != BgKind::Keep && app.matte.is_none() && !app.matte_computing {
                    want_matte = true;
                }
            }
        }
    });
    if want_matte {
        app.auto_matte();
    }

    // 纯色：12 个常用色直接铺在这儿 —— 点一下就有变化。
    // 这个值同时是编排页的「背景颜色」，两边同一个数。
    if app.bg.kind == BgKind::Solid {
        ui.add_space(8.0);
        if let Some(c) = palette::quick_grid(ui, "bg_solid_quick", 24.0, app.bg.solid) {
            app.bg.solid = c;
            dirty = true;
            app.pool_sync = true;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, egui::Rounding::same(5.0), palette::to_c32(app.bg.solid));
            ui.painter()
                .rect_stroke(rect, egui::Rounding::same(5.0), egui::Stroke::new(1.0, LINE));
            ui.label(RichText::new(palette::hex(app.bg.solid)).size(11.0).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost(ui, "自定义…", 76.0).clicked() {
                    app.palette_target = PaletteTarget::Solid;
                    app.palette_open = true;
                }
            });
        });
        hint(ui, "点「自定义…」有 36 色色板，也能直接填 RGB / 十六进制");
    }
    if app.bg.kind == BgKind::Transparent {
        hint(ui, "导出时请选 PNG，JPEG 不支持透明通道");
    }

    // 效果类方案收进「更多」，默认折叠，不占主视线
    egui::CollapsingHeader::new(
        RichText::new("更多：渐变 / 虚化 / 背景图").size(11.5).color(MUTED),
    )
    .default_open(matches!(
        app.bg.kind,
        BgKind::Gradient | BgKind::Blur | BgKind::Image
    ))
    .show(ui, |ui| {
        let mut want = false;
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (BgKind::Gradient, "渐变"),
                (BgKind::Blur, "虚化"),
                (BgKind::Image, "背景图"),
            ] {
                if ui.selectable_label(app.bg.kind == kind, label).clicked() {
                    app.bg.kind = kind;
                    dirty = true;
                    if app.matte.is_none() && !app.matte_computing {
                        want = true;
                    }
                }
            }
        });
        if want {
            app.auto_matte();
        }

        match app.bg.kind {
            BgKind::Gradient => {
                ui.horizontal(|ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
                    ui.painter().rect(
                        rect,
                        egui::Rounding::same(6.0),
                        palette::to_c32(app.bg.from),
                        egui::Stroke::new(1.0, LINE),
                    );
                    if resp.on_hover_text("起点颜色：点一下打开色板").clicked() {
                        app.palette_target = PaletteTarget::From;
                        app.palette_open = true;
                    }
                    let (rect2, resp2) =
                        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
                    ui.painter().rect(
                        rect2,
                        egui::Rounding::same(6.0),
                        palette::to_c32(app.bg.to),
                        egui::Stroke::new(1.0, LINE),
                    );
                    if resp2.on_hover_text("终点颜色：点一下打开色板").clicked() {
                        app.palette_target = PaletteTarget::To;
                        app.palette_open = true;
                    }
                    hint(ui, "点色块换色");
                });
                if ui
                    .add(egui::Slider::new(&mut app.bg.angle, 0.0..=360.0).text("角度"))
                    .changed()
                {
                    dirty = true;
                }
            }
            BgKind::Blur => {
                if ui
                    .add(egui::Slider::new(&mut app.bg.sigma, 1.0..=60.0).text("虚化强度"))
                    .changed()
                {
                    dirty = true;
                }
            }
            BgKind::Image => {
                ui.horizontal(|ui| {
                    if ui.button("选择背景图").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("图片", &["jpg", "jpeg", "png", "webp", "bmp"])
                            .pick_file()
                        {
                            app.bg.path = p.to_string_lossy().to_string();
                            dirty = true;
                        }
                    }
                    if !app.bg.path.is_empty() {
                        hint(ui, "已选择");
                    }
                });
                if ui
                    .add(egui::Slider::new(&mut app.bg.img_blur, 0.0..=40.0).text("背景虚化"))
                    .changed()
                {
                    dirty = true;
                }
            }
            _ => {}
        }
    });

    // ---------------- 抠图：一行按钮 + 一句话状态 ----------------
    section(ui, "抠图");
    let busy = app.matte_computing;
    ui.horizontal(|ui| {
        let label = if busy { "抠图中…" } else { "重新抠图" };
        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
            app.auto_matte();
        }
        if app.matte.is_some() && !busy && ui.button("清除蒙版").clicked() {
            app.clear_matte();
        }
        if ui.checkbox(&mut app.show_matte, "看蒙版").changed() {
            app.dirty = true;
        }
    });

    let (dot, text, color) = if app.matte_computing {
        ("●", "正在计算蒙版…", Color32::from_rgb(255, 196, 92))
    } else if app.matte.is_some() {
        (
            "●",
            "已就绪：改颜色、拖滑块都会实时重算",
            Color32::from_rgb(120, 210, 140),
        )
    } else {
        (
            "○",
            "还没有蒙版 —— 选背景方案会自动抠一次",
            Color32::from_rgb(150, 155, 168),
        )
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(dot).color(color).size(11.0));
        ui.label(RichText::new(text).color(color).size(11.5));
    });

    // ---------------- 精细调节（默认折叠） ----------------
    egui::CollapsingHeader::new(
        RichText::new("精细调节：容差 / 边缘 / 羽化 / 清理杂点")
            .size(11.5)
            .color(MUTED),
    )
    .default_open(false)
    .show(ui, |ui| {
        let has_matte = app.matte.is_some();
        let mut redo = false;
        {
            let o = &mut app.matte_opts;
            let r1 = ui.add(egui::Slider::new(&mut o.tolerance, 0.0..=100.0).text("容差"));
            let r2 = ui.add(egui::Slider::new(&mut o.edge, -30.0..=30.0).text("收缩/扩张"));
            let r3 = ui.add(egui::Slider::new(&mut o.feather, 0.0..=100.0).text("羽化"));
            // 拖动过程中就要跟着变（以前只在松手时重算，看着像"没反应"）。
            // 蒙版在后台线程算、旧任务自动丢弃，所以连续拖动不会卡界面。
            for r in [r1, r2, r3] {
                if r.changed() && has_matte {
                    redo = true;
                }
            }
        }
        if redo {
            app.auto_matte();
        }
        if ui
            .checkbox(&mut app.matte_opts.clean, "清理杂点（去残留斑点）")
            .changed()
            && has_matte
        {
            app.auto_matte();
        }
        hint(ui, "这套参数「编排」页抠图也在用，改一次两边一致");
    });

    // ---------------- 修边画笔（默认折叠） ----------------
    egui::CollapsingHeader::new(RichText::new("修边画笔").size(11.5).color(MUTED))
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.brush_fg, true, "保留主体");
                ui.selectable_value(&mut app.brush_fg, false, "剔除背景");
            });
            ui.add(egui::Slider::new(&mut app.brush_r, 0.5..=20.0).text("笔刷大小 %"));
            ui.add(egui::Slider::new(&mut app.brush_hard, 0.0..=1.0).text("边缘硬度"));
            hint(ui, "在画布上按住左键涂抹，可修掉残留或补回主体");
        });

    ui.add_space(14.0);
    if ui.button("导出").clicked() {
        app.export();
    }
    if dirty {
        app.dirty = true;
    }
}

// ---------------------------------------------------------------------------
// 编排
// ---------------------------------------------------------------------------

const PAPERS: [(&str, &str, f32, f32); 5] = [
    ("A4", "A4  210×297", 210.0, 297.0),
    ("A5", "A5  148×210", 148.0, 210.0),
    ("B5", "B5  176×250", 176.0, 250.0),
    ("6R", "6 寸  102×152", 102.0, 152.0),
    ("SQ", "方形  200×200", 200.0, 200.0),
];

pub fn layout_panel(ui: &mut egui::Ui, app: &mut PhotoStudio) {
    let mut dirty = false;

    // 顶部「管线状态」：一行小字 + 左边一道蓝条，不占地方
    {
        let mut bits: Vec<String> = Vec::new();
        bits.push(match app.pool_bg() {
            Some(c) => format!("{} 底色", palette::hex(c)),
            None => "原图背景".to_string(),
        });
        let a = &app.adjust;
        if a.exposure != 0.0 {
            bits.push(format!("亮度 {:+.1}", a.exposure));
        }
        if a.contrast != 0.0 {
            bits.push(format!("对比 {:+.0}", a.contrast));
        }
        if a.saturation != 0.0 {
            bits.push(format!("饱和 {:+.0}", a.saturation));
        }
        if a.temperature != 0.0 {
            bits.push(format!("色温 {:+.0}", a.temperature));
        }
        if a.smooth > 0.0 {
            bits.push(format!("磨皮 {:.0}", a.smooth));
        }
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, egui::Rounding::same(2.0), ACCENT);
            ui.label(
                RichText::new(format!("已联动 · {}", bits.join(" · ")))
                    .size(11.0)
                    .color(Color32::from_rgb(70, 110, 190)),
            );
        });
        ui.add_space(8.0);
    }

    // ---------------- ① 选择照片 ----------------
    card(ui, |ui| {
        step(ui, 1, "选择照片");
        let n = app.pool.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if primary(ui, "添加照片", 96.0).clicked() {
                app.pick_pool();
            }
            if n > 0 {
                if ghost(ui, "重填", 60.0)
                    .on_hover_text("把照片池按顺序重新填进所有格子")
                    .clicked()
                {
                    app.auto_fill();
                    dirty = true;
                }
                if ghost(ui, "清空", 60.0).clicked() {
                    app.cancel_id_bg();
                    app.pool.clear();
                    app.pool_map.clear();
                    app.pool_orig.clear();
                    app.pool_matte.clear();
                    for c in app.layout.cells.iter_mut() {
                        c.image.clear();
                    }
                    dirty = true;
                }
            }
            ui.label(
                RichText::new(if n == 0 {
                    "可一次多选".to_string()
                } else {
                    format!("{n} 张")
                })
                .size(11.5)
                .color(MUTED),
            );
        });
        if n > 0 {
            ui.add_space(8.0);
            dirty |= pool_strip(ui, app);
        }
    });

    // ---------------- ② 背景颜色（和「换背景」页同一个值） ----------------
    card(ui, |ui| {
        step(ui, 2, "背景颜色");
        let cur = app.pool_bg();
        let mut pick: Option<Option<[u8; 3]>> = None;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if keep_tile(ui, 58.0, cur.is_none())
                .on_hover_text("不抠图，用照片自带的背景")
                .clicked()
            {
                pick = Some(None);
            }
            // 当前底色：一块大色块 + 十六进制 + 自定义入口，就一行。
            // 原图态故意用灰块 + 斜杠，不显示 bg.solid —— 否则看着像"已经换成了"
            let shown = cur.unwrap_or([232, 234, 239]);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
            let p = ui.painter();
            let rr = egui::Rounding::same(7.0);
            p.rect_filled(rect, rr, palette::to_c32(shown));
            p.rect_stroke(rect, rr, egui::Stroke::new(1.0, LINE));
            if cur.is_none() {
                // 原图状态下打个斜杠，别让人以为已经换成了这个颜色
                p.line_segment(
                    [
                        rect.left_bottom() + egui::vec2(5.0, -5.0),
                        rect.right_top() + egui::vec2(-5.0, 5.0),
                    ],
                    egui::Stroke::new(1.5, Color32::from_rgb(190, 80, 80)),
                );
            }
            ui.label(
                RichText::new(match cur {
                    Some(c) => palette::hex(c),
                    None => "原图".to_string(),
                })
                .size(11.0)
                .color(MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost(ui, "自定义…", 72.0).clicked() {
                    app.palette_target = PaletteTarget::Solid;
                    app.palette_open = true;
                }
            });
        });

        ui.add_space(8.0);
        // 常用 12 色：点一下 = 换底色 + 立刻重排（和换背景页共用一份颜色）
        if let Some(c) = palette::quick_grid(ui, "layout_bg_quick", 24.0, cur.unwrap_or(app.bg.solid))
        {
            pick = Some(Some(c));
        }

        if let Some(p) = pick {
            match p {
                None => {
                    app.pool_bg_on = false;
                    app.repaint_pool();
                }
                Some(c) => {
                    app.bg.kind = BgKind::Solid;
                    app.bg.solid = c;
                    app.pool_bg_on = true;
                    app.repaint_pool();
                }
            }
            dirty = true;
        }

        if app.pool_bg_busy {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spinner();
                let done = app.pool_bg_progress();
                let total = app.pool_bg_total;
                let txt = if total > 0 {
                    format!("正在逐张处理 {done}/{total}…（换颜色会立刻切过去）")
                } else {
                    "正在逐张处理…".to_string()
                };
                hint(ui, &txt);
            });
        } else {
            ui.add_space(4.0);
            hint(ui, "选颜色即抠图换底；与「换背景」页选的是同一个颜色");
        }
    });

    // ---------------- ③ 统一修图（与「修图」页同一份参数） ----------------
    card(ui, |ui| {
        step(ui, 3, "统一修图");
        let mut touched = false;
        {
            // 只放三个最常用的：放五个滑块，整个面板得往下滚才能看到张数
            let a = &mut app.adjust;
            touched |= sl(ui, &mut a.exposure, -2.0..=2.0, "亮度");
            touched |= sl(ui, &mut a.contrast, -100.0..=100.0, "对比度");
            touched |= sl(ui, &mut a.saturation, -100.0..=100.0, "饱和度");
        }
        if touched {
            app.touch_adjust();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ghost(ui, "全部还原", 84.0)
                .on_hover_text("把这一组滑块退回默认")
                .clicked()
            {
                app.adjust = Default::default();
                app.touch_adjust();
            }
            // 选中格 → 送到修图页精修，回来效果照样进排版
            let picked = app
                .layout
                .cells
                .get(app.sel_cell)
                .map(|c| c.image.clone())
                .unwrap_or_default();
            let can = !picked.is_empty() && app.pool.iter().any(|p| p.id == picked);
            if ui
                .add_enabled(
                    can,
                    egui::Button::new(egui::RichText::new("精修这一张").size(13.0).color(INK))
                        .fill(CARD)
                        .stroke(egui::Stroke::new(1.0, LINE))
                        .rounding(egui::Rounding::same(8.0))
                        .min_size(egui::vec2(96.0, 34.0)),
                )
                .on_hover_text("把选中这张送到「修图」页细调；回到编排页时效果自动应用")
                .clicked()
            {
                app.load(std::path::PathBuf::from(&picked));
                app.mode = crate::app::Mode::Retouch;
            }
        });
        hint(
            ui,
            "就是「修图」页那一组滑块：色温、磨皮等更细的在那边调，这里同样生效",
        );
    });

    // ---------------- ④ 照片尺寸 ----------------
    card(ui, |ui| {
        step(ui, 4, "照片尺寸");
        let cur = app.id_size_idx;
        let mut pick: Option<usize> = None;
        let gap = 8.0;
        let tw = ((ui.available_width() - gap) * 0.5).max(96.0);
        egui::Grid::new("size_grid")
            .num_columns(2)
            .spacing([gap, gap])
            .show(ui, |ui| {
                for (i, (name, w, h)) in crate::app::ID_SIZES.iter().enumerate() {
                    let sub = format!("{w:.0}×{h:.0} mm");
                    if tile2(ui, tw, name, &sub, cur == i).clicked() {
                        pick = Some(i);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        if let Some(i) = pick {
            app.id_size_idx = i;
            // 尺寸变了必须重排：张数/列数照旧，格子换成新尺寸
            let n = app.layout.cells.len().max(1);
            match (app.layout_auto, app.layout_cols) {
                (true, _) => app.build_auto_sheet(),
                (false, Some(cols)) => app.build_preset(n, cols),
                (false, None) => app.build_auto_sheet(),
            }
            dirty = true;
        }
        ui.add_space(4.0);
        let (w, h) = app.id_size();
        hint(
            ui,
            &format!("按 {w:.0}×{h:.0} mm 真实尺寸出片，张数只决定排几行几列"),
        );
    });

    // ---------------- ⑤ A4 排版张数 ----------------
    card(ui, |ui| {
        step(ui, 5, "A4 排版张数");
        let cur = app.layout.cells.len();
        let auto = app.layout_auto;
        let gap = 8.0;
        let tw = ((ui.available_width() - gap) * 0.5).max(96.0);

        let mut pick_auto = false;
        let mut pick_preset: Option<(usize, usize)> = None;
        egui::Grid::new("preset_grid")
            .num_columns(2)
            .spacing([gap, gap])
            .show(ui, |ui| {
                if tile(ui, tw, "自动铺满", auto)
                    .on_hover_text("按当前照片尺寸算 A4 最多能放几张，整张纸铺满")
                    .clicked()
                {
                    pick_auto = true;
                }
                for (i, (n, cols, grid)) in crate::app::PRESETS.iter().enumerate() {
                    let label = format!("{n} 张 · {grid}");
                    let active = cur == *n && app.layout_cols == Some(*cols) && !auto;
                    let rows = n.div_ceil(*cols);
                    if tile(ui, tw, &label, active)
                        .on_hover_text(format!("A4 竖版 · {cols} 列 × {rows} 行"))
                        .clicked()
                    {
                        pick_preset = Some((*n, *cols));
                    }
                    // 「自动铺满」占第 1 格，所以 PRESETS 的偶数项收尾换行
                    if i % 2 == 0 {
                        ui.end_row();
                    }
                }
            });
        if pick_auto {
            app.build_auto_sheet();
            dirty = true;
        }
        if let Some((n, cols)) = pick_preset {
            app.build_preset(n, cols);
            dirty = true;
        }

        ui.add_space(4.0);
        let (cols, rows) = grid_dims(app);
        let (w, h) = app.id_size();
        hint(
            ui,
            &format!(
                "当前：{} 张 · {cols} 列 × {rows} 行 · 单张 {w:.0}×{h:.0} mm",
                app.layout.cells.len()
            ),
        );
    });

    // ---------------- ⑥ 构图微调 ----------------
    card(ui, |ui| {
        step(ui, 6, "构图微调");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let bw = 34.0;
            if ghost(ui, "−", bw)
                .on_hover_text("选中格缩小 0.5 mm")
                .clicked()
            {
                app.nudge(0.0, 0.0, -0.5);
                dirty = true;
            }
            for (label, dx, dy, tip) in [
                ("→", 0.5, 0.0, "右移 0.5 mm"),
                ("←", -0.5, 0.0, "左移 0.5 mm"),
                ("↑", 0.0, -0.5, "上移 0.5 mm"),
                ("↓", 0.0, 0.5, "下移 0.5 mm"),
            ] {
                if ghost(ui, label, bw).on_hover_text(tip).clicked() {
                    app.nudge(dx, dy, 0.0);
                    dirty = true;
                }
            }
            if ghost(ui, "复位", 56.0)
                .on_hover_text("按网格重新排一次，清掉所有微调")
                .clicked()
            {
                app.relayout();
                dirty = true;
            }
        });
        ui.add_space(4.0);
        hint(ui, "先点某张缩略图选定格子，再用箭头挪它");
    });

    // ---------------- 更多设置（默认收起） ----------------
    egui::CollapsingHeader::new(
        RichText::new("更多设置：纸张 / 间距 / 单格样式 / 快速版式")
            .size(12.0)
            .color(MUTED),
    )
    .default_open(false)
    .show(ui, |ui| {
        section(ui, "纸张");
        let current = PAPERS
            .iter()
            .find(|(_, _, w, h)| {
                (*w - app.layout.paper_w).abs() < 0.5 && (*h - app.layout.paper_h).abs() < 0.5
            })
            .map(|(_, label, _, _)| *label)
            .unwrap_or("自定义");
        let mut pick: Option<(&str, f32, f32)> = None;
        egui::ComboBox::from_id_source("paper")
            .selected_text(current)
            .width(180.0)
            .show_ui(ui, |ui| {
                for (kind, label, w, h) in PAPERS {
                    if ui.selectable_label(false, label).clicked() {
                        pick = Some((kind, w, h));
                    }
                }
            });
        if let Some((_, w, h)) = pick {
            app.layout.paper_w = w;
            app.layout.paper_h = h;
            app.relayout();
            dirty = true;
        }

        let mut regrid = false;
        ui.horizontal(|ui| {
            let r1 = ui.add(
                egui::DragValue::new(&mut app.layout.paper_w)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            let r2 = ui.add(
                egui::DragValue::new(&mut app.layout.paper_h)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            if settle(&r1) || settle(&r2) {
                regrid = true;
            }
        });
        if regrid {
            app.relayout();
            dirty = true;
        }
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::DragValue::new(&mut app.layout.dpi)
                        .range(72.0..=600.0)
                        .suffix(" dpi"),
                )
                .changed()
            {
                // dpi 只影响导出，预览固定低 dpi
            }
            let px_w = (app.layout.paper_w / 25.4 * app.layout.dpi).round() as i64;
            let px_h = (app.layout.paper_h / 25.4 * app.layout.dpi).round() as i64;
            hint(ui, &format!("导出 {px_w}×{px_h} px"));
        });
        ui.horizontal(|ui| {
            ui.label("底色");
            if ui
                .color_edit_button_srgb(&mut app.layout.background)
                .changed()
            {
                dirty = true;
            }
        });
        let gap_resp = ui.add(egui::Slider::new(&mut app.layout_gap, 0.0..=20.0).text("间距"));
        if settle(&gap_resp) {
            app.relayout();
            dirty = true;
        }

        section(ui, "快速版式");
        let kinds = [
            ("single", "单图"),
            ("v2", "上下"),
            ("h2", "左右"),
            ("hero", "一大两小"),
        ];
        let mut apply: Option<&str> = None;
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in kinds {
                if ui.button(label).clicked() {
                    apply = Some(kind);
                }
            }
        });
        if let Some(kind) = apply {
            app.layout.cells = template(kind, app.layout.paper_w, app.layout.paper_h);
            app.sel_cell = 0;
            app.auto_fill();
            dirty = true;
        }

        section(ui, "自定义张数");
        ui.horizontal(|ui| {
            let mut n = app.layout.cells.len() as u32;
            let r = ui.add(
                egui::DragValue::new(&mut n)
                    .range(1..=400)
                    .prefix("张数 ")
                    .suffix(" 张"),
            );
            if settle(&r) {
                // 列数沿用当前网格：自动铺满时 layout_cols 有值，兜底再从坐标反推
                let cols = app.layout_cols.unwrap_or_else(|| grid_dims(app).0).max(1);
                app.build_preset(n as usize, cols);
                dirty = true;
            }
            let (w, h) = app.id_size();
            hint(ui, &format!("{w:.0}×{h:.0} mm"));
        });

        section(ui, "单格样式");
        if app.layout.cells.is_empty() {
            hint(ui, "当前版式没有格子");
        } else {
            if app.sel_cell >= app.layout.cells.len() {
                app.sel_cell = app.layout.cells.len() - 1;
            }
            ui.horizontal_wrapped(|ui| {
                for i in 0..app.layout.cells.len() {
                    if ui
                        .selectable_label(app.sel_cell == i, format!("{}", i + 1))
                        .clicked()
                    {
                        app.sel_cell = i;
                    }
                }
            });

            let idx = app.sel_cell;
            let mut clear = false;
            if let Some(cell) = app.layout.cells.get_mut(idx) {
                dirty |= ui
                    .add(egui::Slider::new(&mut cell.rotation, -45.0..=45.0).text("旋转"))
                    .changed();
                dirty |= ui
                    .add(egui::Slider::new(&mut cell.radius, 0.0..=20.0).text("圆角"))
                    .changed();
                dirty |= ui
                    .add(egui::Slider::new(&mut cell.border, 0.0..=10.0).text("白边"))
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("填充");
                    let cover = cell.fit != "contain";
                    if ui.selectable_label(cover, "裁切铺满").clicked() {
                        cell.fit = "cover".to_string();
                        dirty = true;
                    }
                    if ui.selectable_label(!cover, "完整留白").clicked() {
                        cell.fit = "contain".to_string();
                        dirty = true;
                    }
                });
                dirty |= ui.checkbox(&mut cell.shadow, "投影").changed();
                if ui.button("清空该格").clicked() {
                    clear = true;
                }
            }
            if clear {
                if let Some(cell) = app.layout.cells.get_mut(idx) {
                    cell.image.clear();
                }
                dirty = true;
            }
        }
    });

    ui.add_space(8.0);
    let w = ui.available_width();
    if primary(ui, "导出 A4 排版", w).clicked() {
        app.export();
    }

    if dirty {
        app.layout_dirty = true;
    }
}

/// 当前网格是几列几行（自动版式就从格子坐标反推）。
fn grid_dims(app: &PhotoStudio) -> (usize, usize) {
    let n = app.layout.cells.len();
    if n == 0 {
        return (0, 0);
    }
    let cols = app.layout_cols.unwrap_or_else(|| {
        let mut xs: Vec<i32> = app
            .layout
            .cells
            .iter()
            .map(|c| (c.x * 4.0).round() as i32)
            .collect();
        xs.sort_unstable();
        xs.dedup();
        xs.len().max(1)
    });
    (cols, n.div_ceil(cols.max(1)))
}

/// 照片池缩略图条：点一张就填进当前选中格，并自动跳到下一个空格。
fn pool_strip(ui: &mut egui::Ui, app: &mut PhotoStudio) -> bool {
    let mut dirty = false;
    // 惰性生成缩略图，但**每帧最多两张**：换完底色 10 张一起重建，
    // 每张都要把 1800px 缩到 168px，一口气做完界面会僵住半秒。
    // 剩下的发一个重绘请求，下一帧接着做 —— 用户只会看到缩略图依次刷新。
    let mut made = 0;
    for i in 0..app.pool.len() {
        if made >= 2 {
            ui.ctx().request_repaint();
            break;
        }
        if app.pool[i].tex.is_some() {
            continue;
        }
        let id = app.pool[i].id.clone();
        let thumb = app.pool_map.get(&id).map(|img| crate::util::shrink(img, 168));
        if let Some(thumb) = thumb {
            let mut slot = None;
            crate::util::upload(ui.ctx(), &mut slot, &thumb);
            app.pool[i].tex = slot;
            made += 1;
        }
    }

    let selected_image = app
        .layout
        .cells
        .get(app.sel_cell)
        .map(|c| c.image.clone())
        .unwrap_or_default();
    let mut assign: Option<String> = None;
    egui::ScrollArea::horizontal()
        .max_height(58.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for item in app.pool.iter() {
                    let Some(tex) = item.tex.as_ref() else {
                        continue;
                    };
                    let sized = egui::load::SizedTexture::new(tex.id(), egui::vec2(52.0, 52.0));
                    let resp = ui.add(
                        egui::ImageButton::new(sized)
                            .selected(item.id == selected_image)
                            .frame(true),
                    );
                    if resp.clicked() {
                        assign = Some(item.id.clone());
                    }
                    resp.on_hover_text(&item.name);
                }
            });
        });

    if let Some(id) = assign {
        if let Some(cell) = app.layout.cells.get_mut(app.sel_cell) {
            cell.image = id;
            dirty = true;
        }
        // 填完自动跳到下一个空格：连着点缩略图就能顺着填下去
        let len = app.layout.cells.len();
        if len > 1 {
            let start = (app.sel_cell + 1) % len;
            let mut next = start;
            loop {
                if app.layout.cells[next].image.is_empty() {
                    app.sel_cell = next;
                    break;
                }
                next = (next + 1) % len;
                if next == start {
                    break;
                }
            }
        }
    }
    dirty
}
