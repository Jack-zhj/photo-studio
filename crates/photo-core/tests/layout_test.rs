use photo_core::imaging::layout;

const A4: (f32, f32) = (210.0, 297.0);
const MARGIN: f32 = 12.0;

fn grid(n: usize, gap: f32, aspect: f32) -> Vec<photo_core::imaging::Cell> {
    layout::grid(n, A4.0, A4.1, MARGIN, gap, aspect)
}

/// 选几张就该有几个格子，而且都在纸上、互不重叠。
#[test]
fn grid_fills_requested_count_without_overlap() {
    for n in 1..=20usize {
        let cells = grid(n, 6.0, 1.4);
        assert_eq!(cells.len(), n, "n={n} 格子数不对");
        for c in &cells {
            assert!(c.x >= MARGIN - 0.01, "n={n} 超出左边距");
            assert!(c.y >= MARGIN - 0.01, "n={n} 超出上边距");
            assert!(
                c.x + c.w <= A4.0 - MARGIN + 0.01,
                "n={n} 超出右边距：{}",
                c.x + c.w
            );
            assert!(
                c.y + c.h <= A4.1 - MARGIN + 0.01,
                "n={n} 超出下边距：{}",
                c.y + c.h
            );
        }
        for i in 0..n {
            for j in (i + 1)..n {
                let (a, b) = (&cells[i], &cells[j]);
                let overlap = a.x < b.x + b.w - 0.01
                    && b.x < a.x + a.w - 0.01
                    && a.y < b.y + b.h - 0.01
                    && b.y < a.y + a.h - 0.01;
                assert!(!overlap, "n={n} 第 {i} 格和第 {j} 格重叠");
            }
        }
    }
}

