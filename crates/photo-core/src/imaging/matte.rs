use crate::imaging::{Bg, BgCache, Matte, MatteOpts, Stroke};
use image::{imageops, RgbaImage};

// ---------------------------------------------------------------------------
// 自动抠图：边框种子 + 连通域洪泛 + 颜色距离软边 + 形态学 + 羽化
// 对纯色/渐变影棚背景（证件照最常见场景）效果很稳。
// ---------------------------------------------------------------------------

pub fn auto(img: &RgbaImage, o: &MatteOpts) -> Matte {
    let (fw, fh) = img.dimensions();
    let work_max = 900u32;
    let scale = (work_max as f32 / fw.max(fh) as f32).min(1.0);
    let w = ((fw as f32 * scale).round() as u32).max(8);
    let h = ((fh as f32 * scale).round() as u32).max(8);
    let small = imageops::resize(img, w, h, imageops::FilterType::Triangle);
    let px: &[u8] = small.as_raw();
    let n = (w * h) as usize;

    // 2. 从边框洪泛，局部颜色连续 + 全局不偏离背景色
    let tol = 12.0 + o.tolerance.clamp(0.0, 100.0) * 2.2;
    // span 是"整体仍算背景"的上限。必须小于典型主体与背景的色差，否则会顺着
    // 抗锯齿/降采样产生的软边走进主体内部（这正是之前整张图被抠空的原因）。
    let span = tol * 1.35;

    let bgf = border_color(px, w, h, 2);
    let bg = [bgf[0] as u8, bgf[1] as u8, bgf[2] as u8];

    // 预先算好每个像素到背景色的距离：洪泛时要对 4 个邻居反复判断，
    // 每次重算 sqrt 太浪费（1500px 的图能省下约 1/4 的时间）。
    let dbg: Vec<f32> = (0..n)
        .map(|i| {
            let o = i * 4;
            let dr = px[o] as f32 - bgf[0];
            let dg = px[o + 1] as f32 - bgf[1];
            let db = px[o + 2] as f32 - bgf[2];
            (dr * dr + dg * dg + db * db).sqrt()
        })
        .collect();

    let visited = flood_bg(px, &dbg, w, h, tol, span);

    // 3. 背景连通域清理
    //    洪泛的结果常常不干净：镜头紫边、发丝、降采样会把几像素宽的细通道留在
    //    "主体"里，于是背景顺着缝隙渗进耳窝、衣领褶皱、衣服阴影，留下一个个洞。
    //    这里做三件事：
    //      a) 7×7 开运算 —— 切断 ≤6px 的细通道（3×3 只能切 2px；衣领的褶、
    //         耳廓与脸颊之间的缝常常是 4~6px，切不断就会在红底上留下背景色小块）；
    //      b) 只保留与画面边缘连通的背景块，被围住的空洞一律填回主体；
    //      c) 粗尺度主体先验 —— 洪泛是 4 邻域连通判据，缝一断就漏，见 coarse_core。
    let mut bgmask: Vec<u8> = visited.iter().map(|v| u8::from(*v)).collect();
    if o.clean {
        open_mask(&mut bgmask, w as usize, h as usize, 3);
    }
    fill_enclosed(&mut bgmask, w as usize, h as usize);

    let core = if o.clean {
        coarse_core(&bgmask, w as usize, h as usize)
    } else {
        vec![false; n]
    };
    if core.iter().any(|c| *c) {
        for i in 0..n {
            if core[i] {
                bgmask[i] = 0;
            }
        }
    }

    // 4. 每个像素到背景连通域的距离（3-4 chamfer）——软边只在过渡带里起作用
    let dist = distance_from_bg(&bgmask, w as usize, h as usize);

    // 5. 软边 alpha
    let feather = (o.feather.clamp(0.0, 100.0) / 100.0).max(0.0);
    let soft = 0.28 + feather * 0.85;
    // 过渡带宽度（工作分辨率像素）。羽化拉满也只在轮廓内外 3px 左右，
    // 不会把主体内部卷进来。
    let band = 0.85 + feather * 2.2;
    let mut alpha = vec![0u8; n];
    for i in 0..n {
        if bgmask[i] == 1 {
            continue; // 背景：完全透明
        }
        if core[i] {
            // 粗尺度已经确认这里是主体深处：一律实心。
            // 耳朵里的暗部、衣领褶皱、衣服上的高光，颜色都可能贴近背景色，
            // 交给颜色公式去判断只会得到一片半透明 —— 换底后就是斑点。
            alpha[i] = 255;
            continue;
        }
        let d = dist[i];
        if d >= band {
            // 主体内部：不管颜色和背景有多接近都必须是实心的。
            // 之前这里按"到背景色的距离"算 alpha，于是蓝色背景打在脸颊、
            // 衣领、眉骨上的反光会变成一片片半透明斑点（用户看到的就是这个）。
            alpha[i] = 255;
            continue;
        }
        let s = d / band; // 空间淡入：贴着背景的那一两像素
        let gnorm = (dbg[i] / span.max(1.0)).min(1.0);
        let c = ((gnorm - 0.22) / soft).clamp(0.0, 1.0); // 按颜色估的覆盖率
        alpha[i] = (c.max(s) * 255.0) as u8;
    }

    // 6. 收缩/扩张
    let r = (o.edge.abs() / 100.0 * 6.0).round() as usize;
    if r >= 1 {
        alpha = if o.edge < 0.0 {
            min_filter(&alpha, w as usize, h as usize, r)
        } else {
            max_filter(&alpha, w as usize, h as usize, r)
        };
    }

    // 7. 去掉背景里孤立的"小岛"（灰尘、镜片反光、JPEG 噪点），
    //    否则换完背景红底上会浮着几粒原图色的碎点。
    if o.clean {
        drop_islands(&mut alpha, w as usize, h as usize);
    }

    // 8. 羽化（盒式模糊 2 遍近似高斯）
    let passes = (1.0 + feather * 2.5).round() as usize;
    blur_alpha(&mut alpha, w as usize, h as usize, passes);

    // 6. 回到原图分辨率
    let alpha_full = resize_alpha(&alpha, w as usize, h as usize, fw as usize, fh as usize);
    Matte {
        w: fw,
        h: fh,
        alpha: alpha_full,
        bg,
    }
}

