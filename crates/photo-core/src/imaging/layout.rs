use crate::imaging::{Cell, LayoutSpec};
use image::{Rgba, RgbaImage};
use std::collections::HashMap;

/// 按「想放几张」直接算出均分网格。
///
/// 不再需要用户自己去挑「四宫格/九宫格」这种固定版式：给个张数就能排。
/// 做法是把所有「列数」都试一遍，按下面几件事打分取最优：
///   1. 格子长宽比离照片平均比例有多远（越接近 → 裁切越少）；
///   2. 格子别太细长（只按上一条算的话，A4 上 4 张横图会排成 1 列 4 条横条）；
///   3. 会有几个空位（宁可 2×4 的 8 格，也不要 4×4 只放 10 张）。
/// 最后一行没排满时整体水平居中，看着不像「漏了一格」。
pub fn grid(
    n: usize,
    pw: f32,
    ph: f32,
    margin: f32,
    gap: f32,
    aspect: f32,
) -> Vec<Cell> {
    let n = n.clamp(1, 64);
    let cw = (pw - margin * 2.0).max(10.0);
    let ch = (ph - margin * 2.0).max(10.0);
    let gap = gap.clamp(0.0, 40.0);
    let aspect = if aspect.is_finite() && aspect > 0.1 {
        aspect.clamp(0.35, 3.0)
    } else {
        1.4
    };

    let mut best = (f32::INFINITY, 1usize, 1usize);
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let empty = cols * rows - n;
        // 让最后一行几乎全空（比如 10 张排 6 列 → 第二行只有 4 格）看着很怪，直接跳过
        if n > cols && empty >= cols {
            continue;
        }
        let w = (cw - gap * (cols as f32 - 1.0)) / cols as f32;
        let h = (ch - gap * (rows as f32 - 1.0)) / rows as f32;
        if w <= 1.0 || h <= 1.0 {
            continue;
        }
        let ar = w / h;
        let score = 0.6 * (ar / aspect).ln().abs() + 0.4 * ar.ln().abs() + 2.0 * empty as f32 / n as f32;
        if score < best.0 {
            best = (score, cols, rows);
        }
    }
    let (_, cols, rows) = best;
    let _ = rows;
    grid_cols(n, cols, pw, ph, margin, gap)
}

/// 按**固定列数**铺格子（行数 = ⌈n/cols⌉），末行不满时整体水平居中。
///
/// 「一键版式」走这条路：4 张 = 2×2、6 张 = 2×3 是印刷上的惯例，不能让打分函数
/// 自己决定 —— 同样是 6 张，打分可能给出 3×2 或 2×3，观感完全不同，用户点同一个
/// 按钮却每次排得不一样，就不是「模式」了。
pub fn grid_cols(
    n: usize,
    cols: usize,
    pw: f32,
    ph: f32,
    margin: f32,
    gap: f32,
) -> Vec<Cell> {
    let n = n.clamp(1, 64);
    let cols = cols.clamp(1, n);
    let rows = n.div_ceil(cols);
    let cw = (pw - margin * 2.0).max(10.0);
    let ch = (ph - margin * 2.0).max(10.0);
    let gap = gap.clamp(0.0, 40.0);
    let w = ((cw - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
    let h = ((ch - gap * (rows as f32 - 1.0)) / rows as f32).max(1.0);

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = i / cols;
        let c = i % cols;
        let in_row = (n - r * cols).min(cols);
        let row_w = in_row as f32 * w + (in_row as f32 - 1.0) * gap;
        let x0 = margin + (cw - row_w) * 0.5;
        out.push(Cell {
            x: x0 + c as f32 * (w + gap),
            y: margin + r as f32 * (h + gap),
            w,
            h,
            image: String::new(),
            fit: "cover".to_string(),
            rotation: 0.0,
            border: 0.0,
            radius: 0.0,
            shadow: false,
        });
    }
    out
}

/// 按固定物理尺寸在纸内居中排版（证件照那种：格子该多大就多大，不拉伸纸）。
///
/// 和 `grid` / `grid_cols` 的区别：那两个是「把纸分成 n 份」，格子大小由纸决定；
/// 这个反过来 —— 格子是 25×35 mm 这种真实尺寸，整块网格在纸里居中。
/// 只有这样才能做到「选 1 寸就出 1 寸」，不会因为张数变了就把照片拉变形。
pub fn sheet(
    n: usize,
    cols: usize,
    cw: f32,
    ch: f32,
    paper_w: f32,
    paper_h: f32,
    gap: f32,
) -> Vec<Cell> {
    let n = n.max(1);
    let cols = cols.clamp(1, n);
    let rows = n.div_ceil(cols);
    let total_h = rows as f32 * ch + (rows as f32 - 1.0) * gap;
    let y0 = (paper_h - total_h) * 0.5;

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = i / cols;
        let c = i % cols;
        let in_row = (n - r * cols).min(cols);
        let row_w = in_row as f32 * cw + (in_row as f32 - 1.0) * gap;
        let x0 = (paper_w - row_w) * 0.5;
        out.push(Cell {
            x: x0 + c as f32 * (cw + gap),
            y: y0 + r as f32 * (ch + gap),
            w: cw,
            h: ch,
            image: String::new(),
            fit: "cover".to_string(),
            rotation: 0.0,
            border: 0.0,
            radius: 0.0,
            shadow: false,
        });
    }
    out
}

