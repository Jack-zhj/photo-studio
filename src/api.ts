import { invoke } from "@tauri-apps/api/core";
import type {
  Adjust,
  Bg,
  Caps,
  LayoutSpec,
  MatteOpts,
  OpenedImage,
  PoolItem,
  Stroke,
} from "./types";

export const capabilities = () => invoke<Caps>("capabilities");

export const openPhoto = () => invoke<OpenedImage | null>("open_photo");

export const applyEdits = (id: string, adjust: Adjust, bg: Bg) =>
  invoke<string>("apply", { id, adjust, bg });

export const autoMatte = (id: string, opts: MatteOpts) =>
  invoke<string>("auto_matte", { id, opts });

export const brush = (id: string, stroke: Stroke) =>
  invoke<string>("brush", { id, stroke });

export const resetMatte = (id: string) => invoke<string>("reset_matte", { id });

export const pickPool = () => invoke<PoolItem[]>("pick_pool");

export const clearPool = () => invoke<void>("clear_pool");

export const pickBackgroundImage = () =>
  invoke<string | null>("pick_background_image");

export const renderLayout = (spec: LayoutSpec) =>
  invoke<string>("render_layout", { spec });

export const exportPhoto = (id: string, format: string, quality: number) =>
  invoke<string | null>("export_photo", { id, format, quality });

export const exportLayout = (spec: LayoutSpec, format: string, quality: number) =>
  invoke<string | null>("export_layout", { spec, format, quality });