/// 取距画面边缘 `ring` 像素内的**众数色**，作为背景色初值。
///
/// 不能用平均色：证件照里肩膀、头发经常顶到画面边缘，实测一张蓝底照片的
/// 边框平均色会被肩膀拉成灰蓝 [75,68,191]（真实背景是 [28,23,196]），
/// 偏了 65 个色阶，后面的颜色判断全部跟着变钝。背景通常占边框的绝大部分
/// 面积，取众数就稳得多。
fn border_color(px: &[u8], w: u32, h: u32, ring: u32) -> [f32; 3] {
    const BUCKETS: usize = 32768; // 每通道 5 bit 量化
    let mut cnt = vec![0u32; BUCKETS];
    let mut sum = vec![[0f64; 3]; BUCKETS];
    let mut total = 0u32;
    let visit = |x: u32, y: u32, cnt: &mut Vec<u32>, sum: &mut Vec<[f64; 3]>, total: &mut u32| {
        let i = ((y * w + x) * 4) as usize;
        let (r, g, b) = (px[i], px[i + 1], px[i + 2]);
        let key = (((r >> 3) as usize) << 10) | (((g >> 3) as usize) << 5) | (b >> 3) as usize;
        cnt[key] += 1;
        sum[key][0] += r as f64;
        sum[key][1] += g as f64;
        sum[key][2] += b as f64;
        *total += 1;
    };
    for y in 0..h {
        for x in 0..w {
            if x < ring || y < ring || x + ring >= w || y + ring >= h {
                visit(x, y, &mut cnt, &mut sum, &mut total);
            }
        }
    }
    if total == 0 {
        return [255.0, 255.0, 255.0];
    }
    let mut best = 0usize;
    for k in 1..BUCKETS {
        if cnt[k] > cnt[best] {
            best = k;
        }
    }
    let c = cnt[best].max(1) as f64;
    [
        (sum[best][0] / c) as f32,
        (sum[best][1] / c) as f32,
        (sum[best][2] / c) as f32,
    ]
}

/// 从四条边出发做 4 邻域洪泛：既要求与相邻像素颜色接近（局部连续），
/// 也要求整体不偏离背景色（全局约束）。
fn flood_bg(px: &[u8], dbg: &[f32], w: u32, h: u32, tol: f32, span: f32) -> Vec<bool> {
    let n = (w * h) as usize;
    let at = |x: u32, y: u32| -> usize { ((y * w + x) * 4) as usize };
    let dist = |i: usize| -> f32 { dbg[i / 4] };
    let mut visited = vec![false; n];
    let mut stack: Vec<u32> = Vec::with_capacity(n / 8);
    let seed = |x: u32, y: u32, visited: &mut Vec<bool>, stack: &mut Vec<u32>| {
        if dist(at(x, y)) >= tol {
            return;
        }
        let p = (y * w + x) as usize;
        if !visited[p] {
            visited[p] = true;
            stack.push(y * w + x);
        }
    };
    for x in 0..w {
        for y in [0u32, h - 1] {
            seed(x, y, &mut visited, &mut stack);
        }
    }
    for y in 0..h {
        for x in [0u32, w - 1] {
            seed(x, y, &mut visited, &mut stack);
        }
    }
    let local_tol = tol * 0.5;
    while let Some(p) = stack.pop() {
        let x = (p % w) as i32;
        let y = (p / w) as i32;
        let bi = at(x as u32, y as u32);
        for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = x + dx;
            let ny = y + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let np = (ny as u32 * w + nx as u32) as usize;
            if visited[np] {
                continue;
            }
            let ni = at(nx as u32, ny as u32);
            let dr = px[ni] as f32 - px[bi] as f32;
            let dg = px[ni + 1] as f32 - px[bi + 1] as f32;
            let db = px[ni + 2] as f32 - px[bi + 2] as f32;
            let local = (dr * dr + dg * dg + db * db).sqrt();
            if local < local_tol && dist(ni) < span {
                visited[np] = true;
                stack.push(ny as u32 * w + nx as u32);
            }
        }
    }
    visited
}

