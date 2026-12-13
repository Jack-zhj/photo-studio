export interface Adjust {
  exposure: number;
  contrast: number;
  highlights: number;
  shadows: number;
  saturation: number;
  vibrance: number;
  temperature: number;
  tint: number;
  sharpen: number;
  smooth: number;
  vignette: number;
  rotate: number;
  flip_h: boolean;
  flip_v: boolean;
}

export type Bg =
  | { kind: "keep" }
  | { kind: "transparent" }
  | { kind: "solid"; color: [number, number, number] }
  | {
      kind: "gradient";
      from: [number, number, number];
      to: [number, number, number];
      angle: number;
    }
  | { kind: "blur"; sigma: number }
  | { kind: "image"; path: string; blur: number };

export interface OpenedImage {
  id: string;
  name: string;
  width: number;
  height: number;
  data_url: string;
}

export interface PoolItem {
  id: string;
  name: string;
  width: number;
  height: number;
  data_url: string;
}

export interface Cell {
  x: number;
  y: number;
  w: number;
  h: number;
  image: string;
  fit: string;
  rotation: number;
  border: number;
  radius: number;
  shadow: boolean;
}

export interface LayoutSpec {
  paper_w: number;
  paper_h: number;
  dpi: number;
  background: [number, number, number];
  cells: Cell[];
}

export interface Stroke {
  x: number;
  y: number;
  r: number;
  mode: string;
  hardness: number;
}

export interface MatteOpts {
  tolerance: number;
  edge: number;
  feather: number;
  mode: string;
}

export interface Caps {
  onnx: boolean;
  preview_max: number;
}

export const defaultAdjust = (): Adjust => ({
  exposure: 0,
  contrast: 0,
  highlights: 0,
  shadows: 0,
  saturation: 0,
  vibrance: 0,
  temperature: 0,
  tint: 0,
  sharpen: 0,
  smooth: 0,
  vignette: 0,
  rotate: 0,
  flip_h: false,
  flip_v: false,
});

export const defaultMatteOpts = (): MatteOpts => ({
  tolerance: 30,
  edge: 0,
  feather: 35,
  mode: "auto",
});
