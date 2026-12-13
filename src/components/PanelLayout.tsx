import Slider from "./Slider";
import { PAPERS, TEMPLATES } from "../layout";
import type { Cell, PoolItem } from "../types";

interface Props {
  template: string;
  setTemplate: (s: string) => void;
  paperId: string;
  setPaperId: (s: string) => void;
  dpi: number;
  setDpi: (n: number) => void;
  gap: number;
  setGap: (n: number) => void;
  margin: number;
  setMargin: (n: number) => void;
  radius: number;
  setRadius: (n: number) => void;
  border: number;
  setBorder: (n: number) => void;
  shadow: boolean;
  setShadow: (b: boolean) => void;
  pool: PoolItem[];
  cells: Cell[];
  onPickPool: () => void;
  onClearPool: () => void;
  onAssign: (index: number, imageId: string) => void;
}

export default function PanelLayout({
  template,
  setTemplate,
  paperId,
  setPaperId,
  dpi,
  setDpi,
  gap,
  setGap,
  margin,
  setMargin,
  radius,
  setRadius,
  border,
  setBorder,
  shadow,
  setShadow,
  pool,
  cells,
  onPickPool,
  onClearPool,
  onAssign,
}: Props) {
  return (
    <>
      <div className="sec">
        <div className="sec-title">模板</div>
        <div className="row tight">
          {TEMPLATES.map((t) => (
            <button
              key={t.id}
              className={`btn sm ${template === t.id ? "active" : ""}`}
              onClick={() => setTemplate(t.id)}
              title={t.desc}
            >
              {t.name}
            </button>
          ))}
        </div>
      </div>

      <div className="sec">
        <div className="sec-title">纸张与输出</div>
        <div className="row" style={{ marginBottom: 10 }}>
          <select value={paperId} onChange={(e) => setPaperId(e.target.value)}>
            {PAPERS.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <select value={dpi} onChange={(e) => setDpi(Number(e.target.value))}>
            <option value={300}>300 DPI</option>
            <option value={600}>600 DPI</option>
          </select>
        </div>
        <Slider label="间距" value={gap} min={0} max={20} step={0.5} unit=" mm" onChange={setGap} />
        <Slider
          label="边距"
          value={margin}
          min={0}
          max={25}
          step={0.5}
          unit=" mm"
          onChange={setMargin}
        />
        <Slider
          label="圆角"
          value={radius}
          min={0}
          max={10}
          step={0.2}
          unit=" mm"
          onChange={setRadius}
        />
        <Slider
          label="白边"
          value={border}
          min={0}
          max={6}
          step={0.1}
          unit=" mm"
          onChange={setBorder}
        />
        <div className="row tight" style={{ marginTop: 6 }}>
          <button
            className={`btn sm ${shadow ? "active" : ""}`}
            onClick={() => setShadow(!shadow)}
          >
            投影
          </button>
          <span className="legend-note">
            {cells.length} 个槽位
          </span>
        </div>
      </div>

      <div className="sec">
        <div className="sec-title">照片池</div>
        <div className="row">
          <button className="btn sm" onClick={onPickPool}>
            添加照片…
          </button>
          <button className="btn sm ghost" onClick={onClearPool} disabled={!pool.length}>
            清空
          </button>
        </div>
        <div className="thumbs">
          {pool.map((p) => (
            <div key={p.id} className="thumb" title={p.name}>
              <img src={p.data_url} alt={p.name} />
            </div>
          ))}
        </div>
        {!pool.length && (
          <div className="hint">还没有照片。添加后会自动填充到各个槽位。</div>
        )}
      </div>

      <div className="sec">
        <div className="sec-title">槽位分配</div>
        {cells.map((c, i) => (
          <div className="slot" key={i}>
            <span className="idx">{i + 1}</span>
            <select
              value={c.image}
              onChange={(e) => onAssign(i, e.target.value)}
            >
              <option value="">（空）</option>
              {pool.map((p, pi) => (
                <option key={p.id} value={p.id}>
                  {pi + 1}. {p.name}
                </option>
              ))}
            </select>
          </div>
        ))}
        {!cells.length && <div className="hint">当前模板没有生成槽位。</div>}
      </div>
    </>
  );
}
