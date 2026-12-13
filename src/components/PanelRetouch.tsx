import Slider from "./Slider";
import type { Adjust } from "../types";

interface Props {
  adjust: Adjust;
  onChange: (patch: Partial<Adjust>) => void;
  onReset: () => void;
}

export default function PanelRetouch({ adjust, onChange, onReset }: Props) {
  return (
    <>
      <div className="sec">
        <div className="sec-title">光影</div>
        <Slider
          label="曝光"
          value={adjust.exposure}
          min={-2}
          max={2}
          step={0.05}
          unit=" EV"
          onChange={(v) => onChange({ exposure: v })}
        />
        <Slider
          label="对比度"
          value={adjust.contrast}
          min={-100}
          max={100}
          onChange={(v) => onChange({ contrast: v })}
        />
        <Slider
          label="高光"
          value={adjust.highlights}
          min={-100}
          max={100}
          onChange={(v) => onChange({ highlights: v })}
        />
        <Slider
          label="阴影"
          value={adjust.shadows}
          min={-100}
          max={100}
          onChange={(v) => onChange({ shadows: v })}
        />
      </div>

      <div className="sec">
        <div className="sec-title">色彩</div>
        <Slider
          label="饱和度"
          value={adjust.saturation}
          min={-100}
          max={100}
          onChange={(v) => onChange({ saturation: v })}
        />
        <Slider
          label="自然饱和度"
          value={adjust.vibrance}
          min={-100}
          max={100}
          onChange={(v) => onChange({ vibrance: v })}
        />
        <Slider
          label="色温"
          value={adjust.temperature}
          min={-100}
          max={100}
          onChange={(v) => onChange({ temperature: v })}
        />
        <Slider
          label="色调"
          value={adjust.tint}
          min={-100}
          max={100}
          onChange={(v) => onChange({ tint: v })}
        />
      </div>

      <div className="sec">
        <div className="sec-title">细节</div>
        <Slider
          label="磨皮（保边平滑）"
          value={adjust.smooth}
          min={0}
          max={100}
          onChange={(v) => onChange({ smooth: v })}
        />
        <Slider
          label="锐化"
          value={adjust.sharpen}
          min={0}
          max={100}
          onChange={(v) => onChange({ sharpen: v })}
        />
        <Slider
          label="暗角"
          value={adjust.vignette}
          min={-100}
          max={100}
          onChange={(v) => onChange({ vignette: v })}
        />
        <div className="legend-note">磨皮只作用于主体（抠图后），背景不会被糊。</div>
      </div>

      <div className="sec">
        <div className="sec-title">几何</div>
        <div className="row tight">
          <button
            className="btn sm"
            onClick={() => onChange({ rotate: ((adjust.rotate || 0) + 90) % 360 })}
          >
            右转 90°
          </button>
          <button
            className="btn sm"
            onClick={() => onChange({ rotate: ((adjust.rotate || 0) + 270) % 360 })}
          >
            左转 90°
          </button>
          <button
            className={`btn sm ${adjust.flip_h ? "active" : ""}`}
            onClick={() => onChange({ flip_h: !adjust.flip_h })}
          >
            水平翻转
          </button>
          <button
            className={`btn sm ${adjust.flip_v ? "active" : ""}`}
            onClick={() => onChange({ flip_v: !adjust.flip_v })}
          >
            垂直翻转
          </button>
        </div>
        <div className="hint">双击任意滑块可归零。</div>
      </div>

      <div className="sec">
        <button className="btn wide" onClick={onReset}>
          重置全部修图参数
        </button>
      </div>
    </>
  );
}
