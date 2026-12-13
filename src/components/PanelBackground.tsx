import Slider from "./Slider";
import type { Bg, MatteOpts } from "../types";

const COLORS: { name: string; rgb: [number, number, number] }[] = [
  { name: "白", rgb: [255, 255, 255] },
  { name: "证件蓝", rgb: [67, 122, 190] },
  { name: "深蓝", rgb: [30, 60, 130] },
  { name: "证件红", rgb: [190, 45, 50] },
  { name: "浅灰", rgb: [228, 230, 233] },
  { name: "深灰", rgb: [58, 62, 70] },
  { name: "米色", rgb: [242, 234, 216] },
  { name: "墨绿", rgb: [40, 80, 66] },
];

interface Props {
  bg: Bg;
  setBg: (b: Bg) => void;
  opts: MatteOpts;
  setOpts: (o: MatteOpts) => void;
  onAutoMatte: () => void;
  onResetMatte: () => void;
  brushMode: "off" | "fg" | "bg";
  setBrushMode: (m: "off" | "fg" | "bg") => void;
  brushSize: number;
  setBrushSize: (n: number) => void;
  hardness: number;
  setHardness: (n: number) => void;
  onPickBgImage: () => void;
  onnx: boolean;
  busy: boolean;
}

export default function PanelBackground({
  bg,
  setBg,
  opts,
  setOpts,
  onAutoMatte,
  onResetMatte,
  brushMode,
  setBrushMode,
  brushSize,
  setBrushSize,
  hardness,
  setHardness,
  onPickBgImage,
  onnx,
  busy,
}: Props) {
  const solid = bg.kind === "solid" ? bg.color : null;
  const same = (c: [number, number, number]) =>
    !!solid && solid[0] === c[0] && solid[1] === c[1] && solid[2] === c[2];

  return (
    <>
      <div className="sec">
        <div className="sec-title">抠图</div>
        <div className="row">
          <button className="btn primary wide" onClick={onAutoMatte} disabled={busy}>
            一键抠图
          </button>
          <button className="btn sm" onClick={onResetMatte} disabled={busy}>
            还原
          </button>
        </div>
        <div className="hint">
          {onnx
            ? "已检测到 matte_onnx.dll，走 AI 分割模型。"
            : "未安装 ONNX 模型，使用内置洪泛算法（纯色/渐变影棚背景效果最好）。"}
        </div>
        <div style={{ marginTop: 10 }}>
          <Slider
            label="容差"
            value={opts.tolerance}
            min={0}
            max={100}
            onChange={(v) => setOpts({ ...opts, tolerance: v })}
          />
          <Slider
            label="边缘收缩 / 扩张"
            value={opts.edge}
            min={-100}
            max={100}
            onChange={(v) => setOpts({ ...opts, edge: v })}
          />
          <Slider
            label="羽化"
            value={opts.feather}
            min={0}
            max={100}
            onChange={(v) => setOpts({ ...opts, feather: v })}
          />
        </div>
      </div>

      <div className="sec">
        <div className="sec-title">背景</div>
        <div className="row tight">
          <button
            className={`btn sm ${bg.kind === "keep" ? "active" : ""}`}
            onClick={() => setBg({ kind: "keep" })}
          >
            保留
          </button>
          <button
            className={`btn sm ${bg.kind === "transparent" ? "active" : ""}`}
            onClick={() => setBg({ kind: "transparent" })}
          >
            透明
          </button>
          <button
            className={`btn sm ${bg.kind === "blur" ? "active" : ""}`}
            onClick={() => setBg({ kind: "blur", sigma: 6 })}
          >
            原图虚化
          </button>
          <button className="btn sm" onClick={onPickBgImage}>
            选背景图…
          </button>
        </div>

        <div className="swatches">
          {COLORS.map((c) => (
            <button
              key={c.name}
              title={c.name}
              className={`sw ${same(c.rgb) ? "active" : ""}`}
              style={{ background: `rgb(${c.rgb[0]},${c.rgb[1]},${c.rgb[2]})` }}
              onClick={() => setBg({ kind: "solid", color: c.rgb })}
            />
          ))}
        </div>

        <div className="row tight" style={{ marginTop: 8 }}>
          <button
            className="btn sm"
            onClick={() =>
              setBg({
                kind: "gradient",
                from: [214, 232, 248],
                to: [255, 255, 255],
                angle: 90,
              })
            }
          >
            浅蓝渐变
          </button>
          <button
            className="btn sm"
            onClick={() =>
              setBg({
                kind: "gradient",
                from: [40, 60, 110],
                to: [130, 160, 210],
                angle: 90,
              })
            }
          >
            深蓝渐变
          </button>
        </div>

        {bg.kind === "blur" && (
          <div style={{ marginTop: 10 }}>
            <Slider
              label="虚化强度"
              value={bg.sigma}
              min={1}
              max={24}
              onChange={(v) => setBg({ kind: "blur", sigma: v })}
            />
          </div>
        )}
        {bg.kind === "image" && (
          <div style={{ marginTop: 10 }}>
            <Slider
              label="背景图虚化"
              value={bg.blur}
              min={0}
              max={24}
              onChange={(v) => setBg({ ...bg, blur: v })}
            />
            <div className="legend-note">{bg.path.split(/[\\/]/).pop()}</div>
          </div>
        )}
      </div>

      <div className="sec">
        <div className="sec-title">修边画笔</div>
        <div className="row tight">
          <button
            className={`btn sm ${brushMode === "off" ? "active" : ""}`}
            onClick={() => setBrushMode("off")}
          >
            关闭
          </button>
          <button
            className={`btn sm ${brushMode === "fg" ? "active" : ""}`}
            onClick={() => setBrushMode("fg")}
          >
            找回主体
          </button>
          <button
            className={`btn sm ${brushMode === "bg" ? "active" : ""}`}
            onClick={() => setBrushMode("bg")}
          >
            擦掉背景
          </button>
        </div>
        <div style={{ marginTop: 10 }}>
          <Slider
            label="笔刷大小"
            value={brushSize}
            min={4}
            max={260}
            onChange={setBrushSize}
          />
          <Slider
            label="硬度"
            value={Math.round(hardness * 100)}
            min={0}
            max={100}
            onChange={(v) => setHardness(v / 100)}
          />
        </div>
        <div className="hint">
          开启后在画面上涂抹即可。发丝和半透明边缘建议用小笔刷 + 低硬度。
        </div>
      </div>
    </>
  );
}
