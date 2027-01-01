import { useEffect, useRef, useState } from "react";
import { launcherApi, readError, type LaunchProgress, type LaunchStage } from "./api";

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

import { Icon } from "./Icon";
import { useTray } from "./useTray";

export function useLaunchMeter(
  id: string | null,
  title: string,
  played: (id: string) => void,
  onError: (message: string) => void,
) {
  const [progress, setProgress] = useState<LaunchProgress | null>(null);
  const [speed, setSpeed] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const [dismissed, setDismissed] = useState(false);
  const presenting = useRef(false);
  const startBytes = useRef<number | null>(null);
  const samples = useRef<{ time: number; bytes: number }[]>([]);

  useEffect(() => {
    setProgress(null);
    setSpeed(0);
    setCancelling(false);
    setDismissed(false);
    startBytes.current = null;
    samples.current = [];
    if (!id) return;
    const session = id;
    let active = true;
    let recorded = false;
    let timer: number;
    async function poll() {
      try {
        const next = await launcherApi.launchProgress(presenting.current && !document.hidden);
        if (!active) return;
        startBytes.current ??= next.bytesReceived;
        const now = performance.now();
        // Speed over the last two seconds keeps the number steady between chunks.
        samples.current = [
          ...samples.current.filter((sample) => now - sample.time < 2000),
          { time: now, bytes: next.bytesReceived },
        ];
        const first = samples.current[0];
        const seconds = (now - first.time) / 1000;
        setSpeed(seconds > 0.4 ? Math.max(0, next.bytesReceived - first.bytes) / seconds : 0);
        setProgress(next);
        if (next.running && !recorded) {
          played(session);
          recorded = true;
        }
        if (next.running && !next.opening) return;
      } catch {
        /* The bar is informative only; the launch reports its own errors. */
      }
      if (active) timer = window.setTimeout(poll, recorded ? 115 : 220);
    }
    void poll();
    return () => {
      active = false;
      presenting.current = false;
      window.clearTimeout(timer);
    };
  }, [id]);

  async function cancel() {
    setCancelling(true);
    try {
      await launcherApi.cancelLaunch();
    } catch (error) {
      onError(readError(error));
      setCancelling(false);
    }
  }

  const percent =
    progress && progress.filesPlanned > 0
    ? Math.min(100, Math.floor((progress.filesDone / progress.filesPlanned) * 100))
      : null;
  const downloaded = progress && startBytes.current !== null ? progress.bytesReceived - startBytes.current : 0;
  const stage = progress?.stage ? stageLabels[progress.stage] : "Подготовка…";
  const starting = progress?.stage === "STARTING";
  const indeterminate = percent === null || starting;
  const running = !!id && !!progress?.running;
  const inFlight = !!id && id !== "repair" && !dismissed && (!running || !!progress?.opening);

  function background() {
    setDismissed(true);
    void launcherApi.keepLauncherVisible().catch(() => {});
  }

  return {
    id,
    title,
    percent,
    stage,
    starting,
    indeterminate,
    speed,
    downloaded,
    filesDone: progress?.filesDone ?? 0,
    filesPlanned: progress?.filesPlanned ?? 0,
    cancel,
    cancelling,
    running,
    boot: running ? progress?.boot : null,
    windowVisible: running && !!progress?.windowVisible,
    scene: progress?.scene,
    inFlight,
    presenting,
    background,
  };
}

export type Meter = ReturnType<typeof useLaunchMeter>;
export function LaunchButton({ meter: m }: { meter: Meter }) {
  const tray = useTray();
  const status = m.cancelling
    ? "Отменяем…"
    : m.running
      ? "В игре"
      : m.starting
        ? "Запуск…"
        : m.indeterminate
          ? "Подготовка…"
          : (m.id === "repair" ? "Проверка " : "Загрузка ") + m.percent + "%";
  return (
    <div ref={tray.ref} className="launch-button-wrap">
      <button
        className="play-button play-busy"
        aria-label={status}
        type="button"
        aria-expanded={tray.open}
        disabled={m.running}
        title={m.running ? m.title : "Показать ход запуска"}
        onClick={tray.toggle}
      >
        <span role="status">{status}</span>
        {!m.running && (
          <>
            <Icon name="chevron" size={14} />
            <span
              className="xp-bar"
              role="progressbar"
              aria-label="Подготовка игры"
              aria-valuenow={m.indeterminate ? undefined : (m.percent ?? undefined)}
            >
              <span
                className={m.indeterminate ? "indeterminate" : ""}
                style={m.indeterminate ? undefined : { width: m.percent + "%" }}
              />
            </span>
          </>
        )}
      </button>
      {tray.open && !m.running && (
        <section className="launch-details hud-tray" aria-label="Ход запуска">
          <strong>{m.title}</strong>
          <span>{m.stage}</span>
          <div className="launch-progress-numbers">
            {m.downloaded > 0 && <span>{megabytes(m.downloaded)} МБ</span>}
            {m.speed > 1024 && !m.starting && <span>{megabytes(m.speed)} МБ/с</span>}
          </div>
          {!m.starting && (
            <button className="secondary-button" disabled={m.cancelling} onClick={() => void m.cancel()}>
              Отменить запуск
            </button>
          )}
        </section>
      )}
    </div>
  );
}
