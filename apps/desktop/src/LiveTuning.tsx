import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { readError, type GameTarget } from "./api";
import { ErrorNote } from "./Panel";
import { seriesResult } from "./benchSeries";
import { type Run, fpsGoals } from "./tuning";
import { timePlayed } from "./personalization";
import "./styles/cjava.css";

type Feature = "active" | "autoTune" | "adaptive" | "battery" | "minimized" | "warnings" | "overlay" | "mods";
type Options = { features: Feature[]; goal: number; cpuLimit: number; gpuLimit: number };
type Metrics = {
  frames: number;
  durationMs: number;
  p99Ms: number;
  windows: number;
  low: number;
  withCpu: number;
  withGpu: number;
  cpuBusy: number;
  gpuBusy: number;
  heapPressure: number;
  limited: number;
  ecoSamples: number;
  heapMib: number;
  peakHeap: number;
  peakCpu: number;
  peakGpu: number;
  hot: number;
  baseChunks: number;
  minChunks: number;
  changes: number;
  startCap: number;
};
type Result = {
  at: number;
  goal: number;
  metrics: Metrics;
  host: boolean;
  nextCap: number;
  advice: string[];
  mods: { file: string; ms: number }[];
};
type State = { supported: boolean; configured: boolean; options: Options; history: Result[]; warning: string | null };

const controls: [Feature, string][] = [
  ["autoTune", "Учитывать прошлые запуски"],
  ["adaptive", "Менять дальность по FPS"],
  ["battery", "Экономить заряд без розетки"],
  ["minimized", "Снижать нагрузку при сворачивании"],
  ["warnings", "Предупреждать о нагреве"],
  ["mods", "Измерять время запуска модов"],
];
const tips: Record<string, string> = {
  temperature: "Долго держалась высокая температура. Снизьте лимит FPS и проверьте охлаждение.",
  battery: "Работала экономия заряда. Для сравнения подключите питание.",
  limit: "Проверьте лимит FPS и вертикальную синхронизацию. Они могут ограничивать частоту кадров.",
  memory: "При просадках Java часто освобождала память. Проверьте раздел «Java и память».",
  cpu: "При просадках был загружен игровой поток. Уменьшите дальность симуляции.",
  gpu: "При просадках была загружена видеокарта. Снизьте качество графики или отключите шейдеры.",
  unknown: "Причина просадок пока неясна. Сравните запуск с модами и без них в «Тест FPS».",
  short: "Для вывода поиграйте в мире хотя бы полминуты.",
  stable: "Частота кадров обычно держалась около цели или выше.",
  startup: "Некоторые моды долго запускались.",
};
function evidence(runs: Run[]) {
  for (const run of runs) {
    if (!run.omitted?.length || !run.paired) continue;
    const pair = seriesResult(runs, run);
    if (
      !pair?.control ||
      pair.count !== 3 ||
      pair.delta === undefined ||
      pair.capped ||
      pair.overlap ||
      pair.delta < 10
    )
      continue;
    return (
      "В трёх парных тестах без " +
      run.omitted.join(", ") +
      " частота кадров была выше на " +
      Math.round(pair.delta) +
      "%."
    );
  }
}

function Summary({ result, mods }: { result: Result; mods?: string }) {
  const m = result.metrics;
  const fps = m.durationMs ? Math.round((m.frames * 1000) / m.durationMs) : 0;
  const readings = [m.peakCpu ? "CPU " + m.peakCpu + " °C" : "", m.peakGpu ? "GPU " + m.peakGpu + " °C" : ""].filter(
    Boolean,
  );
  const primary = result.advice.find((k) => tips[k]);
  return (
    <section className="live-report">
      <div className="panel-row">
        <strong className="grow">{fps ? fps + " FPS в среднем" : "Замер игры"}</strong>
        <small>{timePlayed(result.at)}</small>
      </div>
      {primary && <p data-alert={primary === "temperature" || undefined}>{tips[primary]}</p>}
      {result.nextCap > 0 && (
        <small>При следующем запуске с теми же настройками начнём с {result.nextCap} чанков.</small>
      )}
      {mods && <p>{mods}</p>}
      {result.mods.length > 0 && (
        <details className="fold">
          <summary>Время запуска модов</summary>
          <div className="fold-body">
            {result.mods.map((row) => (
              <div className="entry-time" key={row.file}>
                <span>{row.file}</span>
                <b>{row.ms.toLocaleString("ru-RU")} мс</b>
              </div>
            ))}
            <small>
              Здесь только те моды, у которых удалось измерить инициализацию. Сумма может отличаться от времени запуска
              игры.
            </small>
          </div>
        </details>
      )}
      <details className="fold">
        <summary>Подробности замера</summary>
        <div className="fold-body">
          {result.advice
            .filter((k) => tips[k] && k !== primary)
            .map((key) => (
              <p key={key}>{tips[key]}</p>
            ))}
          {m.durationMs > 0 && (
            <small>
              В мире {Math.round(m.durationMs / 1000)} с · цель {result.goal} FPS · P99 {m.p99Ms} мс
            </small>
          )}
          {m.baseChunks > 0 && m.minChunks > 0 && (
            <small>
              Дальность от {m.minChunks} до {m.baseChunks} чанков · изменений {m.changes}
            </small>
          )}
          {m.peakHeap > 0 && (
            <small>
              Память Java до {m.peakHeap} из {m.heapMib} МБ
            </small>
          )}
          {readings.length > 0 && <small>Пиковая температура · {readings.join(" · ")}</small>}
          {!result.host && <small>В этот раз Windows не передала данные об оборудовании.</small>}
          {m.low > 0 && (
            <small>
              Интервалы с просадками · {m.low} из {m.windows}.
            </small>
          )}
          {m.withCpu > 0 && (
            <small>
              При просадках игровой поток был загружен в {m.cpuBusy} из {m.withCpu} замеров.
            </small>
          )}
          {m.withGpu > 0 && (
            <small>
              Видеокарта была загружена в {m.gpuBusy} из {m.withGpu} замеров с просадками.
            </small>
          )}
          {m.heapPressure > 0 && <small>Частая очистка памяти совпала с просадками в {m.heapPressure} замерах.</small>}
        </div>
      </details>
    </section>
  );
}

