//! 调试用：把一张图跑一遍自动抠图，输出蒙版预览和换红底的结果。
//!
//! ```text
//! cargo run --release --example matte_cli -- in.jpg out_prefix [tolerance] [clean:1|0]
//! ```
//!
//! 之所以留在仓库里：真实照片上出现的斑点、漏抠、锯齿，用单测的合成图不一定能复现，
//! 拿用户实际照片跑一遍这个比反复改代码猜要快得多。

use image::{Rgba, RgbaImage};
use photo_core::imaging::{matte, Bg, BgCache, MatteOpts};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法: matte_cli <输入图> <输出前缀> [容差=26] [clean=1]");
        std::process::exit(2);
    }
    let tol: f32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(26.0);
    let clean = args.get(4).map(|s| s != "0").unwrap_or(true);

    let img = image::open(&args[1]).expect("读图失败").to_rgba8();
    let mut opts = MatteOpts::default();
    opts.tolerance = tol;
    opts.clean = clean;

    let t0 = std::time::Instant::now();
    let m = matte::auto(&img, &opts);
    let dt = t0.elapsed();

    let mut vis = RgbaImage::from_pixel(m.w, m.h, Rgba([0, 0, 0, 255]));
    for (i, a) in m.alpha.iter().enumerate() {
        let x = i as u32 % m.w;
        let y = i as u32 / m.w;
        vis.put_pixel(x, y, Rgba([*a, *a, *a, 255]));
    }
    vis.save(format!("{}_mask.png", args[2])).unwrap();

    // 走完整的 render 管线（与应用内一致：调色 → 去残渣 → 合成）
    let mut cache: BgCache = None;
    let out = photo_core::imaging::render(
        &img,
        &Default::default(),
        Some(&m),
        &Bg::Solid {
            color: [196, 30, 34],
        },
        &mut cache,
    );
    out.save(format!("{}_red.png", args[2])).unwrap();

    let solid = m.alpha.iter().filter(|a| **a > 250).count();
    let empty = m.alpha.iter().filter(|a| **a == 0).count();
    println!(
        "{}x{}  tol={} clean={}  {:?}  实心={:.1}%  透明={:.1}%",
        m.w,
        m.h,
        tol,
        clean,
        dt,
        solid as f32 * 100.0 / m.alpha.len() as f32,
        empty as f32 * 100.0 / m.alpha.len() as f32
    );
}