/// 方形结构元的开运算（可分离实现：横纵各做一次 min，再各做一次 max）。
///
/// 作用是切掉宽度 ≤ 2r 的背景细通道 —— 洪泛顺着发丝、衣领褶皱、耳廓与脸颊
/// 之间的缝钻进主体内部，靠这一步把钻进去的那条路断掉。
/// `r = 1` 是经典的 3×3（只能断 2px），`r = 2` 是 5×5（能断 4px，实测更对症）。
fn open_mask(m: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 || w < 3 || h < 3 {
        return;
    }
    let mut er = vec![0u8; w * h];
    let mut tmp = vec![0u8; w * h];

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r).min(w - 1);
            let mut v = 1u8;
            for xx in x0..=x1 {
                if m[row + xx] == 0 {
                    v = 0;
                    break;
                }
            }
            tmp[row + x] = v;
        }
    }
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r).min(h - 1);
        for x in 0..w {
            let mut v = 1u8;
            for yy in y0..=y1 {
                if tmp[yy * w + x] == 0 {
                    v = 0;
                    break;
                }
            }
            er[y * w + x] = v;
        }
    }

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r).min(w - 1);
            let mut v = 0u8;
            for xx in x0..=x1 {
                if er[row + xx] == 1 {
                    v = 1;
                    break;
                }
            }
            tmp[row + x] = v;
        }
    }
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r).min(h - 1);
        for x in 0..w {
            let mut v = 0u8;
            for yy in y0..=y1 {
                if tmp[yy * w + x] == 1 {
                    v = 1;
                    break;
                }
            }
            m[y * w + x] = v;
        }
    }
}

/// 粗尺度「主体内部」先验 —— 专治耳朵、衣领、衣服上的背景色斑点。
///
/// 洪泛的判据是 4 邻域连通：只要有一条缝通进主体，背景就能顺着它渗进去，
/// 在内部摊开成一片"合法的背景"，`fill_enclosed` 也救不回来（它不是洞，是连通的）。
/// 开运算能断 4px 以内的缝，但真实照片里 5~8px 的缝也不少（深眼窝、衣领开口）。
///
/// 换个尺度看问题就简单了：把蒙版缩到 1/4，那些缝在 4×4 的块里根本占不到
/// 60% 的面积，自然消失，剩下的主体是完整的一块。于是可以回答一个很硬的问题：
/// 「这个像素在粗尺度上是不是处在主体深处？」是 —— 它绝不可能是背景。
///
/// 方向是单向的（只会把背景改回主体、不会反过来），所以最坏情况只是"少抠了
/// 一点"，不会把主体抠没。再加两道保险：粗背景块按面积过滤、整体占比过高时放弃。
fn coarse_core(bg: &[u8], w: usize, h: usize) -> Vec<bool> {
    const F: usize = 4;
    let empty = vec![false; w * h];
    let cw = w.div_ceil(F);
    let ch = h.div_ceil(F);
    if cw < 4 || ch < 4 {
        return empty;
    }

    let bg_count = bg.iter().filter(|v| **v == 1).count();
    // 背景几乎没被抠出来（比如整张是特写）→ 这张图本来就不靠这套算法，
    // 别让先验去瞎猜
    if (bg_count as f32) < (w * h) as f32 * 0.04 {
        return empty;
    }

    // 4×4 块里 ≥60% 是背景才算粗背景
    let mut cb = vec![0u8; cw * ch];
    for cy in 0..ch {
        let y0 = cy * F;
        let y1 = (y0 + F).min(h);
        for cx in 0..cw {
            let x0 = cx * F;
            let x1 = (x0 + F).min(w);
            let mut hit = 0usize;
            let mut tot = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    tot += 1;
                    if bg[y * w + x] == 1 {
                        hit += 1;
                    }
                }
            }
            cb[cy * cw + cx] = u8::from(hit * 5 >= tot * 3);
        }
    }
    fill_enclosed(&mut cb, cw, ch);
    // 粗尺度上面积太小的背景块 = 渗漏支流，直接当主体（真背景一定连着边框、
    // 面积不会这么小）
    drop_small_blocks(&mut cb, cw, ch, 0.004);

    let dist = distance_from_bg(&cb, cw, ch);
    let mut out = vec![false; w * h];
    let mut hits = 0usize;
    for y in 0..h {
        let cy = y / F;
        for x in 0..w {
            let i = cy * cw + x / F;
            // dist 的单位是粗像素；≥2 ≈ 细尺度 8px，避开粗网格的边界误差
            if cb[i] == 0 && dist[i] >= 2.0 {
                out[y * w + x] = true;
                hits += 1;
            }
        }
    }
    // 先验覆盖了绝大多数画面 → 说明粗分割本身不可信，宁可不用
    if (hits as f32) > (w * h) as f32 * 0.7 {
        return vec![false; w * h];
    }
    out
}

