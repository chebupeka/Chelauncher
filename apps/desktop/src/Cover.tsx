import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { readError, type Instance } from "./api";
import { Panel, ErrorNote } from "./Panel";

export function useCovers(packs: Instance[], resting = false) {
  const [values, setValues] = useState<Record<string, string | null>>({});
  const cache = useRef<Record<string, string | null>>({});
  function update(id: string, url: string | null) {
    cache.current = { ...cache.current, [id]: url };
    setValues(cache.current);
  }
  useEffect(() => {
    if (resting) {
      cache.current = {};
      setValues({});
      return;
    }
    const ids = new Set(packs.map((p) => p.id));
    cache.current = Object.fromEntries(Object.entries(cache.current).filter(([id]) => ids.has(id)));
    setValues(cache.current);
    const missing = [...ids].filter((id) => !Object.hasOwn(cache.current, id));
    let live = true;
    async function worker() {
      while (live) {
        const id = missing.shift();
        if (!id) return;
        try {
          const data = await invoke<string | null>("pack_cover", { instanceId: id });
          if (live && !Object.hasOwn(cache.current, id)) update(id, data);
        } catch {
          /* Keep the original scene. */
        }
      }
    }
    for (let i = 0; i < 3; i++) void worker();
    return () => {
      live = false;
    };
  }, [packs, resting]);
  return { values, update };
}

export function Cover({
  pack,
  current,
  saved,
  close,
}: {
  pack: Instance;
  current?: string | null;
  saved: (url: string | null) => void;
  close: () => void;
}) {
  const [url, setUrl] = useState(current ?? "");
  const [busy, setBusy] = useState(false);
  const [image, setImage] = useState<HTMLImageElement>();
  const [error, setError] = useState("");
  const [zoom, setZoom] = useState(100);
  const [crop, setCrop] = useState({ x: 50, y: 50 });
  const ref = useRef<HTMLCanvasElement>(null);
  const drag = useRef<{ pointer: number; left: number; top: number; x: number; y: number } | null>(null);
  const ready = !!image && image.src === url;
  useEffect(() => {
    if (!url) return;
    const img = new Image();
    let live = true;
    img.onload = () => {
      if (live) setImage(img);
    };
    img.onerror = () => {
      if (live) setError("Не удалось открыть картинку. Выберите другую.");
    };
    img.src = url;
    return () => {
      live = false;
    };
  }, [url]);
  const scale = image ? (Math.max(1280 / image.width, 720 / image.height) * zoom) / 100 : 0;
  const dx = (image?.width ?? 0) * scale - 1280;
  const dy = (image?.height ?? 0) * scale - 720;
  useLayoutEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ready || !image || !ctx) return;
    ctx.fillStyle = "#12141b";
    ctx.fillRect(0, 0, 1280, 720);
    ctx.drawImage(image, (-dx * crop.x) / 100, (-dy * crop.y) / 100, 1280 + dx, 720 + dy);
  }, [ready, image, dx, dy, crop]);
  function move(x: number, y: number) {
    setCrop({ x: Math.min(100, Math.max(0, x)), y: Math.min(100, Math.max(0, y)) });
  }
  async function pick(screenshot: boolean) {
    setBusy(true);
    setError("");
    try {
      const data = await invoke<string | null>("select_cover", { instanceId: pack.id, screenshot });
      if (data) {
        setUrl(data);
        setZoom(100);
        setCrop({ x: 50, y: 50 });
      }
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  }
  async function save(clear = false) {
    setBusy(true);
    setError("");
    try {
      const data = clear ? null : ref.current!.toDataURL("image/jpeg", 0.91);
      await invoke("set_pack_cover", { instanceId: pack.id, jpeg: data?.split(",")[1] ?? null });
      saved(data);
      close();
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Panel
      title="Обложка сборки"
      kicker={pack.displayName}
      close={close}
      busy={busy}
      footer={
        <>
          {current && (
            <button className="secondary-button" disabled={busy} onClick={() => void save(true)}>
              Стандартная обложка
            </button>
          )}
          <button className="primary-button" disabled={!ready || busy} onClick={() => void save()}>
            Сохранить
          </button>
        </>
      }
    >
      <div className="panel-row">
        <button className="secondary-button" disabled={busy} onClick={() => void pick(false)}>
          Выбрать картинку
        </button>
        <button className="secondary-button" disabled={busy} onClick={() => void pick(true)}>
          Скриншоты из игры
        </button>
      </div>
      <canvas
        ref={ref}
        width={1280}
        height={720}
        hidden={!ready}
        tabIndex={0}
        aria-label="Обложка. Двигайте мышью или стрелками"
        onPointerDown={(e) => {
          if (!ready || busy || e.button !== 0 || !e.isPrimary) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { pointer: e.pointerId, left: e.clientX, top: e.clientY, ...crop };
        }}
        onLostPointerCapture={() => {
          drag.current = null;
        }}
        onPointerMove={(e) => {
          const start = drag.current;
          if (!start || e.pointerId !== start.pointer || busy) return;
          const el = e.currentTarget;
          move(
            dx > 0.5 ? start.x - ((e.clientX - start.left) * 128000) / (el.clientWidth * dx) : 50,
            dy > 0.5 ? start.y - ((e.clientY - start.top) * 72000) / (el.clientHeight * dy) : 50,
          );
        }}
        onKeyDown={(e) => {
          if (busy) return;
          const step = e.shiftKey ? 10 : 2;
          const right = Number(e.key === "ArrowRight") - Number(e.key === "ArrowLeft");
          const down = Number(e.key === "ArrowDown") - Number(e.key === "ArrowUp");
          if (right || down) {
            e.preventDefault();
            move(dx > 0.5 ? crop.x - right * step : 50, dy > 0.5 ? crop.y - down * step : 50);
          }
        }}
        style={{
          width: "100%",
          height: "auto",
          border: "2px solid var(--ink)",
          cursor: dx > 0.5 || dy > 0.5 ? "grab" : "default",
          touchAction: "none",
        }}
      />
      {ready && (
        <div className="panel-row">
          <label className="panel-row grow">
            Масштаб{" "}
            <input
              className="grow"
              type="range"
              min={100}
              max={350}
              value={zoom}
              disabled={busy}
              onChange={(e) => setZoom(+e.target.value)}
            />
          </label>
          <button
            type="button"
            className="panel-action"
            disabled={busy || (zoom === 100 && crop.x === 50 && crop.y === 50)}
            onClick={() => {
              setZoom(100);
              setCrop({ x: 50, y: 50 });
            }}
          >
            Сбросить
          </button>
        </div>
      )}
      {!error && (
        <small>
          {ready
            ? dx > 0.5 || dy > 0.5
              ? "Перетащите картинку, чтобы выбрать кадр."
              : "Увеличьте картинку, чтобы выбрать кадр."
            : url
              ? "Открываем картинку…"
              : "Подойдут PNG, JPEG и WebP."}
        </small>
      )}
      <ErrorNote message={error} />
    </Panel>
  );
}
