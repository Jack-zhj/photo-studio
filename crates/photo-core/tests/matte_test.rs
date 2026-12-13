use image::{Rgba, RgbaImage};
use photo_core::imaging::{matte, Bg, BgCache, MatteOpts};

fn demo(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let t = y as f32 / h as f32;
            img.put_pixel(
                x,
                y,
                Rgba([
                    (108.0 + 40.0 * t) as u8,
                    (146.0 + 30.0 * t) as u8,
                    (206.0 + 20.0 * t) as u8,
                    255,
                ]),
            );
        }
    }
    let (cx, cy, rx, ry) = (w as f32 / 2.0, h as f32 * 0.52, w as f32 * 0.21, h as f32 * 0.36);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                img.put_pixel(x, y, Rgba([232, 128, 86, 255]));
            }
        }
    }
    img
}

#[test]
fn matte_keeps_subject_and_drops_background() {
    let img = demo(400, 300);
    let m = matte::auto(&img, &MatteOpts::default());

    assert_eq!((m.w, m.h), (400, 300), "蒙版尺寸应与输入一致");

    let center = m.get(200, 156);
    let corner = m.get(2, 2);
    println!("center alpha = {center}, corner alpha = {corner}");

    let subject = m.alpha.iter().filter(|a| **a > 200).count();
    let bg = m.alpha.iter().filter(|a| **a < 50).count();
    println!("subject px = {subject}, bg px = {bg}, total = {}", m.alpha.len());

    assert!(center > 200, "主体中心应被保留，实际 {center}");
    assert!(corner < 50, "边框背景应被剔除，实际 {corner}");
}

#[test]
fn render_pipeline_keeps_subject() {
    // 复刻 app 的实际调用路径：auto -> geometry_matte -> process -> compose
    use photo_core::imaging::Adjust;
    let img = demo(1200, 900);
    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;
    let m = matte::auto(&img, &opts);
    println!(
        "alpha center={} corner={}",
        m.get(600, 468),
        m.get(2, 2)
    );

    let mut cache: BgCache = None;
    let out = photo_core::imaging::render(
        &img,
        &Adjust::default(),
        Some(&m),
        &Bg::Solid {
            color: [232, 244, 232],
        },
        &mut cache,
    );
    let c = out.get_pixel(600, 468).0;
    let corner = out.get_pixel(2, 2).0;
    println!("render center = {:?}, corner = {:?}", c, corner);
    assert!(c[0] > c[1] + 40, "主体应保留橙色，实际 {c:?}");
    assert!(corner[1] > 200 && corner[0] > 200, "角落应为浅绿背景，实际 {corner:?}");
}

#[test]
fn compose_solid_puts_subject_on_color() {
    let img = demo(400, 300);
    let m = matte::auto(&img, &MatteOpts::default());
    let mut cache: BgCache = None;
    let out = matte::compose(
        &img,
        Some(&m),
        &Bg::Solid {
            color: [16, 200, 80],
        },
        &mut cache,
    );

    let c = out.get_pixel(200, 156).0;
    let corner = out.get_pixel(2, 2).0;
    println!("center = {:?}, corner = {:?}", c, corner);

    // 主体中心仍是橙色（红通道明显高于绿通道）
    assert!(c[0] > c[1], "主体应保留橙色，实际 {c:?}");
    // 角落应是纯绿背景
    assert!(
        corner[1] > 150 && corner[0] < 80,
        "角落应被替换成绿色背景，实际 {corner:?}"
    );
}

// ---------------------------------------------------------------------------
// 残留斑点回归测试
// 用户场景：蓝底证件照换红底，脸/衣领上冒出一粒粒斑点。成因有两个——
//   1) 背景顺着细通道渗进主体，留下被围住的"背景色空洞"；
//   2) 背景里没有连通的孤立小块（灰尘、反光）被当成主体留了下来。
// 这两个用例分别锁定它们。
// ---------------------------------------------------------------------------