/// 去掉面积小于 `frac`（占全图）的连通块（4 邻域）。粗尺度去渗漏用。
fn drop_small_blocks(m: &mut [u8], w: usize, h: usize, frac: f32) {
    let n = w * h;
    let mut label = vec![0u32; n];
    let mut areas: Vec<u32> = vec![0];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if m[start] != 1 || label[start] != 0 {
            continue;
        }
        let id = areas.len() as u32;
        areas.push(0);
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            areas[id as usize] += 1;
            let x = i % w;
            let y = i / w;
            if x > 0 && m[i - 1] == 1 && label[i - 1] == 0 {
                label[i - 1] = id;
                stack.push(i - 1);
            }
            if x + 1 < w && m[i + 1] == 1 && label[i + 1] == 0 {
                label[i + 1] = id;
                stack.push(i + 1);
            }
            if y > 0 && m[i - w] == 1 && label[i - w] == 0 {
                label[i - w] = id;
                stack.push(i - w);
            }
            if y + 1 < h && m[i + w] == 1 && label[i + w] == 0 {
                label[i + w] = id;
                stack.push(i + w);
            }
        }
    }
    let keep = ((n as f32 * frac).max(16.0)) as u32;
    for i in 0..n {
        let id = label[i];
        if id != 0 && areas[id as usize] < keep {
            m[i] = 0;
        }
    }
}

/// 把不与画面边缘连通的背景块（也就是被主体围住、只可能来自渗漏的空洞）
/// 填回主体。眼睛、镜片、眉间那类小黑点就是这一步消掉的。
fn fill_enclosed(m: &mut [u8], w: usize, h: usize) {
    let n = w * h;
    let mut reach = vec![0u8; n];
    let mut stack: Vec<usize> = Vec::with_capacity(n / 16);
    let push = |i: usize, reach: &mut Vec<u8>, stack: &mut Vec<usize>| {
        if m[i] == 1 && reach[i] == 0 {
            reach[i] = 1;
            stack.push(i);
        }
    };
    for x in 0..w {
        push(x, &mut reach, &mut stack);
        push((h - 1) * w + x, &mut reach, &mut stack);
    }
    for y in 0..h {
        push(y * w, &mut reach, &mut stack);
        push(y * w + w - 1, &mut reach, &mut stack);
    }
    while let Some(i) = stack.pop() {
        let x = i % w;
        let y = i / w;
        if x > 0 {
            push(i - 1, &mut reach, &mut stack);
        }
        if x + 1 < w {
            push(i + 1, &mut reach, &mut stack);
        }
        if y > 0 {
            push(i - w, &mut reach, &mut stack);
        }
        if y + 1 < h {
            push(i + w, &mut reach, &mut stack);
        }
    }
    for i in 0..n {
        if m[i] == 1 && reach[i] == 0 {
            m[i] = 0;
        }
    }
}

/// 到背景连通域的距离（3-4 chamfer 近似欧氏），单位：像素。
fn distance_from_bg(m: &[u8], w: usize, h: usize) -> Vec<f32> {
    let n = w * h;
    let big = ((w + h) * 4) as u32;
    let mut d: Vec<u32> = (0..n)
        .map(|i| if m[i] == 1 { 0 } else { big })
        .collect();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if y > 0 {
                v = v.min(d[i - w] + 3);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 4);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 4);
                }
            }
            if x > 0 {
                v = v.min(d[i - 1] + 3);
            }
            d[i] = v;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if y + 1 < h {
                v = v.min(d[i + w] + 3);
                if x > 0 {
                    v = v.min(d[i + w - 1] + 4);
                }
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 4);
                }
            }
            if x + 1 < w {
                v = v.min(d[i + 1] + 3);
            }
            d[i] = v;
        }
    }
    d.iter().map(|v| *v as f32 / 3.0).collect()
}