fn distinct(vals: impl Iterator<Item = f32>) -> usize {
    let mut v: Vec<i32> = vals.map(|x| (x * 100.0).round() as i32).collect();
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// A4 竖版 + 常见横图（3:2 左右）：8 张应该排成 2×4，10 张排成 2×5。
#[test]
fn eight_and_ten_photos_use_two_columns() {
    for n in [8usize, 10] {
        let cells = grid(n, 6.0, 1.5);
        let cols = distinct(cells.iter().map(|c| c.x));
        let rows = distinct(cells.iter().map(|c| c.y));
        // 张数正好整除：8 张也可能排 4 列 × 2 行，但那样格子又细又长，不该被选中
        assert!(cols <= 2, "n={n} 排了 {cols} 列，格子会太窄");
        assert_eq!(cols * rows, n, "n={n} 应该排满，不该有空位");
    }
}

/// 4 张横图在 A4 上必须是 2×2，不能排成一列四条横带（那样裁得只剩中间一条）。
#[test]
fn four_photos_on_a4_are_two_by_two() {
    let cells = grid(4, 6.0, 1.5);
    let cols = distinct(cells.iter().map(|c| c.x));
    let rows = distinct(cells.iter().map(|c| c.y));
    assert_eq!((cols, rows), (2, 2), "4 张排成了 {cols}×{rows}");
}

/// 5 张时最后一行只有一格 → 居中，不该贴在左边看着像漏了一格。
#[test]
fn last_row_is_centered() {
    let cells = grid(5, 6.0, 1.4);
    let rows = distinct(cells.iter().map(|c| c.y));
    assert!(rows >= 2);
    let last_y = cells.last().unwrap().y;
    let last: Vec<_> = cells.iter().filter(|c| (c.y - last_y).abs() < 0.5).collect();
    assert!(last.len() < cells.iter().filter(|c| (c.y - cells[0].y).abs() < 0.5).count());
    let c = last[0];
    let left = c.x - MARGIN;
    let right = A4.0 - MARGIN - (c.x + c.w);
    assert!(
        (left - right).abs() < 0.5,
        "最后一行没居中：左边 {left}，右边 {right}"
    );
}

/// 间距 0 也不能糊成一坨（相邻格子边界允许贴合，但不许重叠）。
#[test]
fn zero_gap_still_keeps_cells_separated() {
    let cells = grid(8, 0.0, 1.5);
    for i in 0..cells.len() {
        for j in (i + 1)..cells.len() {
            let (a, b) = (&cells[i], &cells[j]);
            let overlap = a.x < b.x + b.w - 0.01
                && b.x < a.x + a.w - 0.01
                && a.y < b.y + b.h - 0.01
                && b.y < a.y + a.h - 0.01;
            assert!(!overlap, "间距 0 时第 {i} 格和第 {j} 格重叠");
        }
    }
}

/// 同样的张数、同样的纸，照片是横是竖要能得到不同的排列。
#[test]
fn cell_shape_follows_photo_aspect() {
    let wide = layout::grid(2, 200.0, 200.0, MARGIN, 6.0, 1.9);
    let tall = layout::grid(2, 200.0, 200.0, MARGIN, 6.0, 0.55);
    let wide_cols = distinct(wide.iter().map(|c| c.x));
    let tall_cols = distinct(tall.iter().map(|c| c.x));
    assert_eq!(wide_cols, 1, "横图应上下叠放，实际 {wide_cols} 列");
    assert_eq!(tall_cols, 2, "竖图应左右并排，实际 {tall_cols} 列");
}

/// 一键版式：列数是钉死的，不管照片比例如何都不许被"自动挑列"改掉。
#[test]
fn preset_grid_keeps_fixed_columns() {
    let cases = [
        // 与界面上的「一键版式」一一对应（列 × 行）
        (4usize, 2usize, 2usize, 2usize),
        (6, 3, 3, 2),
        (8, 4, 4, 2),
        (9, 3, 3, 3),
        (10, 5, 5, 2),
        (19, 4, 4, 5),
    ];
    for (n, cols, want_cols, want_rows) in cases {
        let cells = layout::grid_cols(n, cols, A4.0, A4.1, MARGIN, 6.0);
        assert_eq!(cells.len(), n, "{n} 张格子数不对");
        // 按 y 分行统计（不能只看全局 distinct x：最后一行居中后 x 会和上面错开）
        let mut rows: Vec<(f32, usize)> = Vec::new();
        for c in &cells {
            if let Some(last) = rows.last_mut() {
                if (last.0 - c.y).abs() < 0.5 {
                    last.1 += 1;
                    continue;
                }
            }
            rows.push((c.y, 1));
        }
        assert_eq!(rows.len(), want_rows, "{n} 张排了 {} 行", rows.len());
        assert_eq!(rows[0].1, want_cols, "{n} 张首行是 {} 列", rows[0].1);
        for (i, (_, cnt)) in rows.iter().enumerate() {
            assert!(*cnt <= want_cols, "{n} 张第 {} 行有 {cnt} 格，超过列数", i + 1);
            // 只有最后一行允许不满（19 张的最后一行是 3 格）
            if i + 1 < rows.len() {
                assert_eq!(*cnt, want_cols, "{n} 张第 {} 行少了格子", i + 1);
            }
        }
        for c in &cells {
            assert!(c.x >= MARGIN - 0.01 && c.y >= MARGIN - 0.01, "{n} 张超出边距");
            assert!(c.x + c.w <= A4.0 - MARGIN + 0.01, "{n} 张超出右边距");
            assert!(c.y + c.h <= A4.1 - MARGIN + 0.01, "{n} 张超出下边距");
        }
    }
}

/// 19 张 = 4×5：最后一行只有 3 格，必须和上面**同宽**并整体居中。
/// （宽度被悄悄放大、或者贴到左边，都会看着像"漏了一格"）
#[test]
fn preset_19_last_row_keeps_width_and_centers() {
    let cells = layout::grid_cols(19, 4, A4.0, A4.1, MARGIN, 6.0);
    let w0 = cells[0].w;
    let last_y = cells.last().unwrap().y;
    let last: Vec<_> = cells
        .iter()
        .filter(|c| (c.y - last_y).abs() < 0.5)
        .collect();
    assert_eq!(last.len(), 3, "19 张 4 列的最后一行应该是 3 格");
    for c in &last {
        assert!(
            (c.w - w0).abs() < 0.01,
            "最后一行格子宽度变了：{} vs {w0}",
            c.w
        );
    }
    let first = last.first().unwrap();
    let tail = last.last().unwrap();
    let left = first.x - MARGIN;
    let right = A4.0 - MARGIN - (tail.x + tail.w);
    assert!(
        (left - right).abs() < 0.5,
        "最后一行没居中：左边 {left}，右边 {right}"
    );
}

/// 证件照排版：格子必须保持用户选的真实尺寸，整块在纸内居中。
#[test]
fn sheet_keeps_real_size_and_centers() {
    let cells = layout::sheet(10, 5, 25.0, 35.0, A4.0, A4.1, 3.0);
    assert_eq!(cells.len(), 10);
    for c in &cells {
        assert!(
            (c.w - 25.0).abs() < 0.01 && (c.h - 35.0).abs() < 0.01,
            "格子尺寸被改成了 {}×{}",
            c.w,
            c.h
        );
        assert!(c.x >= -0.01 && c.y >= -0.01, "格子跑到纸外");
        assert!(
            c.x + c.w <= A4.0 + 0.01 && c.y + c.h <= A4.1 + 0.01,
            "格子超出纸面"
        );
    }
    let min_x = cells.iter().map(|c| c.x).fold(f32::MAX, f32::min);
    let max_x = cells.iter().map(|c| c.x + c.w).fold(0.0, f32::max);
    assert!(
        ((min_x + max_x) * 0.5 - A4.0 * 0.5).abs() < 0.51,
        "水平没居中"
    );
    let min_y = cells.iter().map(|c| c.y).fold(f32::MAX, f32::min);
    let max_y = cells.iter().map(|c| c.y + c.h).fold(0.0, f32::max);
    assert!(
        ((min_y + max_y) * 0.5 - A4.1 * 0.5).abs() < 0.51,
        "垂直没居中"
    );
}

/// 自动铺满：算出来的列数行数排满后不能超过 A4。
#[test]
fn fit_grid_never_overflows_paper() {
    for (w, h) in [(25.0f32, 35.0f32), (33.0, 48.0), (35.0, 49.0), (35.0, 53.0)] {
        let (cols, rows) = layout::fit_grid(A4.0, A4.1, w, h, 3.0, 6.0);
        assert!(cols >= 1 && rows >= 1);
        let cells = layout::sheet(cols * rows, cols, w, h, A4.0, A4.1, 3.0);
        assert_eq!(cells.len(), cols * rows);
        for c in &cells {
            assert!(
                c.x + c.w <= A4.0 + 0.01 && c.y + c.h <= A4.1 + 0.01,
                "{w}×{h} 的 {cols}×{rows} 网格超出 A4"
            );
        }
    }
}
