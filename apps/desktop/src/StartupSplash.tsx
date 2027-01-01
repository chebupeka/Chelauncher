import { invoke } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef } from "react";
import { useAppearance } from "./prism/appearance";
import { drawStamp } from "./prism/sky";
import { loadArt } from "./prism/art";
import { themes } from "./prism/theme";
import { createLens, type Lens } from "./prism/lens";
import startupIsland from "./assets/scenes/startup-island.png";

export function StartupSplash() {
  const { prism, theme } = useAppearance();
  const stamp = useRef<HTMLCanvasElement>(null);
  function showSplash() {
    if ("__TAURI_INTERNALS__" in window) {
      void invoke("show_startup_splash").catch(console.error);
    }
  }

  useLayoutEffect(() => {
    if (!prism) return;
    const pen = stamp.current?.getContext("2d");
    if (!pen) { showSplash(); return; }
    let active = true;
    const start = performance.now();
    let frame = 0, last = start;
    let lens: Lens | null | undefined;
    const paint = (now: number) => {
      if (now-last > 39 && !document.hidden) {
        if (lens===undefined && now-start>500) {
          try { lens = createLens(); } catch { lens = null; }
        }
        drawStamp(pen,(now-start)/1000,theme,lens);
        last = now;
      }
      frame = requestAnimationFrame(paint);
    };
    void loadArt([themes[theme].stamp]).then(() => {
      if (!active) return;
      drawStamp(pen,0,theme);
      showSplash();
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) frame = requestAnimationFrame(paint);
    });
    return () => { active = false; cancelAnimationFrame(frame); lens?.dispose(); };
  }, [prism,theme]);

  return <main className="startup-splash" aria-label="Загрузка Chelauncher">
    {prism
      ? <canvas ref={stamp} className="prism-stamp" aria-hidden="true" width="1060" height="604" />
      : <img className="startup-art" src={startupIsland} alt="" draggable={false} onLoad={showSplash} onError={showSplash} />}
    <div className="startup-pill" role="status" aria-live="polite">
      <strong>Chelauncher</strong>
      <span className="startup-dot" aria-hidden="true" />
      <span>Загрузка…</span>
    </div>
  </main>;
}