/// 8 邻域连通域标记，丢掉面积过小的孤立小块（保留最大块）。
/// 阈值取画面面积的 0.3%，在这个尺度上灰尘点约 30~80px，发丝约 300~800px，
/// 所以不会误伤主体轮廓上的碎发。
fn drop_islands(alpha: &mut [u8], w: usize, h: usize) {
    let n = w * h;
    let fg = |a: &[u8], i: usize| a[i] > 6;
    let mut label = vec![0u32; n];
    let mut areas: Vec<u32> = vec![0];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if label[start] != 0 || !fg(alpha, start) {
            continue;
        }
        let id = areas.len() as u32;
        areas.push(0);
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            areas[id as usize] += 1;
            let x = i % w;
            let y = i / w;
            for dy in -1i32..=1 {
                let ny = y as i32 + dy;
                if ny < 0 || ny >= h as i32 {
                    continue;
                }
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    if nx < 0 || nx >= w as i32 {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if label[q] == 0 && fg(alpha, q) {
                        label[q] = id;
                        stack.push(q);
                    }
                }
            }
        }
    }
    if areas.len() <= 2 {
        return;
    }
    let max_area = areas[1..].iter().cloned().max().unwrap_or(0);
    let min_keep = ((n as f32 * 0.003) as u32).max(48);
    for i in 0..n {
        let id = label[i];
        if id == 0 {
            continue;
        }
        let a = areas[id as usize];
        if a != max_area && a < min_keep {
            alpha[i] = 0;
        }
    }
}

fn min_filter(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r).min(w - 1);
            let mut m = 255u8;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    m = m.min(src[yy * w + xx]);
                }
            }
            out[y * w + x] = m;
        }
    }
    out
}

fn max_filter(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r).min(w - 1);
            let mut m = 0u8;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    m = m.max(src[yy * w + xx]);
                }
            }
            out[y * w + x] = m;
        }
    }
    out
}

fn blur_alpha(a: &mut [u8], w: usize, h: usize, passes: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let mut tmp = vec![0u8; w * h];
    for _ in 0..passes {
        for y in 0..h {
            for x in 0..w {
                let l = a[y * w + x.saturating_sub(1)] as u32;
                let c = a[y * w + x] as u32;
                let r = a[y * w + (x + 1).min(w - 1)] as u32;
                tmp[y * w + x] = ((l + c * 2 + r) / 4) as u8;
            }
        }
        for y in 0..h {
            let u = y.saturating_sub(1);
            let d = (y + 1).min(h - 1);
            for x in 0..w {
                let a1 = tmp[u * w + x] as u32;
                let a2 = tmp[y * w + x] as u32;
                let a3 = tmp[d * w + x] as u32;
                a[y * w + x] = ((a1 + a2 * 2 + a3) / 4) as u8;
            }
        }
    }
}