/// 深蓝底 + 肤色椭圆主体；`hole` 处挖一个背景色的洞（模拟洪泛渗漏），
/// `dust` 处放一颗浅色小点（模拟背景里的灰尘）。
fn portrait(w: u32, h: u32, hole: Option<(u32, u32, u32)>, dust: Option<(u32, u32, u32)>) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(w, h, Rgba([28, 23, 196, 255]));
    let (cx, cy) = (w as f32 / 2.0, h as f32 * 0.5);
    let (rx, ry) = (w as f32 * 0.26, h as f32 * 0.40);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                img.put_pixel(x, y, Rgba([229, 187, 170, 255]));
            }
        }
    }
    if let Some((hx, hy, hs)) = hole {
        for y in hy..(hy + hs).min(h) {
            for x in hx..(hx + hs).min(w) {
                img.put_pixel(x, y, Rgba([28, 23, 196, 255]));
            }
        }
    }
    if let Some((dx, dy, ds)) = dust {
        for y in dy..(dy + ds).min(h) {
            for x in dx..(dx + ds).min(w) {
                img.put_pixel(x, y, Rgba([248, 248, 248, 255]));
            }
        }
    }
    img
}

#[test]
fn enclosed_bg_hole_is_filled() {
    let (w, h) = (400, 500);
    // 洞开在主体正中：洪泛从边缘进不来，旧代码会在脸上留一个透明小孔
    let img = portrait(w, h, Some((196, 246, 10)), None);
    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;

    let m = matte::auto(&img, &opts);
    let at = m.get(200, 250);
    println!("被围住的洞 alpha = {at}");
    assert!(at > 240, "主体内部被围住的空洞必须填实，实际 {at}");
}

#[test]
fn leak_through_thin_channel_is_cut() {
    // 真实照片里最常见的那条泄漏路径：洪泛顺着镜框、发丝、降采样留下的 2px 细缝
    // 一路钻到脸中间，在眉间留下一片半透明斑点。
    let (w, h) = (400, 500);
    let mut img = portrait(w, h, Some((196, 240, 10)), None);
    for x in 0..200 {
        for y in 242..244 {
            img.put_pixel(x, y, Rgba([28, 23, 196, 255]));
        }
    }

    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;
    let m = matte::auto(&img, &opts);
    let at = m.get(200, 245);
    println!("细缝渗漏后 alpha = {at}");
    assert!(at > 240, "细缝必须被切断，渗漏区域填回主体，实际 {at}");

    // 对照：关掉清理就会顺着细缝渗进去（洞被当成背景 → 透明）
    opts.clean = false;
    let raw = matte::auto(&img, &opts);
    println!("clean=false 时 alpha = {}", raw.get(200, 245));
    assert!(
        raw.get(200, 245) < 60,
        "关闭清理后应保留渗漏（对照），实际 {}",
        raw.get(200, 245)
    );
}

#[test]
fn isolated_dust_in_background_is_removed() {
    let (w, h) = (400, 500);
    let img = portrait(w, h, None, Some((30, 40, 5)));
    let opts = MatteOpts::default();

    let m = matte::auto(&img, &opts);
    let at = m.get(32, 42);
    println!("背景灰尘点 alpha = {at}");
    assert!(at < 20, "背景里的孤立小点应被剔除，实际 {at}");

    // 主体本身不受影响
    assert!(m.get(200, 250) > 240, "主体中心仍应保留");
}

#[test]
fn subject_interior_stays_opaque_even_if_color_matches_bg() {
    // 主体内部即使有和背景色接近的像素（蓝色背景打在镜片/皮肤上的反光），
    // 也必须是实心的，否则换底后就是一粒粒半透明斑点。
    let (w, h) = (400, 500);
    let mut img = portrait(w, h, None, None);
    for y in 230..270 {
        for x in 180..220 {
            img.put_pixel(x, y, Rgba([60, 55, 194, 255])); // 极接近背景色的反光
        }
    }
    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;
    let m = matte::auto(&img, &opts);
    let at = m.get(200, 250);
    println!("反光区 alpha = {at}");
    assert!(at > 240, "主体内部的近背景色反光不应变半透明，实际 {at}");
}

