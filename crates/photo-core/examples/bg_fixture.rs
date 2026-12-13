//! 生成一张"最像真实证件照"的合成测试图，并把它抠出来换底。
//!
//! 真实照片里最容易出斑点的地方：耳窝的暗影、白衬衫的衣领、发丝之间的缝、
//! 下颚与脖子交界的阴影。这些在纯色椭圆上根本复现不出来，所以专门造一张。
//!
//! 用法：
//!   cargo run --release --example bg_fixture
//! 产出 shots/fixture.png（原图）、shots/fixture-red.png（换红底）

use image::{Rgba, RgbaImage};
use photo_core::imaging::{matte, Bg, BgCache, MatteOpts};
use std::time::Instant;

fn ellipse(img: &mut RgbaImage, cx: f32, cy: f32, rx: f32, ry: f32, c: [u8; 3]) {
    let (w, h) = img.dimensions();
    let x0 = (cx - rx).floor().max(0.0) as u32;
    let x1 = ((cx + rx).ceil() as u32).min(w.saturating_sub(1));
    let y0 = (cy - ry).floor().max(0.0) as u32;
    let y1 = ((cy + ry).ceil() as u32).min(h.saturating_sub(1));
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
            }
        }
    }
}

fn draw(bg_top: [u8; 3], bg_bot: [u8; 3]) -> RgbaImage {
    let (w, h) = (900u32, 1200u32);
    let mut img = RgbaImage::new(w, h);

    // 背景：上浅下深的渐变，真实影棚布的那种
    for y in 0..h {
        let t = y as f32 / h as f32;
        let c = [
            (bg_top[0] as f32 + (bg_bot[0] as f32 - bg_top[0] as f32) * t) as u8,
            (bg_top[1] as f32 + (bg_bot[1] as f32 - bg_top[1] as f32) * t) as u8,
            (bg_top[2] as f32 + (bg_bot[2] as f32 - bg_top[2] as f32) * t) as u8,
        ];
        for x in 0..w {
            img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
        }
    }

    let skin = [232, 190, 174];
    let skin_dark = [196, 152, 138];
    let ear_inner = [168, 126, 116];
    let hair = [52, 40, 36];
    let shirt = [246, 246, 249];
    let shirt_shade = [214, 214, 222];

    // 肩 + 白衬衫（矩形带一点肩线斜度）
    for y in 760..h {
        let spread = ((y - 760) as f32 * 1.35).min(300.0) as i32;
        for x in 0..w {
            let cx = w as i32 / 2;
            if (x as i32 - cx).abs() > spread {
                continue;
            }
            img.put_pixel(x, y, Rgba([shirt[0], shirt[1], shirt[2], 255]));
        }
    }
    // 衬衫的褶：几道竖向阴影（颜色仍然很浅，容易和浅背景混淆）
    for i in 0..5 {
        let x0 = 300 + i * 70;
        for y in 830..h {
            for x in x0..(x0 + 6).min(w) {
                img.put_pixel(x, y, Rgba([shirt_shade[0], shirt_shade[1], shirt_shade[2], 255]));
            }
        }
    }

    // 脖子
    ellipse(&mut img, 450.0, 730.0, 92.0, 90.0, skin);

    // V 领：从衬衫里挖出一个 V 形，露出脖子（同时形成真正的"衣领内缘"）
    for y in 780..940 {
        let half = ((940 - y) as f32 * 0.28).max(4.0) as i32;
        for x in (450 - half)..(450 + half) {
            if x >= 0 && (x as u32) < w {
                img.put_pixel(x as u32, y, Rgba([skin[0], skin[1], skin[2], 255]));
            }
        }
    }

    // 脸
    ellipse(&mut img, 450.0, 470.0, 168.0, 212.0, skin);
    // 下颚阴影
    ellipse(&mut img, 450.0, 610.0, 130.0, 70.0, skin_dark);

    // 耳朵（左右各一，耳窝比肤色暗 —— 这正是"看起来像背景色"的那块）
    for sx in [292.0f32, 608.0] {
        ellipse(&mut img, sx, 480.0, 40.0, 58.0, skin_dark);
        ellipse(&mut img, sx, 486.0, 22.0, 34.0, ear_inner);
        // 耳垂
        ellipse(&mut img, sx, 522.0, 20.0, 20.0, skin_dark);
    }

    // 头发：上半部覆盖，中间留出脸
    ellipse(&mut img, 450.0, 402.0, 186.0, 190.0, hair);
    ellipse(&mut img, 450.0, 492.0, 158.0, 190.0, skin);
    // 重新补一下脸（上面的第二个椭圆把脸压小了一圈，这里保持脸完整）
    ellipse(&mut img, 450.0, 500.0, 158.0, 180.0, skin);
    // 鬓角
    ellipse(&mut img, 306.0, 520.0, 26.0, 90.0, hair);
    ellipse(&mut img, 594.0, 520.0, 26.0, 90.0, hair);

    // 发丝：从头顶伸出的细线，其中几缕之间留 3~5px 的缝（最考验抠图）
    for i in 0..26 {
        let ang = -2.7 + i as f32 * 0.21;
        let (mut x, mut y) = (450.0f32 + ang.cos() * 176.0, 402.0 + ang.sin() * 170.0);
        let len = 40.0 + (i % 5) as f32 * 14.0;
        for s in 0..(len as i32) {
            let xx = x + ang.cos() * s as f32 * 0.6;
            let yy = y + ang.sin() * s as f32 * 0.9;
            x += 0.06;
            y += 0.02;
            if xx < 0.0 || yy < 0.0 || xx >= w as f32 || yy >= h as f32 {
                break;
            }
            let px = xx as u32;
            let py = yy as u32;
            // 2px 粗的发丝：一半落在背景上，抠图必须保留又不留蓝边
            for dy in 0..2 {
                for dx in 0..2 {
                    let qx = px + dx;
                    let qy = py + dy;
                    if qx < w && qy < h {
                        img.put_pixel(qx, qy, Rgba([hair[0], hair[1], hair[2], 255]));
                    }
                }
            }
        }
    }

    // 鼻子 / 嘴：一点点几何，方便肉眼判断五官有没有被抠掉
    ellipse(&mut img, 450.0, 528.0, 26.0, 40.0, [216, 170, 155]);
    ellipse(&mut img, 450.0, 592.0, 52.0, 12.0, [170, 96, 92]);

    img
}