export function LiveTuning({
  target,
  runs,
  goal,
  busy,
  setBusy,
}: {
  target: GameTarget;
  runs: Run[];
  goal: number;
  busy: boolean;
  setBusy: (next: boolean) => void;
}) {
  const [state, set] = useState<State>();
  const [error, warn] = useState("");
  const [view, choose] = useState(0);
  useEffect(() => {
    let active = true;
    choose(0);
    set(undefined);
    warn("");
    void invoke<State>("cjava_profile", { target, options: null, clear: false }).then(
      (s) => {
        if (active) set(s);
      },
      (e) => {
        if (active) warn(readError(e));
      },
    );
    return () => {
      active = false;
    };
  }, [target]);
  if (!state) return error ? <ErrorNote message={error} /> : <p role="status">Открываем CJAVA…</p>;
  if (!state.supported)
    return (
      <p className="panel-note">
        Для этой версии доступны обычные настройки графики. Помощник CJAVA поддерживает стабильные версии с 1.18 из
        списка лаунчера.
      </p>
    );
  const options = state.options;
  const active = (f: Feature) => options.features.includes(f);
  async function save(patch: Partial<Options>, clear = false) {
    setBusy(true);
    warn("");
    try {
      const updated = await invoke<State>("cjava_profile", { target, options: { ...options, ...patch }, clear });
      set(updated);
      if (clear) choose(0);
    } catch (e) {
      warn(readError(e));
    } finally {
      setBusy(false);
    }
  }
  const toggle = (f: Feature) =>
    void save({
      features: active(f) ? options.features.filter((k) => k !== f) : [...options.features, f],
      ...(!active(f) && f === "active" && !state.configured ? { goal } : {}),
    });
  const pick = (f: Feature, label: string) => (
    <label className="live-flag" key={f}>
      <input type="checkbox" checked={active(f)} disabled={busy} onChange={() => toggle(f)} />
      {label}
    </label>
  );
  return (
    <>
      <ErrorNote message={error || state.warning || ""} />
      <div className="live-options">
        <strong>{pick("active", "Помощник CJAVA")}</strong>
        {!active("active") && (
          <small>Подстраивает дальность под FPS во время игры. Исходные настройки мира сохраняются.</small>
        )}
        {active("active") && (
          <>
            <div className="panel-row">
              <span className="grow">Цель по FPS</span>
              {fpsGoals.map((n) => (
                <button
                  key={n}
                  className="panel-action"
                  disabled={busy}
                  aria-pressed={options.goal === n}
                  onClick={() => void save({ goal: n })}
                >
                  {n}
                </button>
              ))}
            </div>
            {pick("overlay", "Показывать FPS и память поверх игры")}
            {active("overlay") && (
              <small>
                Температура появится, если доступен датчик. Для панели подходит оконный режим или окно без рамок.
              </small>
            )}
            <details className="fold">
              <summary>Настроить помощника</summary>
              <div className="fold-body live-controls">
                {controls.map(([f, text]) => pick(f, text))}
                {active("warnings") && (
                  <div className="panel-row">
                    <span>Предупреждать от</span>
                    {(["cpuLimit", "gpuLimit"] as const).map((key) => (
                      <label key={key}>
                        {key === "cpuLimit" ? "CPU" : "GPU"}{" "}
                        <select
                          aria-label={key === "cpuLimit" ? "Порог CPU" : "Порог GPU"}
                          disabled={busy}
                          value={options[key]}
                          onChange={(e) => void save({ [key]: Number(e.target.value) })}
                        >
                          {(key === "cpuLimit" ? [75, 80, 85, 90, 95, 100] : [70, 75, 80, 85, 88, 90, 95]).map((t) => (
                            <option key={t} value={t}>
                              {t} °C
                            </option>
                          ))}
                        </select>
                      </label>
                    ))}
                  </div>
                )}
                <small>
                  {active("battery") && "На батарее до 60 FPS и 8 чанков. "}
                  {active("minimized") && "При сворачивании до 12 FPS. "}
                  {active("autoTune") && "Автоподбору нужны две игры с одинаковыми настройками."}
                </small>
              </div>
            </details>
          </>
        )}
      </div>
      {state.history.length > 0 && (
        <>
          {state.history.length > 1 && (
            <select aria-label="Замер CJAVA" value={view} disabled={busy} onChange={(e) => choose(+e.target.value)}>
              {state.history.map((run, i) => (
                <option value={i} key={run.at}>
                  {timePlayed(run.at)} · {run.goal} FPS
                </option>
              ))}
            </select>
          )}
          <Summary result={state.history[view] ?? state.history[0]} mods={evidence(runs)} />
          <details className="fold">
            <summary>Управление историей</summary>
            <div className="fold-body">
              <button className="danger-button" disabled={busy} onClick={() => void save({}, true)}>
                Стереть замеры CJAVA этой сборки
              </button>
            </div>
          </details>
        </>
      )}
    </>
  );
}