/// 6px 宽的缝 —— 衣领开口、耳廓与脸颊之间那种。
/// 3×3 开运算（只能断 2px）切不断，背景会顺着它钻进主体内部摊成一片；
/// 换成 7×7 之后必须断掉，否则换底就是一块块底色斑点。
#[test]
fn leak_through_6px_channel_is_cut() {
    let (w, h) = (400, 500);
    let mut img = portrait(w, h, None, None);
    // 从左边界开一条 6px 高的水平通道，直通主体中央
    for x in 0..200 {
        for y in 246..252 {
            img.put_pixel(x, y, Rgba([28, 23, 196, 255]));
        }
    }
    // 通道末端在主体内部摊开成 16×16 的空洞
    for y in 243..259 {
        for x in 188..204 {
            img.put_pixel(x, y, Rgba([28, 23, 196, 255]));
        }
    }

    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;
    let m = matte::auto(&img, &opts);
    let at = m.get(196, 249);
    println!("6px 缝渗漏后 alpha = {at}");
    assert!(at > 200, "6px 宽的渗漏通道必须被切断，实际 {at}");

    let mut cache: BgCache = None;
    let out = matte::compose(
        &img,
        Some(&m),
        &Bg::Solid {
            color: [255, 0, 0],
        },
        &mut cache,
    );
    let p = out.get_pixel(196, 249).0;
    println!("换红底后 = {p:?}");
    assert!(
        p[2] <= p[0],
        "换底后不该残留原背景蓝（蓝色分量应不高于红色），实际 {p:?}"
    );
}

/// 耳朵内部那种"暗部 + 颜色接近背景"的区域：
/// 与边缘不相连（洪泛进不来），但颜色上很像背景。必须整块不透明。
#[test]
fn ear_like_dark_region_stays_solid() {
    let (w, h) = (400, 500);
    let mut img = portrait(w, h, None, None);
    for y in 250..300 {
        for x in 130..160 {
            img.put_pixel(x, y, Rgba([44, 39, 190, 255])); // 背光耳窝，色相贴近蓝底
        }
    }
    let mut opts = MatteOpts::default();
    opts.tolerance = 30.0;
    let m = matte::auto(&img, &opts);
    let at = m.get(145, 275);
    println!("耳窝暗部 alpha = {at}");
    assert!(at > 240, "耳朵暗部必须实心，实际 {at}");
}

/// 端到端：换红底之后，主体包围盒内部不该再出现"原背景色"的成片像素。
#[test]
fn red_background_leaves_no_blue_specks() {
    let (w, h) = (400, 500);
    let mut img = portrait(w, h, None, None);
    // 人为制造几处"渗漏残渣"：主体内部的近背景色小块
    for (ox, oy) in [(150u32, 200u32), (250, 300), (200, 380)] {
        for y in oy..oy + 12 {
            for x in ox..ox + 12 {
                img.put_pixel(x, y, Rgba([30, 25, 194, 255]));
            }
        }
    }
    let mut opts = MatteOpts::default();
    opts.tolerance = 26.0;
    let m = matte::auto(&img, &opts);
    let mut cache: BgCache = None;
    let out = matte::compose(
        &img,
        Some(&m),
        &Bg::Solid {
            color: [255, 0, 0],
        },
        &mut cache,
    );

    // 主体椭圆范围内统计"偏蓝"像素
    let (cx, cy) = (w as f32 / 2.0, h as f32 * 0.5);
    let (rx, ry) = (w as f32 * 0.24, h as f32 * 0.38);
    let mut blue = 0;
    let mut total = 0;
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 - cx) / rx;
            let dy = (y as f32 - cy) / ry;
            if dx * dx + dy * dy > 1.0 {
                continue;
            }
            total += 1;
            let p = out.get_pixel(x, y).0;
            let (r, bch) = (p[0] as i32, p[2] as i32);
            if bch > r + 60 && bch > 120 {
                blue += 1;
            }
        }
    }
    println!("主体内偏蓝像素 = {blue} / {total}");
    assert!(
        blue * 1000 < total,
        "主体内残留的背景蓝必须 < 0.1%，实际 {blue}/{total}"
    );
}