fn main() {
    std::fs::create_dir_all("../../shots").ok();
    // 两种最难的组合：蓝底换红底（蓝色残渣在红底上最刺眼）、红底换蓝底
    let cases: [(&str, [u8; 3], [u8; 3], [u8; 3]); 2] = [
        ("blue2red", [112, 152, 212], [138, 176, 228], [255, 0, 0]),
        ("red2blue", [236, 26, 26], [208, 14, 14], [67, 142, 219]),
    ];
    for (tag, top, bot, target) in cases {
        run(tag, top, bot, target);
    }
}

fn run(tag: &str, bg_top: [u8; 3], bg_bot: [u8; 3], target: [u8; 3]) {
    let img = draw(bg_top, bg_bot);
    let (w, h) = img.dimensions();
    img.save(format!("../../shots/fixture-{tag}.png")).ok();

    let opts = MatteOpts {
        tolerance: 34.0,
        edge: 8.0,
        feather: 1.0,
        clean: true,
        mode: "auto".into(),
    };

    let t0 = Instant::now();
    let m = matte::auto(&img, &opts);
    let t1 = Instant::now();
    let mut cache: BgCache = None;
    let out = matte::compose(&img, Some(&m), &Bg::Solid { color: target }, &mut cache);
    let t2 = Instant::now();
    out.save(format!("../../shots/fixture-{tag}-out.png")).ok();

    // 蒙版可视化：白=保留，黑=剔除，方便一眼看出渗漏
    let mut vis = RgbaImage::new(m.w, m.h);
    for y in 0..m.h {
        for x in 0..m.w {
            let a = m.get(x, y);
            vis.put_pixel(x, y, Rgba([a, a, a, 255]));
        }
    }
    vis.save(format!("../../shots/fixture-{tag}-mask.png")).ok();

    // 统计主体内部"还带着原底色"的像素 —— 换底色相方向上偏差超过 40 就算残留
    let mut bad = 0usize;
    let mut total = 0usize;
    for y in 0..h {
        for x in 0..w {
            if m.get(x, y) < 200 {
                continue;
            }
            total += 1;
            let p = out.get_pixel(x, y).0;
            let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
            let on_target = d(p[0], target[0]) + d(p[1], target[1]) + d(p[2], target[2]);
            let on_old = d(p[0], bg_top[0]) + d(p[1], bg_top[1]) + d(p[2], bg_top[2]);
            if on_old < 90 && on_target > 150 {
                bad += 1;
            }
        }
    }
    println!(
        "[{tag}] auto {:?} / compose {:?}；主体 {total} px，残留旧底色 {bad}（{:.3}%）",
        t1 - t0,
        t2 - t1,
        bad as f32 * 100.0 / total.max(1) as f32
    );

    if tag == "blue2red" {
        speed_check(&out);
    }
}

/// A4 300 DPI 排版耗时 —— 导出按钮"卡不卡"就看这个数。
fn speed_check(base: &RgbaImage) {
    use photo_core::imaging::{layout, LayoutSpec};
    use std::collections::HashMap;

    let big = image::imageops::resize(base, 1800, 2400, image::imageops::FilterType::Triangle);
    let mut pool: HashMap<String, RgbaImage> = HashMap::new();
    for i in 0..10 {
        pool.insert(format!("k{i}"), big.clone());
    }
    let mut spec = LayoutSpec {
        paper_w: 210.0,
        paper_h: 297.0,
        dpi: 300.0,
        background: [255, 255, 255],
        cells: layout::sheet(10, 5, 25.0, 35.0, 210.0, 297.0, 4.0),
    };
    for (i, c) in spec.cells.iter_mut().enumerate() {
        c.image = format!("k{i}");
    }
    let t = Instant::now();
    let sheet = layout::render(&spec, &pool);
    println!(
        "A4 300DPI 排版 10 张：{:?}（{}×{}）",
        t.elapsed(),
        sheet.width(),
        sheet.height()
    );
}
