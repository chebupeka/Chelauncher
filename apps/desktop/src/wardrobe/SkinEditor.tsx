import { useEffect, useRef, useState, type PointerEvent } from "react";
import { SkinViewer } from "../SkinViewer";
import { Panel, Tabs, ErrorNote } from "../Panel";
import type { Appearance } from "./library";
import { readImage, canvasOf } from "./texture";
import { readError } from "../api";

const areas: [string, number, number, number, number][] = [
  ["Вся текстура", 0, 0, 64, 64],
  ["Голова", 0, 0, 32, 16],
  ["Лицо", 8, 8, 8, 8],
  ["Волосы и шапка", 32, 0, 32, 16],
  ["Туловище", 16, 16, 24, 16],
  ["Куртка", 16, 32, 24, 16],
  ["Правая рука", 40, 16, 16, 16],
  ["Правый рукав", 40, 32, 16, 16],
  ["Левая рука", 32, 48, 16, 16],
  ["Левый рукав", 48, 48, 16, 16],
  ["Правая нога", 0, 16, 16, 16],
  ["Левая нога", 16, 48, 16, 16],
  ["Правая штанина", 0, 32, 16, 16],
  ["Левая штанина", 0, 48, 16, 16],
];
type Tool = "paint" | "erase" | "pick";
type Change = { x: number; y: number; before: ImageData; after: ImageData };
type Grid = { left: number; top: number; width: number; height: number };
export function SkinEditor({
  skin,
  apply,
  close,
}: {
  skin: Appearance;
  apply: (v: Appearance) => void;
  close: () => void;
}) {
  const [preview, setPreview] = useState(skin.url),
    [part, setPart] = useState(0),
    [tool, setTool] = useState<Tool>("paint");
  const [color, setColor] = useState("#84e7be"),
    [error, setError] = useState("");
  const [size, setSize] = useState<{ width: number; height: number }>();
  const [counts, setCounts] = useState([0, 0]);
  const view = useRef<HTMLCanvasElement>(null),
    source = useRef<CanvasRenderingContext2D | undefined>(undefined);
  const stack = useRef<{ undo: Change[][]; redo: Change[][] }>({ undo: [], redo: [] });
  const current = useRef<{ last?: [number, number]; changes: Map<number, Change> } | undefined>(undefined);
  useEffect(() => {
    let active = true;
    readImage(skin.url)
      .then((image) => {
        if (!active) return;
        const ctx = canvasOf(image.width, image.height);
        ctx.drawImage(image, 0, 0);
        source.current = ctx;
        setSize({ width: image.width, height: image.height });
      })
      .catch((e) => setError(readError(e)));
    return () => {
      active = false;
    };
  }, [skin.url]);
  const unit = (size?.width ?? 64) / 64;
  const [, x, y, w, h] = areas[part];
  const grid: Grid = {
    left: x * unit,
    top: y * unit,
    width: w * unit,
    height: Math.min(h * unit, (size?.height ?? 64) - y * unit),
  };
  function redraw() {
    const c = view.current?.getContext("2d"),
      src = source.current;
    if (!src || !c) return;
    const { left, top, width, height } = grid;
    c.clearRect(0, 0, width, height);
    c.drawImage(src.canvas, left, top, width, height, 0, 0, width, height);
  }
  useEffect(() => {
    redraw();
  }, [part, size]);
  function refresh() {
    if (!source.current) return;
    setPreview(source.current.canvas.toDataURL());
    redraw();
    setCounts([stack.current.undo.length, stack.current.redo.length]);
  }
  function finish() {
    if (!current.current) return;
    const changes = Array.from(current.current.changes.values());
    current.current = undefined;
    if (changes.length) {
      const history = stack.current;
      history.redo = [];
      history.undo.push(changes);
      while (
        history.undo.length > 50 ||
        (history.undo.length > 1 && history.undo.reduce((sum, c) => sum + c.length, 0) > 32768)
      )
        history.undo.shift();
      refresh();
    }
  }
  function paint(e: PointerEvent<HTMLCanvasElement>, start = false) {
    const src = source.current;
    if (!src || !e.isPrimary || (!current.current && !start)) return;
    const box = e.currentTarget.getBoundingClientRect();
    const u = Math.floor(((e.clientX - box.left) * grid.width) / box.width),
      v = Math.floor(((e.clientY - box.top) * grid.height) / box.height);
    if (u < 0 || v < 0 || u >= grid.width || v >= grid.height) return;
    const px = u + grid.left,
      py = v + grid.top;
    if (start) {
      if (tool === "pick" || e.button === 2) {
        const data = src.getImageData(px, py, 1, 1).data;
        setColor("#" + Array.from(data.slice(0, 3), (v) => v.toString(16).padStart(2, "0")).join(""));
        setTool("paint");
        return;
      }
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      current.current = { changes: new Map() };
    }
    const stroke = current.current!;
    const [sx, sy] = stroke.last ?? [px, py],
      steps = Math.max(1, Math.abs(px - sx), Math.abs(py - sy));
    for (let i = 1; i <= steps; i++) {
      const tx = sx + Math.round(((px - sx) * i) / steps),
        ty = sy + Math.round(((py - sy) * i) / steps);
      const key = tx + ty * src.canvas.width;
      if (stroke.changes.has(key)) continue;
      const before = src.getImageData(tx, ty, 1, 1);
      if (tool === "erase") src.clearRect(tx, ty, 1, 1);
      else {
        src.fillStyle = color;
        src.fillRect(tx, ty, 1, 1);
      }
      stroke.changes.set(key, { x: tx, y: ty, before, after: src.getImageData(tx, ty, 1, 1) });
    }
    stroke.last = [px, py];
    redraw();
  }
  function undo(redo = false) {
    const from = redo ? "redo" : "undo",
      to = redo ? "undo" : "redo";
    const changes = stack.current[from].pop();
    if (!changes) return;
    for (const c of changes) source.current!.putImageData(redo ? c.after : c.before, c.x, c.y);
    stack.current[to].push(changes);
    refresh();
  }
  return (
    <Panel
      title="Редактор скина"
      kicker={skin.name}
      wide
      close={close}
      className="skin-editor"
      footer={
        <>
          <button className="secondary-button" onClick={close}>
            Отмена
          </button>
          <button
            className="primary-button"
            disabled={!size || !counts[0]}
            onClick={() =>
              apply({ ...skin, url: preview, design: undefined, name: (skin.name + " · мой").slice(0, 60) })
            }
          >
            Готово
          </button>
        </>
      }
    >
      <div className="panel-row">
        <select aria-label="Область скина" value={part} onChange={(e) => setPart(+e.target.value)}>
          {areas.map(
            ([name, , top], i) =>
              top * unit < (size?.height ?? 64) && (
                <option key={i} value={i}>
                  {name}
                </option>
              ),
          )}
        </select>
        <Tabs<Tool>
          items={[
            ["paint", "Кисть"],
            ["erase", "Ластик"],
            ["pick", "Пипетка"],
          ]}
          value={tool}
          change={setTool}
        />
        <input
          type="color"
          aria-label="Цвет кисти"
          value={color}
          onChange={(e) => {
            setColor(e.target.value);
            setTool("paint");
          }}
        />
        <button className="panel-action" onClick={() => undo()} disabled={!counts[0]}>
          ↶ Отменить
        </button>
        <button className="panel-action" onClick={() => undo(true)} disabled={!counts[1]}>
          ↷ Вернуть
        </button>
      </div>
      <ErrorNote message={error} />
      <div className="skin-editor-grid">
        <div
          className="paint-sheet"
          style={{ width: "min(100%, " + Math.min(520, (360 * grid.width) / grid.height) + "px)" }}
        >
          <canvas
            aria-label="Карта пикселей"
            width={grid.width}
            height={grid.height}
            ref={view}
            onPointerDown={(e) => paint(e, true)}
            onPointerMove={(e) => paint(e)}
            onContextMenu={(e) => e.preventDefault()}
            onLostPointerCapture={finish}
            onPointerUp={finish}
            onPointerCancel={finish}
          />
          {grid.width <= 64 && <i style={{ backgroundSize: 100 / grid.width + "% " + 100 / grid.height + "%" }} />}
        </div>
        <div className="skin-inspector">
          <SkinViewer src={preview} slim={skin.model === "SLIM"} scale={7} />
          <small>Потяните модель, чтобы повернуть. Правая кнопка мыши берёт цвет с текстуры.</small>
        </div>
      </div>
    </Panel>
  );
}