/// 给定格子尺寸，算 A4 上最多能排几列几行（自动铺满用）。
pub fn fit_grid(paper_w: f32, paper_h: f32, cw: f32, ch: f32, gap: f32, margin: f32) -> (usize, usize) {
    let cols = (((paper_w - margin * 2.0 + gap) / (cw + gap)).floor() as usize).max(1);
    let rows = (((paper_h - margin * 2.0 + gap) / (ch + gap)).floor() as usize).max(1);
    (cols, rows)
}

/// 把排版方案渲染成像素图。1 mm = dpi / 25.4 px。
pub fn render(spec: &LayoutSpec, pool: &HashMap<String, RgbaImage>) -> RgbaImage {
    let ppmm = spec.dpi.max(36.0) / 25.4;
    let w = ((spec.paper_w * ppmm).round() as u32).clamp(16, 12000);
    let h = ((spec.paper_h * ppmm).round() as u32).clamp(16, 12000);
    let mut canvas = RgbaImage::from_pixel(
        w,
        h,
        Rgba([spec.background[0], spec.background[1], spec.background[2], 255]),
    );
    for cell in &spec.cells {
        draw_cell(&mut canvas, cell, pool, ppmm);
    }
    canvas
}

/// 圆角矩形的有符号距离场：内部为负，边界为 0。
fn sdf(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let r = r.min(hx).min(hy).max(0.0);
    let qx = (px - hx).abs() - (hx - r);
    let qy = (py - hy).abs() - (hy - r);
    let mx = qx.max(0.0);
    let my = qy.max(0.0);
    (mx * mx + my * my).sqrt() + qx.max(qy).min(0.0) - r
}

