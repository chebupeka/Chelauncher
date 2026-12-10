import { useEffect, useRef, useState } from "react";
import { launcherApi, readError, type LaunchProgress, type LaunchStage, type ProcessExit } from "./api";

const stageLabels: Record<LaunchStage, string> = {
  MINECRAFT: "Загрузка Minecraft",
  RESOURCES: "Подготовка ресурсов",
  JAVA: "Подготовка Java",
  LOADER: "Установка загрузчика модов",
  STARTING: "Запуск игры…",
};

function megabytes(bytes: number) {
  return (bytes / (1024 * 1024)).toLocaleString("ru-RU", { maximumFractionDigits: 1 });
}

/** Bottom bar shown while the game is downloaded and prepared, polled from the core. */
export function LaunchProgressBar({ title, onError }: { title: string; onError: (message: string) => void }) {
  const [progress, setProgress] = useState<LaunchProgress | null>(null);
  const [speed, setSpeed] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const startBytes = useRef<number | null>(null);
  const samples = useRef<{ time: number; bytes: number }[]>([]);

  useEffect(() => {
    let active = true;
    async function poll() {
      try {
        const next = await launcherApi.launchProgress();
        if (!active) return;
        startBytes.current ??= next.bytesReceived;
        const now = performance.now();
        // Speed over the last two seconds keeps the number steady between chunks.
        samples.current = [...samples.current.filter(sample => now - sample.time < 2000), { time: now, bytes: next.bytesReceived }];
        const first = samples.current[0];
        const seconds = (now - first.time) / 1000;
        setSpeed(seconds > 0.4 ? Math.max(0, next.bytesReceived - first.bytes) / seconds : 0);
        setProgress(next);
      } catch { /* The bar is informative only; the launch reports its own errors. */ }
    }
    void poll();
    const timer = window.setInterval(() => void poll(), 300);
    return () => { active = false; window.clearInterval(timer); };
  }, []);

  async function cancel() {
    setCancelling(true);
    try { await launcherApi.cancelLaunch(); }
    catch (error) { onError(readError(error)); setCancelling(false); }
  }

  const percent = progress && progress.filesPlanned > 0 ? Math.min(100, Math.round(progress.filesDone / progress.filesPlanned * 100)) : null;
  const downloaded = progress && startBytes.current !== null ? progress.bytesReceived - startBytes.current : 0;
  const stage = progress?.stage ? stageLabels[progress.stage] : "Подготовка…";
  const starting = progress?.stage === "STARTING";
  const indeterminate = percent === null || starting;
  // Shown like the in-game experience bar: the percent is the "level" above it.
  return <div className="launch-progress" role="status" aria-label="Подготовка игры">
    <span className="xp-level">{indeterminate ? "" : `${percent}%`}</span>
    <div className="xp-bar" aria-hidden="true"><span className={indeterminate ? "indeterminate" : ""} style={indeterminate ? undefined : { width: `${percent}%` }} /></div>
    <div className="launch-progress-row">
      <div className="launch-progress-text"><strong>{title}</strong><span>{stage}</span></div>
      <div className="launch-progress-numbers">
        {downloaded > 0 && <span>{megabytes(downloaded)} МБ</span>}
        {speed > 1024 && !starting && <span>{megabytes(speed)} МБ/с</span>}
      </div>
      <button className="secondary-button" disabled={cancelling || starting} onClick={() => void cancel()}>{cancelling ? "Отменяем…" : "Отмена"}</button>
    </div>
  </div>;
}

/** Explains why the game closed with an error and gives quick access to the log. */
export function CrashDialog({ title, exit, onClose }: { title: string; exit: ProcessExit; onClose: () => void }) {
  const [note, setNote] = useState("");
  const tail = exit.logTail ?? [];

  useEffect(() => {
    function closeOnEscape(event: KeyboardEvent) { if (event.key === "Escape") onClose(); }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  async function openLog() {
    if (!exit.logFile) return;
    try { await launcherApi.openLog(exit.logFile); }
    catch (error) { setNote(readError(error)); }
  }
  async function copy() {
    const text = [`${title}: код завершения ${exit.code ?? "неизвестен"}`, exit.crashHint ?? "", ...tail].filter(Boolean).join("\n");
    try { await navigator.clipboard.writeText(text); setNote("Скопировано"); }
    catch { setNote("Не удалось скопировать"); }
  }

  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="create-modal crash-dialog" data-glass role="alertdialog" aria-modal="true" aria-labelledby="crash-title" aria-describedby="crash-hint">
      <div className="modal-head"><div><span className="modal-kicker">{title.toLocaleUpperCase("ru-RU")} · КОД {exit.code ?? "?"}</span><h2 id="crash-title">Игра вылетела</h2></div><button className="icon-button" aria-label="Закрыть" onClick={onClose}>✕</button></div>
      <p id="crash-hint" className="crash-hint">{exit.crashHint ?? "Причина не определена. Смотрите лог ниже."}</p>
      {tail.length > 0 && <pre className="crash-log" tabIndex={0} aria-label="Последние строки лога">{tail.join("\n")}</pre>}
      {note && <p className="settings-footnote" role="status">{note}</p>}
      <div className="modal-actions">
        <button className="secondary-button" onClick={() => void copy()}>Скопировать</button>
        {exit.logFile && <button className="secondary-button" onClick={() => void openLog()}>Открыть лог</button>}
        <button className="primary-button" onClick={onClose} autoFocus>Понятно</button>
      </div>
    </div>
  </div>;
}