fn resize_alpha(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    if sw == dw && sh == dh {
        return src.to_vec();
    }
    let mut out = vec![0u8; dw * dh];
    let rx = sw as f32 / dw as f32;
    let ry = sh as f32 / dh as f32;
    for y in 0..dh {
        let fy = (y as f32 + 0.5) * ry - 0.5;
        let y0 = fy.floor().max(0.0) as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..dw {
            let fx = (x as f32 + 0.5) * rx - 0.5;
            let x0 = fx.floor().max(0.0) as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let tx = (fx - x0 as f32).clamp(0.0, 1.0);
            let p00 = src[y0 * sw + x0] as f32;
            let p10 = src[y0 * sw + x1] as f32;
            let p01 = src[y1 * sw + x0] as f32;
            let p11 = src[y1 * sw + x1] as f32;
            let top = p00 * (1.0 - tx) + p10 * tx;
            let bot = p01 * (1.0 - tx) + p11 * tx;
            out[y * dw + x] = (top * (1.0 - ty) + bot * ty).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// 把蒙版放大到目标尺寸（导出时用）。
pub fn upscale(m: &Matte, w: u32, h: u32) -> Matte {
    Matte {
        w,
        h,
        alpha: resize_alpha(&m.alpha, m.w as usize, m.h as usize, w as usize, h as usize),
        bg: m.bg,
    }
}

/// 修掉"背景色残渣"—— 换底后最常见的斑点就是它。
///
/// 成因：洪泛顺着缝渗进主体（或渗漏被切断后留下来的那一小片），这些像素
/// 在蒙版里算"主体"（不透明），颜色却还是原来的蓝/红。换底之后就是新底色上
/// 浮着一块旧底色 —— 耳朵里、衣领的褶里、衣服的阴影里最明显。
///
/// 修法：把「不透明 + 颜色贴着背景色」的连通块找出来，用周围健康像素的颜色
/// 从外向内一层层灌进去（多源 BFS）。判断只看颜色是危险的（白衬衫撞白底），
/// 所以再加两道闸：单块面积不超过画面 6%，全图嫌疑像素不超过 8%。
pub fn despill(img: &mut RgbaImage, m: &Matte) {
    let (w, h) = img.dimensions();
    if m.w != w || m.h != h || w < 16 || h < 16 {
        return;
    }
    let (wi, hi) = (w as usize, h as usize);
    let n = wi * hi;
    let b = m.bg;
    let lim = 30.0f32 * 30.0;

    let mut hit = vec![false; n];
    let mut hit_count = 0usize;
    {
        let src: &[u8] = img.as_raw();
        for i in 0..n {
            if m.alpha[i] < 200 {
                continue;
            }
            let o = i * 4;
            let dr = src[o] as f32 - b[0] as f32;
            let dg = src[o + 1] as f32 - b[1] as f32;
            let db = src[o + 2] as f32 - b[2] as f32;
            if dr * dr + dg * dg + db * db < lim {
                hit[i] = true;
                hit_count += 1;
            }
        }
    }
    // 嫌疑超过 8% → 主体本来就是这颜色（白衣撞白底），一点都不该动
    if hit_count == 0 || hit_count * 100 > n * 8 {
        return;
    }

    // 4 邻域连通块，只修"斑点级"的块
    let max_block = ((n as f32 * 0.06) as u32).max(256);
    let mut label = vec![0u32; n];
    let mut areas: Vec<u32> = vec![0];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if !hit[start] || label[start] != 0 {
            continue;
        }
        let id = areas.len() as u32;
        areas.push(0);
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            areas[id as usize] += 1;
            let x = i % wi;
            let y = i / wi;
            if x > 0 && hit[i - 1] && label[i - 1] == 0 {
                label[i - 1] = id;
                stack.push(i - 1);
            }
            if x + 1 < wi && hit[i + 1] && label[i + 1] == 0 {
                label[i + 1] = id;
                stack.push(i + 1);
            }
            if y > 0 && hit[i - wi] && label[i - wi] == 0 {
                label[i - wi] = id;
                stack.push(i - wi);
            }
            if y + 1 < hi && hit[i + wi] && label[i + wi] == 0 {
                label[i + wi] = id;
                stack.push(i + wi);
            }
        }
    }

    let mut repair = vec![false; n];
    let mut any = false;
    for i in 0..n {
        let id = label[i];
        if id != 0 && areas[id as usize] <= max_block {
            repair[i] = true;
            any = true;
        }
    }
    if !any {
        return;
    }

    // 多源 BFS：从残渣区边界向内灌"周围健康像素的平均色"
    let mut known = vec![false; n];
    for i in 0..n {
        if !repair[i] && m.alpha[i] >= 200 {
            known[i] = true;
        }
    }
    let mut queue: Vec<usize> = Vec::new();
    let mut queued = vec![false; n];
    for i in 0..n {
        if !repair[i] {
            continue;
        }
        let x = i % wi;
        let y = i / wi;
        let mut touch = false;
        if x > 0 && known[i - 1] {
            touch = true;
        }
        if x + 1 < wi && known[i + 1] {
            touch = true;
        }
        if y > 0 && known[i - wi] {
            touch = true;
        }
        if y + 1 < hi && known[i + wi] {
            touch = true;
        }
        if touch {
            queue.push(i);
            queued[i] = true;
        }
    }

    let mut cursor = 0usize;
    let mut guard = 0usize;
    while cursor < queue.len() && guard < 400 {
        guard += 1;
        let round_end = queue.len();
        let mut patch: Vec<(usize, [u8; 3])> = Vec::new();
        {
            let src: &[u8] = img.as_raw();
            while cursor < round_end {
                let i = queue[cursor];
                cursor += 1;
                let x = i % wi;
                let y = i / wi;
                let mut s = [0f32; 3];
                let mut c = 0f32;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= wi as i32 || ny >= hi as i32 {
                        continue;
                    }
                    let q = ny as usize * wi + nx as usize;
                    if !known[q] {
                        continue;
                    }
                    let o = q * 4;
                    s[0] += src[o] as f32;
                    s[1] += src[o + 1] as f32;
                    s[2] += src[o + 2] as f32;
                    c += 1.0;
                }
                if c > 0.0 {
                    patch.push((
                        i,
                        [(s[0] / c) as u8, (s[1] / c) as u8, (s[2] / c) as u8],
                    ));
                }
            }
        }
        for (i, col) in &patch {
            let x = (*i % wi) as u32;
            let y = (*i / wi) as u32;
            img.put_pixel(x, y, image::Rgba([col[0], col[1], col[2], 255]));
            known[*i] = true;
        }
        for (i, _) in &patch {
            let x = *i % wi;
            let y = *i / wi;
            let push = |q: usize, queue: &mut Vec<usize>, queued: &mut Vec<bool>| {
                if repair[q] && !known[q] && !queued[q] {
                    queued[q] = true;
                    queue.push(q);
                }
            };
            if x > 0 {
                push(i - 1, &mut queue, &mut queued);
            }
            if x + 1 < wi {
                push(i + 1, &mut queue, &mut queued);
            }
            if y > 0 {
                push(i - wi, &mut queue, &mut queued);
            }
            if y + 1 < hi {
                push(i + wi, &mut queue, &mut queued);
            }
        }
        if patch.is_empty() {
            break;
        }
    }
}