fn sample(raw: &[u8], w: usize, h: usize, sx: f32, sy: f32) -> [u8; 3] {
    let x0 = (sx.floor().max(0.0) as usize).min(w - 1);
    let y0 = (sy.floor().max(0.0) as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = (sx - x0 as f32).clamp(0.0, 1.0);
    let ty = (sy - y0 as f32).clamp(0.0, 1.0);
    let i00 = (y0 * w + x0) * 4;
    let i10 = (y0 * w + x1) * 4;
    let i01 = (y1 * w + x0) * 4;
    let i11 = (y1 * w + x1) * 4;
    let mut out = [0u8; 3];
    for c in 0..3 {
        let top = raw[i00 + c] as f32 * (1.0 - tx) + raw[i10 + c] as f32 * tx;
        let bot = raw[i01 + c] as f32 * (1.0 - tx) + raw[i11 + c] as f32 * tx;
        out[c] = (top * (1.0 - ty) + bot * ty).clamp(0.0, 255.0) as u8;
    }
    out
}

fn draw_cell(canvas: &mut RgbaImage, c: &Cell, pool: &HashMap<String, RgbaImage>, ppmm: f32) {
    let x = c.x * ppmm;
    let y = c.y * ppmm;
    let cw = (c.w * ppmm).max(1.0);
    let chh = (c.h * ppmm).max(1.0);
    let radius = (c.radius * ppmm).clamp(0.0, cw.min(chh) * 0.5);
    let border = (c.border * ppmm).max(0.0);
    let out_w = canvas.width() as i64;
    let out_h = canvas.height() as i64;

    if c.shadow {
        draw_shadow(canvas, x, y, cw, chh, radius);
    }

    let src = pool.get(&c.image);
    if let Some(img) = src {
        let (sw, sh) = img.dimensions();
        if sw == 0 || sh == 0 {
            return;
        }
        let contain = c.fit == "contain";
        let s = if contain {
            (cw / sw as f32).min(chh / sh as f32)
        } else {
            (cw / sw as f32).max(chh / sh as f32)
        };
        let ang = c.rotation.to_radians();
        let (sa, ca) = (ang.sin(), ang.cos());
        let cx = cw * 0.5;
        let cy = chh * 0.5;
        let raw: &[u8] = img.as_raw();
        let swu = sw as usize;
        let shu = sh as usize;
        let xo = x.round() as i64;
        let yo = y.round() as i64;
        let pw = cw.round() as u32;
        let ph = chh.round() as u32;
        let dst: &mut [u8] = &mut *canvas;
        for py in 0..ph {
            let gy = yo + py as i64;
            if gy < 0 || gy >= out_h {
                continue;
            }
            for px in 0..pw {
                let gx = xo + px as i64;
                if gx < 0 || gx >= out_w {
                    continue;
                }
                // 证件照格子是直角（radius = 0）。这时覆盖率恒为 1，逐像素算
                // 圆角距离场纯属浪费 —— A4 300 DPI 是 870 万像素，省下的这步
                // 能把导出从"卡三秒"压到"一秒内"，预览也不再拖泥带水。
                let cov = if radius <= 0.01 {
                    1.0
                } else {
                    let d = sdf(px as f32 + 0.5, py as f32 + 0.5, cw, chh, radius);
                    (0.5 - d).clamp(0.0, 1.0)
                };
                if cov <= 0.002 {
                    continue;
                }
                let dx = px as f32 + 0.5 - cx;
                let dy = py as f32 + 0.5 - cy;
                let rx = dx * ca + dy * sa;
                let ry = -dx * sa + dy * ca;
                let sx = rx / s + sw as f32 * 0.5;
                let sy = ry / s + sh as f32 * 0.5;
                if sx < 0.0 || sy < 0.0 || sx >= sw as f32 || sy >= sh as f32 {
                    continue;
                }
                let col = sample(raw, swu, shu, sx, sy);
                let o = ((gy as u32 * out_w as u32 + gx as u32) * 4) as usize;
                for k in 0..3 {
                    dst[o + k] =
                        (col[k] as f32 * cov + dst[o + k] as f32 * (1.0 - cov)).round() as u8;
                }
                dst[o + 3] = 255;
            }
        }
    } else {
        fill_round_rect(canvas, x, y, cw, chh, radius, [236, 236, 236]);
    }

    if border > 0.05 {
        draw_border(canvas, x, y, cw, chh, radius, border, [255, 255, 255]);
    }
}

fn fill_round_rect(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: [u8; 3],
) {
    let dw = canvas.width() as i64;
    let dh = canvas.height() as i64;
    let dst: &mut [u8] = &mut *canvas;
    let x0 = x.floor() as i64;
    let y0 = y.floor() as i64;
    let x1 = (x + w).ceil() as i64;
    let y1 = (y + h).ceil() as i64;
    for py in y0..y1 {
        if py < 0 || py >= dh {
            continue;
        }
        for px in x0..x1 {
            if px < 0 || px >= dw {
                continue;
            }
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, w, h, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let o = ((py as u32 * dw as u32 + px as u32) * 4) as usize;
            for k in 0..3 {
                dst[o + k] = (color[k] as f32 * cov + dst[o + k] as f32 * (1.0 - cov)).round() as u8;
            }
            dst[o + 3] = 255;
        }
    }
}

fn draw_border(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    thick: f32,
    color: [u8; 3],
) {
    let dw = canvas.width() as i64;
    let dh = canvas.height() as i64;
    let dst: &mut [u8] = &mut *canvas;
    let pad = thick + 2.0;
    let x0 = (x - pad).floor() as i64;
    let y0 = (y - pad).floor() as i64;
    let x1 = (x + w + pad).ceil() as i64;
    let y1 = (y + h + pad).ceil() as i64;
    for py in y0..y1 {
        if py < 0 || py >= dh {
            continue;
        }
        for px in x0..x1 {
            if px < 0 || px >= dw {
                continue;
            }
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, w, h, radius);
            let inner = (0.5 - d).clamp(0.0, 1.0);
            let under = (0.5 - (d + thick)).clamp(0.0, 1.0);
            let ring = (inner - under).clamp(0.0, 1.0);
            if ring <= 0.002 {
                continue;
            }
            let o = ((py as u32 * dw as u32 + px as u32) * 4) as usize;
            for k in 0..3 {
                dst[o + k] =
                    (color[k] as f32 * ring + dst[o + k] as f32 * (1.0 - ring)).round() as u8;
            }
            dst[o + 3] = 255;
        }
    }
}

fn draw_shadow(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    let dw = canvas.width() as i64;
    let dh = canvas.height() as i64;
    let dst: &mut [u8] = &mut *canvas;
    let off = (w * 0.008).max(3.0);
    let layers = 10i64;
    for li in (0..layers).rev() {
        let e = li as f32 * 1.8;
        let alpha = (2.0 + (layers - li) as f32 * 1.1).min(24.0) / 255.0;
        let rx = x + off - e;
        let ry = y + off - e;
        let rw = w + e * 2.0;
        let rh = h + e * 2.0;
        let rr = (radius + e).max(0.0);
        let x0 = rx.floor() as i64;
        let y0 = ry.floor() as i64;
        let x1 = (rx + rw).ceil() as i64;
        let y1 = (ry + rh).ceil() as i64;
        for py in y0..y1 {
            if py < 0 || py >= dh {
                continue;
            }
            for px in x0..x1 {
                if px < 0 || px >= dw {
                    continue;
                }
                let d = sdf(px as f32 + 0.5 - rx, py as f32 + 0.5 - ry, rw, rh, rr);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let o = ((py as u32 * dw as u32 + px as u32) * 4) as usize;
                let a = cov * alpha;
                for k in 0..3 {
                    dst[o + k] = (dst[o + k] as f32 * (1.0 - a)).round() as u8;
                }
            }
        }
    }
}
