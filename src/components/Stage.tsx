import { useRef } from "react";
import type { Stroke } from "../types";

interface Props {
  src: string;
  brushMode: "off" | "fg" | "bg";
  brushSize: number;
  hardness: number;
  onBrush: (s: Stroke) => void;
}

export default function Stage({ src, brushMode, brushSize, hardness, onBrush }: Props) {
  const imgRef = useRef<HTMLImageElement>(null);
  const drawing = useRef(false);

  const emit = (clientX: number, clientY: number) => {
    const img = imgRef.current;
    if (!img || !img.naturalWidth) return;
    const rect = img.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    // 显示坐标 -> 图像自然坐标
    const scale = img.naturalWidth / rect.width;
    const x = (clientX - rect.left) * scale;
    const y = (clientY - rect.top) * scale;
    if (x < 0 || y < 0 || x > img.naturalWidth || y > img.naturalHeight) return;
    onBrush({ x, y, r: brushSize * scale, mode: brushMode === "bg" ? "bg" : "fg", hardness });
  };

  return (
    <>
      <img
        ref={imgRef}
        className={`stage-img${brushMode !== "off" ? " brushing" : ""}`}
        src={src}
        alt="预览"
        draggable={false}
        onPointerDown={(e) => {
          if (brushMode === "off") return;
          drawing.current = true;
          e.currentTarget.setPointerCapture(e.pointerId);
          emit(e.clientX, e.clientY);
        }}
        onPointerMove={(e) => {
          if (!drawing.current || brushMode === "off") return;
          emit(e.clientX, e.clientY);
        }}
        onPointerUp={() => {
          drawing.current = false;
        }}
        onPointerCancel={() => {
          drawing.current = false;
        }}
      />
    </>
  );
}
