import { useEffect, useRef, useState } from "react";
import { launcherApi, readError, type Instance, type InstalledMod, type LaunchProgress, type LaunchStage, type ProcessExit } from "./api";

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
    let timer: number;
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
        if (next.running) return;
      } catch { /* The bar is informative only; the launch reports its own errors. */ }
      if (active) timer = window.setTimeout(poll, 350);
    }
    void poll();
    return () => { active = false; window.clearTimeout(timer); };
  }, []);

  async function cancel() {
    setCancelling(true);
    try { await launcherApi.cancelLaunch(); }
    catch (error) { onError(readError(error)); setCancelling(false); }
  }

  if (progress?.running) return null;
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
export function CrashDialog({ title, exit, onClose, retry, pack, openMods, onDisabled }: {
  title: string; exit: ProcessExit; onClose: () => void; retry?: () => void; pack?: Instance;
  openMods: (pack: Instance, query?: string) => void; onDisabled: (pack: Instance) => void;
}) {
  const [note, setNote] = useState("");
  const [suspect, setSuspect] = useState<InstalledMod>();
  const [busy, setBusy] = useState(false);
  const diagnosis = exit.diagnosis;
  useEffect(() => {
    let current = true;
    setSuspect(undefined);
    if (pack && diagnosis?.canDisable) {
      void launcherApi.modInventory(pack.id).then(rows => {
        const matches = rows.filter(r => r.enabled && r.modIds.includes(diagnosis.modId));
        if (current && matches.length === 1) setSuspect(pack.managedMods.find(m => m.enabled && m.filename === matches[0].filename));
      }).catch(() => { /* Keep the advice available when disk inspection fails. */ });
    }
    return () => { current = false; };
  }, [pack, diagnosis]);
  async function disable() {
    if (!pack || !suspect || busy) return;
    setBusy(true);
    try { onDisabled(await launcherApi.setModEnabled(pack.id, suspect.id, false)); }
    catch (error) { setNote(readError(error)); }
    finally { setBusy(false); }
  }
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
    const text = [`${title}: код завершения ${exit.code ?? "неизвестен"}`, diagnosis?.recommendation ?? exit.crashHint ?? "", diagnosis?.evidence, ...tail].filter(Boolean).join("\n");
    try { await navigator.clipboard.writeText(text); setNote("Скопировано"); }
    catch { setNote("Не удалось скопировать"); }
  }

  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="create-modal crash-dialog" data-glass role="alertdialog" aria-modal="true" aria-labelledby="crash-title" aria-describedby="crash-hint">
      <div className="modal-head"><div><span className="modal-kicker">{title.toLocaleUpperCase("ru-RU")}</span><h2 id="crash-title">Игра вылетела</h2></div><button className="icon-button" aria-label="Закрыть" onClick={onClose}>✕</button></div>
      <p id="crash-hint" className="crash-hint">{diagnosis?.recommendation ?? exit.crashHint ?? "Причину пока не удалось определить. Попробуйте запустить игру ещё раз."}</p>
      {diagnosis && pack && <section className="crash-diagnosis">
        <div>
          <button className="secondary-button" disabled={busy} onClick={() => openMods(pack)}>Моды сборки</button>
          {diagnosis.relatedId && !["java","minecraft","forge","neoforge","fabricloader","quilt_loader"].includes(diagnosis.relatedId)
            && <button className="secondary-button" disabled={busy} onClick={() => openMods(pack, diagnosis.relatedId!)}>Найти {diagnosis.relatedId}</button>}
          {suspect && <button className="secondary-button" disabled={busy} onClick={() => void disable()}>Отключить {diagnosis.modId}</button>}
        </div>
      </section>}
      {retry && <button className="secondary-button retry-vanilla" onClick={retry}>Повторить без оптимизаций</button>}
      <details className="fold crash-details">
        <summary>Подробности ошибки</summary>
        <div className="fold-body">
          <small>Код завершения · {exit.code ?? "неизвестен"}</small>
          {diagnosis?.evidence && <code>{diagnosis.evidence}</code>}
          {tail.length > 0 && <pre className="crash-log" tabIndex={0} aria-label="Последние строки лога">{tail.join("\n")}</pre>}
          <div className="panel-row">
            <button className="secondary-button" onClick={() => void copy()}>Скопировать</button>
            {exit.logFile && <button className="secondary-button" onClick={() => void openLog()}>Открыть лог</button>}
          </div>
        </div>
      </details>
      {note && <p className="settings-footnote" role="status">{note}</p>}
      <div className="modal-actions">
        <button className="primary-button" onClick={onClose} autoFocus>Понятно</button>
      </div>
    </div>
  </div>;
}
