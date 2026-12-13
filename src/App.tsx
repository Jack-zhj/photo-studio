import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as api from "./api";
import { PAPERS, buildCells } from "./layout";
import { defaultAdjust, defaultMatteOpts } from "./types";
import type {
  Adjust,
  Bg,
  Caps,
  Cell,
  LayoutSpec,
  MatteOpts,
  OpenedImage,
  PoolItem,
  Stroke,
} from "./types";
import PanelBackground from "./components/PanelBackground";
import PanelLayout from "./components/PanelLayout";
import PanelRetouch from "./components/PanelRetouch";
import Stage from "./components/Stage";

type Mode = "retouch" | "bg" | "layout";

const MODES: { id: Mode; label: string }[] = [
  { id: "retouch", label: "修图" },
  { id: "bg", label: "换背景" },
  { id: "layout", label: "编排" },
];

export default function App() {
  const [mode, setMode] = useState<Mode>("retouch");
  const [caps, setCaps] = useState<Caps | null>(null);
  const [doc, setDoc] = useState<OpenedImage | null>(null);
  const [url, setUrl] = useState("");
  const [adjust, setAdjust] = useState<Adjust>(defaultAdjust());
  const [bg, setBg] = useState<Bg>({ kind: "keep" });
  const [opts, setOpts] = useState<MatteOpts>(defaultMatteOpts());
  const [brushMode, setBrushMode] = useState<"off" | "fg" | "bg">("off");
  const [brushSize, setBrushSize] = useState(60);
  const [hardness, setHardness] = useState(0.7);
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState("");

  const [pool, setPool] = useState<PoolItem[]>([]);
  const [template, setTemplate] = useState("id1");
  const [paperId, setPaperId] = useState("6寸");
  const [dpi, setDpi] = useState(300);
  const [gap, setGap] = useState(3);
  const [margin, setMargin] = useState(6);
  const [radius, setRadius] = useState(0.8);
  const [border, setBorder] = useState(0);
  const [shadow, setShadow] = useState(false);
  const [cells, setCells] = useState<Cell[]>([]);
  const [layoutUrl, setLayoutUrl] = useState("");
  const [format, setFormat] = useState("png");
  const [quality, setQuality] = useState(92);

  const toastTimer = useRef<number | undefined>(undefined);
  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(""), 3200);
  }, []);

  useEffect(() => {
    api
      .capabilities()
      .then(setCaps)
      .catch(() => setCaps(null));
  }, []);

  const paper = useMemo<[number, number]>(
    () => PAPERS.find((p) => p.id === paperId)?.size ?? [152, 102],
    [paperId]
  );
  const poolIds = useMemo(() => pool.map((p) => p.id), [pool]);

  // 模板参数变化时重建槽位，尽量保留已分配的照片
  useEffect(() => {
    setCells((prev) =>
      buildCells(template, paper, gap, margin, radius, border, shadow, poolIds).map(
        (c, i) => {
          const old = prev[i];
          if (old && old.image && poolIds.includes(old.image)) {
            return { ...c, image: old.image };
          }
          return c;
        }
      )
    );
  }, [template, paper, gap, margin, radius, border, shadow, poolIds]);

  // ---------------- 修图 / 换背景 实时预览 ----------------
  const seq = useRef(0);
  useEffect(() => {
    if (!doc) return;
    const my = ++seq.current;
    setBusy(true);
    const timer = window.setTimeout(() => {
      api
        .applyEdits(doc.id, adjust, bg)
        .then((u) => {
          if (my === seq.current && u) setUrl(u);
        })
        .catch((e) => {
          if (my === seq.current) showToast(String(e));
        })
        .finally(() => {
          if (my === seq.current) setBusy(false);
        });
    }, 80);
    return () => window.clearTimeout(timer);
  }, [doc, adjust, bg, showToast]);

  // ---------------- 编排预览 ----------------
  const spec = useMemo<LayoutSpec>(
    () => ({
      paper_w: paper[0],
      paper_h: paper[1],
      dpi,
      background: [255, 255, 255],
      cells,
    }),
    [paper, dpi, cells]
  );

  const lseq = useRef(0);
  useEffect(() => {
    if (mode !== "layout" || cells.length === 0) return;
    const my = ++lseq.current;
    setBusy(true);
    const timer = window.setTimeout(() => {
      api
        .renderLayout(spec)
        .then((u) => {
          if (my === lseq.current && u) setLayoutUrl(u);
        })
        .catch((e) => {
          if (my === lseq.current) showToast(String(e));
        })
        .finally(() => {
          if (my === lseq.current) setBusy(false);
        });
    }, 120);
    return () => window.clearTimeout(timer);
  }, [mode, spec, cells.length, showToast]);

  // ---------------- 操作 ----------------
  const openImage = async () => {
    try {
      const r = await api.openPhoto();
      if (!r) return;
      setDoc(r);
      setUrl(r.data_url);
      setAdjust(defaultAdjust());
      setBg({ kind: "keep" });
      setBrushMode("off");
    } catch (e) {
      showToast(String(e));
    }
  };

  const patchAdjust = (patch: Partial<Adjust>) =>
    setAdjust((a) => ({ ...a, ...patch }));

  const doAutoMatte = async () => {
    if (!doc) return;
    setBusy(true);
    try {
      const u = await api.autoMatte(doc.id, opts);
      if (u) setUrl(u);
      if (bg.kind === "keep") setBg({ kind: "transparent" });
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
    }
  };

  const doResetMatte = async () => {
    if (!doc) return;
    setBusy(true);
    try {
      const u = await api.resetMatte(doc.id);
      if (u) setUrl(u);
      setBg({ kind: "keep" });
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
    }
  };

  const brushing = useRef(false);
  const queued = useRef<Stroke | null>(null);
  const runBrush = useCallback(
    async (s: Stroke) => {
      if (!doc) return;
      brushing.current = true;
      try {
        const u = await api.brush(doc.id, s);
        if (u) setUrl(u);
      } catch (e) {
        showToast(String(e));
      } finally {
        brushing.current = false;
        const q = queued.current;
        queued.current = null;
        if (q) void runBrush(q);
      }
    },
    [doc, showToast]
  );

  const onBrush = useCallback(
    (s: Stroke) => {
      if (brushing.current) {
        queued.current = s;
        return;
      }
      void runBrush(s);
    },
    [runBrush]
  );

  const doPickBgImage = async () => {
    try {
      const p = await api.pickBackgroundImage();
      if (p) setBg({ kind: "image", path: p, blur: 0 });
    } catch (e) {
      showToast(String(e));
    }
  };

  const doPickPool = async () => {
    try {
      const added = await api.pickPool();
      if (added.length) setPool((prev) => [...prev, ...added]);
    } catch (e) {
      showToast(String(e));
    }
  };

  const doClearPool = async () => {
    try {
      await api.clearPool();
      setPool([]);
      setCells((prev) => prev.map((c) => ({ ...c, image: "" })));
    } catch (e) {
      showToast(String(e));
    }
  };

  const assign = (index: number, imageId: string) =>
    setCells((prev) =>
      prev.map((c, i) => (i === index ? { ...c, image: imageId } : c))
    );

  const doExport = async () => {
    setBusy(true);
    try {
      const p =
        mode === "layout"
          ? await api.exportLayout(spec, format, quality)
          : doc
            ? await api.exportPhoto(doc.id, format, quality)
            : null;
      if (p) showToast("已保存：" + p);
    } catch (e) {
      showToast(String(e));
    } finally {
      setBusy(false);
    }
  };

  // ---------------- 渲染 ----------------
  const showStage = mode !== "layout" && !!url;
  const canExport = mode === "layout" ? cells.length > 0 : !!doc;

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="dot" />
          PhotoStudio
        </div>
        <button className="btn" onClick={openImage}>
          打开照片
        </button>
        <span className="file-name">
          {doc ? `${doc.name} · ${doc.width}×${doc.height}` : "未打开图片"}
        </span>
        <div className="spacer" />
        {caps && (
          <span className={`chip ${caps.onnx ? "on" : ""}`}>
            {caps.onnx ? "ONNX 推理已就绪" : "ONNX 未安装 · 内置抠图"}
          </span>
        )}
        <select value={format} onChange={(e) => setFormat(e.target.value)}>
          <option value="png">PNG</option>
          <option value="jpeg">JPEG</option>
        </select>
        {format === "jpeg" && (
          <select value={quality} onChange={(e) => setQuality(Number(e.target.value))}>
            <option value={98}>质量 98</option>
            <option value={92}>质量 92</option>
            <option value={85}>质量 85</option>
            <option value={75}>质量 75</option>
          </select>
        )}
        <button className="btn primary" onClick={doExport} disabled={!canExport || busy}>
          导出
        </button>
      </header>

      <div className="work">
        <nav className="rail">
          {MODES.map((m) => (
            <button
              key={m.id}
              className={`rail-btn ${mode === m.id ? "active" : ""}`}
              onClick={() => {
                setMode(m.id);
                if (m.id !== "bg") setBrushMode("off");
              }}
            >
              <span className="ico">
                {m.id === "retouch" ? "◐" : m.id === "bg" ? "◧" : "▤"}
              </span>
              {m.label}
            </button>
          ))}
        </nav>

        <main className="stage">
          {mode === "layout" ? (
            layoutUrl ? (
              <img className="stage-img" src={layoutUrl} alt="排版预览" draggable={false} />
            ) : (
              <div className="empty">
                <h2>排版预览</h2>
                <div>先在右侧「照片池」添加照片，槽位会自动填充。</div>
              </div>
            )
          ) : showStage ? (
            <Stage
              src={url}
              brushMode={brushMode}
              brushSize={brushSize}
              hardness={hardness}
              onBrush={onBrush}
            />
          ) : (
            <div className="empty">
              <h2>还没有照片</h2>
              <div>点左上角「打开照片」开始，支持 JPG / PNG / WebP / TIFF。</div>
              <div>所有处理都在本地完成，不上传任何文件。</div>
            </div>
          )}
          {busy && <span className="busy">渲染中…</span>}
        </main>

        <aside className="panel">
          {mode === "retouch" && (
            <PanelRetouch
              adjust={adjust}
              onChange={patchAdjust}
              onReset={() => setAdjust(defaultAdjust())}
            />
          )}
          {mode === "bg" && (
            <PanelBackground
              bg={bg}
              setBg={setBg}
              opts={opts}
              setOpts={setOpts}
              onAutoMatte={doAutoMatte}
              onResetMatte={doResetMatte}
              brushMode={brushMode}
              setBrushMode={setBrushMode}
              brushSize={brushSize}
              setBrushSize={setBrushSize}
              hardness={hardness}
              setHardness={setHardness}
              onPickBgImage={doPickBgImage}
              onnx={!!caps?.onnx}
              busy={busy}
            />
          )}
          {mode === "layout" && (
            <PanelLayout
              template={template}
              setTemplate={setTemplate}
              paperId={paperId}
              setPaperId={setPaperId}
              dpi={dpi}
              setDpi={setDpi}
              gap={gap}
              setGap={setGap}
              margin={margin}
              setMargin={setMargin}
              radius={radius}
              setRadius={setRadius}
              border={border}
              setBorder={setBorder}
              shadow={shadow}
              setShadow={setShadow}
              pool={pool}
              cells={cells}
              onPickPool={doPickPool}
              onClearPool={doClearPool}
              onAssign={assign}
            />
          )}
        </aside>
      </div>

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
