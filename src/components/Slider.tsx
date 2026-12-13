interface Props {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  onChange: (v: number) => void;
}

export default function Slider({
  label,
  value,
  min,
  max,
  step = 1,
  unit = "",
  onChange,
}: Props) {
  const shown = Math.abs(value) < 0.005 ? 0 : Math.round(value * 100) / 100;
  return (
    <div className="slider">
      <div className="slider-head">
        <span>{label}</span>
        <b>
          {shown}
          {unit}
        </b>
      </div>
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        onDoubleClick={() => onChange(0)}
      />
    </div>
  );
}
