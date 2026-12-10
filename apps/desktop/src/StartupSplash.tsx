import { invoke } from "@tauri-apps/api/core";
import startupIsland from "./assets/scenes/startup-island.png";

export function StartupSplash() {
  function showSplash() {
    if ("__TAURI_INTERNALS__" in window) {
      void invoke("show_startup_splash").catch(console.error);
    }
  }

  return <main className="startup-splash" aria-label="Загрузка Chelauncher">
    <img className="startup-art" src={startupIsland} alt="" draggable={false} onLoad={showSplash} onError={showSplash} />
    <div className="startup-pill" role="status" aria-live="polite">
      <strong>Chelauncher</strong>
      <span className="startup-dot" aria-hidden="true" />
      <span>Загрузка…</span>
    </div>
  </main>;
}