/// 画笔修边：在蒙版上叠加软边笔触。
pub fn stroke(m: &mut Matte, s: &Stroke) {
    let r = s.r.max(1.0);
    let x0 = (s.x - r).floor().max(0.0) as u32;
    let x1 = ((s.x + r).ceil() as u32).min(m.w.saturating_sub(1));
    let y0 = (s.y - r).floor().max(0.0) as u32;
    let y1 = ((s.y + r).ceil() as u32).min(m.h.saturating_sub(1));
    if x0 > x1 || y0 > y1 {
        return;
    }
    let hard = s.hardness.clamp(0.0, 1.0);
    let keep = s.mode == "fg";
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 - s.x;
            let dy = y as f32 - s.y;
            let d = (dx * dx + dy * dy).sqrt();
            if d > r {
                continue;
            }
            let t = 1.0 - d / r;
            let edge = 1.0 - hard;
            let mut w = ((t - edge) / (hard + 0.06)).clamp(0.0, 1.0);
            w = w * w * (3.0 - 2.0 * w);
            if w <= 0.001 {
                continue;
            }
            let i = (y * m.w + x) as usize;
            let a = m.alpha[i] as f32 / 255.0;
            let na = if keep { a + (1.0 - a) * w } else { a * (1.0 - w) };
            m.alpha[i] = (na.clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
}

// ---------------------------------------------------------------------------
// 换背景：合成
// ---------------------------------------------------------------------------

pub fn compose(fg: &RgbaImage, m: Option<&Matte>, bg: &Bg, cache: &mut BgCache) -> RgbaImage {
    let (w, h) = fg.dimensions();
    let m = match m {
        Some(m) if m.w == w && m.h == h => m,
        _ => {
            // 没有蒙版：不换背景（Blur 除外，可对整图虚化）
            let mut out = fg.clone();
            if let Bg::Blur { sigma } = bg {
                blur_rgba(&mut out, *sigma);
            }
            return out;
        }
    };

    // 残渣修补必须在合成之前：合成之后旧底色已经和画面混在一起，再也分不开。
    // Keep 是"什么都不换"，不能动像素，跳过。
    let mut owned: RgbaImage;
    let fg = if matches!(bg, Bg::Keep) {
        fg
    } else {
        owned = fg.clone();
        despill(&mut owned, m);
        &owned
    };

    match bg {
        Bg::Keep | Bg::Transparent => to_alpha_out(fg, m),
        Bg::Solid { color } => {
            let plate = RgbaImage::from_pixel(w, h, image::Rgba([color[0], color[1], color[2], 255]));
            blend_plate(fg, m, &plate)
        }
        Bg::Gradient { from, to, angle } => {
            let plate = plate_gradient(w, h, *from, *to, *angle);
            blend_plate(fg, m, &plate)
        }
        Bg::Blur { sigma } => {
            let mut plate = fg.clone();
            blur_rgba(&mut plate, *sigma);
            blend_plate(fg, m, &plate)
        }
        Bg::Image { path, blur } => match plate_image(path, w, h, *blur, cache) {
            Some(plate) => blend_plate(fg, m, &plate),
            None => blend_plate(fg, m, &RgbaImage::from_pixel(w, h, image::Rgba([245, 245, 245, 255]))),
        },
    }
}

/// 去背景色污染，并限制放大倍数。
///
/// 严格公式是 `(src - (1-a)·bg) / a`：a 越小分母越接近 0，减完再除会把
/// 传感器 1 个色阶的量化误差放大成几十上百 —— 边缘上就是一颗颗高饱和彩点，
/// 也就是用户说的"头发外缘、衣领上的斑点"。
/// 这里把结果限制在原像素上下 72 以内：该去的背景色去掉了，噪点放不出来。
#[inline]
fn clean_fg(src: f32, bg: f32, a: f32) -> f32 {
    let v = (src - (1.0 - a) * bg) / a;
    v.clamp(src - 72.0, src + 72.0).clamp(0.0, 255.0)
}

/// 透明输出：边缘去溢色，避免"贴纸感"的彩边。
fn to_alpha_out(fg: &RgbaImage, m: &Matte) -> RgbaImage {
    let n = (m.w * m.h) as usize;
    let mut out = RgbaImage::from_pixel(m.w, m.h, image::Rgba([0, 0, 0, 0]));
    let src: &[u8] = fg.as_raw();
    let dst: &mut [u8] = &mut *out;
    let b = m.bg;
    for i in 0..n {
        let a = m.alpha[i] as f32 / 255.0;
        let o = i * 4;
        if a <= 0.004 {
            continue;
        }
        if a >= 0.996 {
            dst[o] = src[o];
            dst[o + 1] = src[o + 1];
            dst[o + 2] = src[o + 2];
        } else {
            for c in 0..3 {
                dst[o + c] = clean_fg(src[o + c] as f32, b[c] as f32, a) as u8;
            }
        }
        dst[o + 3] = m.alpha[i];
    }
    out
}

fn blend_plate(fg: &RgbaImage, m: &Matte, plate: &RgbaImage) -> RgbaImage {
    let (w, h) = fg.dimensions();
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    let src: &[u8] = fg.as_raw();
    let pl: &[u8] = plate.as_raw();
    let dst: &mut [u8] = &mut *out;
    let b = m.bg;
    let n = (w * h) as usize;
    for i in 0..n {
        let a = m.alpha[i] as f32 / 255.0;
        let o = i * 4;
        if a <= 0.004 {
            dst[o] = pl[o];
            dst[o + 1] = pl[o + 1];
            dst[o + 2] = pl[o + 2];
            continue;
        }
        if a >= 0.996 {
            dst[o] = src[o];
            dst[o + 1] = src[o + 1];
            dst[o + 2] = src[o + 2];
            continue;
        }
        for c in 0..3 {
            let fgc = clean_fg(src[o + c] as f32, b[c] as f32, a);
            let v = fgc * a + pl[o + c] as f32 * (1.0 - a);
            dst[o + c] = v.clamp(0.0, 255.0) as u8;
        }
        dst[o + 3] = 255;
    }
    out
}

fn plate_gradient(w: u32, h: u32, from: [u8; 3], to: [u8; 3], angle: f32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([from[0], from[1], from[2], 255]));
    let rad = angle.to_radians();
    let (sa, ca) = (rad.sin(), rad.cos());
    let wf = w as f32;
    let hf = h as f32;
    // 投影范围归一化
    let corners = [(0.0, 0.0), (wf, 0.0), (0.0, hf), (wf, hf)];
    let proj: Vec<f32> = corners.iter().map(|(x, y)| x * ca + y * sa).collect();
    let pmin = proj.iter().cloned().fold(f32::INFINITY, f32::min);
    let pmax = proj.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let range = (pmax - pmin).max(1.0);
    let dst: &mut [u8] = &mut *out;
    for y in 0..h {
        for x in 0..w {
            let p = (x as f32 * ca + y as f32 * sa - pmin) / range;
            let t = p.clamp(0.0, 1.0);
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                dst[o + c] = (from[c] as f32 * (1.0 - t) + to[c] as f32 * t) as u8;
            }
            dst[o + 3] = 255;
        }
    }
    out
}

