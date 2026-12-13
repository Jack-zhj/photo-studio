import type { Cell } from "./types";

export const TEMPLATES: { id: string; name: string; desc: string }[] = [
  { id: "id1", name: "一寸 8 张", desc: "25×35mm，6 寸相纸" },
  { id: "id2", name: "二寸 4 张", desc: "35×49mm，6 寸相纸" },
  { id: "grid3", name: "九宫格", desc: "3×3 等分" },
  { id: "grid2", name: "四宫格", desc: "2×2 等分" },
];

export const PAPERS: { id: string; name: string; size: [number, number] }[] = [
  { id: "6寸", name: "6 寸相纸 152×102", size: [152, 102] },
  { id: "5寸", name: "5 寸相纸 127×89", size: [127, 89] },
  { id: "A4", name: "A4 210×297", size: [210, 297] },
  { id: "方", name: "方形 150×150", size: [150, 150] },
];

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function buildCells(
  template: string,
  paper: [number, number],
  gap: number,
  margin: number,
  radius: number,
  border: number,
  shadow: boolean,
  poolIds: string[]
): Cell[] {
  const rects: Rect[] = [];
  if (template === "id1" || template === "id2") {
    const pw = template === "id1" ? 25 : 35;
    const ph = template === "id1" ? 35 : 49;
    const cols = Math.max(1, Math.floor((paper[0] - 2 * margin + gap) / (pw + gap)));
    const rows = Math.max(1, Math.floor((paper[1] - 2 * margin + gap) / (ph + gap)));
    const tw = cols * pw + (cols - 1) * gap;
    const th = rows * ph + (rows - 1) * gap;
    const ox = (paper[0] - tw) / 2;
    const oy = (paper[1] - th) / 2;
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        rects.push({ x: ox + c * (pw + gap), y: oy + r * (ph + gap), w: pw, h: ph });
      }
    }
  } else {
    const cols = template === "grid3" ? 3 : 2;
    const rows = template === "grid3" ? 3 : 2;
    const cw = (paper[0] - 2 * margin - (cols - 1) * gap) / cols;
    const ch = (paper[1] - 2 * margin - (rows - 1) * gap) / rows;
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        rects.push({ x: margin + c * (cw + gap), y: margin + r * (ch + gap), w: cw, h: ch });
      }
    }
  }

  return rects.map((r, i) => ({
    x: Math.round(r.x * 100) / 100,
    y: Math.round(r.y * 100) / 100,
    w: Math.round(r.w * 100) / 100,
    h: Math.round(r.h * 100) / 100,
    image: poolIds.length ? poolIds[i % poolIds.length] : "",
    fit: "cover",
    rotation: 0,
    border,
    radius,
    shadow,
  }));
}