fn plate_image(
    path: &str,
    w: u32,
    h: u32,
    blur: f32,
    cache: &mut BgCache,
) -> Option<RgbaImage> {
    let hit = matches!(cache.as_ref(), Some((p, cw, ch, _)) if p == path && *cw == w && *ch == h);
    if !hit {
        let img = crate::imaging::decode::load_oriented(std::path::Path::new(path)).ok()?;
        let fitted = cover_crop(&img, w, h);
        *cache = Some((path.to_string(), w, h, fitted));
    }
    let mut plate = cache.as_ref()?.3.clone();
    if blur > 0.1 {
        blur_rgba(&mut plate, blur);
    }
    Some(plate)
}

fn cover_crop(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    }
    let s = (w as f32 / iw as f32).max(h as f32 / ih as f32);
    let nw = ((iw as f32 * s).round() as u32).max(w);
    let nh = ((ih as f32 * s).round() as u32).max(h);
    let tmp = imageops::resize(img, nw, nh, imageops::FilterType::Triangle);
    let x = (nw - w) / 2;
    let y = (nh - h) / 2;
    imageops::crop_imm(&tmp, x, y, w, h).to_image()
}

pub(crate) fn blur_rgba(img: &mut RgbaImage, sigma: f32) {
    let passes = sigma.round().clamp(1.0, 12.0) as usize;
    for _ in 0..passes {
        crate::imaging::adjust::gauss5(img);
    }
}
