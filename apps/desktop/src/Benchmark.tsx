import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  launcherApi,
  readError,
  type FrameStats,
  type GameTarget,
  type Instance,
  type Profile,
  type VanillaMode,
} from "./api";
import { ErrorNote, Tabs } from "./Panel";
import { remember, targetKey, type Run } from "./tuning";
import { passes, dependants } from "./benchSeries";
import { usesVulkanMod } from "./boostRules";
import type { LabTarget } from "./PerformanceLab";

type Status = "preparing" | "waiting" | "armed" | "done";
type Result = {
  stats: FrameStats;
  javaMajor: number;
  heapMib: number;
  video: Record<string, string>;
  startupMs: number | null;
  fingerprint: string;
  composition: string;
  omitted: string[];
  renderAgent: boolean;
};
export function Benchmark({
  target,
  game,
  profile,
  pack,
  mode,
  busy,
  setBusy,
  recorded,
  finished,
}: {
  target: GameTarget;
  game: LabTarget;
  profile?: Profile;
  pack?: Instance;
  mode: VanillaMode;
  busy: boolean;
  setBusy: (active: boolean) => void;
  recorded: (r: Run[]) => void;
  finished: () => void;
}) {
  const [worlds, setWorlds] = useState<string[]>([]),
    [world, setWorld] = useState("");
  const [loading, setLoading] = useState(true);
  const [testMode, setMode] = useState(mode);
  const [omit, setOmit] = useState(new Set<string>());
  const [status, setStatus] = useState<Status>("preparing");
  const [error, setError] = useState("");
  const [filter, setFilter] = useState("");
  const [pair, setPair] = useState(true);
  const [phase, setPhase] = useState("");
  const [repeat, setRepeat] = useState(false);
  const canceled = useRef(false);
  const supported = /^(?:1\.2[01]|26\.\d+)(?:\.\d+)?$/.test(game.version);
  const mods = pack?.managedMods.filter((m) => m.enabled) ?? [];
  const both = pair && (game.loader === "VANILLA" || !!omit.size);
  const repetitions = world && repeat ? 3 : 1;
  const schedule = passes(both, repetitions);
  const missing = dependants(mods, omit);
  const unsupportedRenderer =
    game.version.startsWith("1.") && mods.some((m) => (both || !omit.has(m.id)) && usesVulkanMod(m));
  useEffect(() => {
    let live = true;
    setLoading(true);
    void invoke<string[]>("benchmark_worlds", { target })
      .then((names) => {
        if (live) {
          setWorlds(names);
          setWorld(names[0] ?? "");
        }
      })
      .catch((e) => {
        if (live) setError(readError(e));
      })
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [target]);
  useEffect(() => {
    if (!busy) return;
    let live = true;
    const id = setInterval(
      () =>
        void invoke<Status>("benchmark_status")
          .then((v) => {
            if (live) setStatus(v);
          })
          .catch(() => {}),
      800,
    );
    return () => {
      live = false;
      clearInterval(id);
    };
  }, [busy]);
  async function start() {
    if (!profile || loading || busy || missing.length || unsupportedRenderer) return;
    canceled.current = false;
    setError("");
    setBusy(true);
    const series = crypto.randomUUID();
    try {
      let next: Run[] = [];
      for (const [index, entry] of schedule.entries()) {
        if (canceled.current) break;
        const control = entry.phase === "before";
        const pass = both && game.loader === "VANILLA" ? (control ? "LEGACY" : "CJAVA") : testMode;
        const skip = control ? [] : [...omit];
        const description =
          game.loader === "VANILLA"
            ? pass === "CJAVA"
              ? "CJAVA"
              : "Legacy Java"
            : skip.length
              ? "Без выбранных модов"
              : "Все моды";
        setPhase((schedule.length > 1 ? index + 1 + " / " + schedule.length + " · " : "") + description);
        setStatus("preparing");
        const report = await invoke<Result>("run_benchmark", {
          target,
          profileId: profile.profileId,
          world: world || null,
          omit: skip,
          mode: pass,
        });
        next = remember({
          ...report.stats,
          key: targetKey(target),
          date: Date.now(),
          version: game.version,
          loader: game.loader,
          label: pack?.displayName ?? game.version,
          mode:
            description +
            (game.loader === "VANILLA" && pass === "CJAVA" && !report.renderAgent ? " (без агента отрисовки)" : ""),
          startupMs: report.startupMs ?? undefined,
          video: report.video,
          javaMajor: report.javaMajor,
          heapMib: report.heapMib,
          world: world || "Меню",
          omitted: report.omitted,
          fingerprint: report.fingerprint,
          composition: report.composition,
          phase: entry.phase,
          round: entry.round,
          repetitions,
          paired: both,
          series,
        });
        recorded(next);
      }
      if (next.length) finished();
    } catch (e) {
      setError(canceled.current ? "Тест остановлен. Завершённые проходы сохранены в истории." : readError(e));
    } finally {
      setBusy(false);
    }
  }
  async function signal() {
    try {
      await invoke("arm_benchmark");
      setStatus("armed");
    } catch (e) {
      setError(readError(e));
    }
  }
  if (!supported) return <p>Для теста выберите Minecraft 1.20, 1.21 или 26.x.</p>;
  if (loading) return <p role="status">Ищем миры…</p>;
  if (!profile) return <p>Перед тестом выберите профиль игрока.</p>;
  return (
    <>
      {busy ? (
        <>
          <h3>{phase}</h3>
          <p className="panel-note" role="status">
            {status === "preparing"
              ? "Готовим копию для теста…"
              : status === "waiting"
                ? "Когда игра загрузится, нажмите «Начать замер» и вернитесь в игру."
                : status === "armed"
                  ? "Оставайтесь в игре 75 секунд. Не двигайтесь и не сворачивайте окно."
                  : "Сохраняем результат…"}
          </p>
          <div className="panel-row">
            {status === "waiting" && (
              <button className="primary-button" onClick={() => void signal()}>
                Начать замер
              </button>
            )}
            <button
              className="secondary-button"
              onClick={() => {
                canceled.current = true;
                void launcherApi.cancelLaunch().catch((e) => setError(readError(e)));
              }}
            >
              Остановить тест
            </button>
          </div>
        </>
      ) : (
        <>
          <label className="panel-row">
            Где проверить FPS
            <select className="grow" value={world} onChange={(e) => setWorld(e.target.value)}>
              <option value="">Главное меню</option>
              {worlds.map((w) => (
                <option key={w} value={w}>
                  {w}
                </option>
              ))}
            </select>
          </label>
          <small>
            {world
              ? "Игра откроет копию мира. Во время теста стойте на месте."
              : "Тест покажет FPS только в меню. После загрузки вернитесь в лаунчер и начните замер."}
          </small>
          {game.loader === "VANILLA" ? (
            <>
              <label className="panel-item">
                <input type="checkbox" checked={pair} onChange={(e) => setPair(e.target.checked)} />
                Сравнить Legacy Java и CJAVA
              </label>
              {!pair && (
                <Tabs<VanillaMode>
                  items={[
                    ["LEGACY", "Legacy Java"],
                    ["CJAVA", "CJAVA"],
                  ]}
                  value={testMode}
                  change={setMode}
                />
              )}
            </>
          ) : (
            !!mods.length && (
              <details className="fold">
                <summary>Сравнить моды{omit.size ? " · исключено " + omit.size : ""}</summary>
                <div className="fold-body">
                  <small>Какие моды убрать из тестовой копии?</small>
                  <input
                    value={filter}
                    onChange={(e) => setFilter(e.target.value)}
                    aria-label="Найти мод для теста"
                    placeholder="Поиск модов"
                  />
                  <div className="panel-list" style={{ maxHeight: 175, overflow: "auto" }}>
                    {mods
                      .filter((m) => (m.filename + " " + m.displayName).toLowerCase().includes(filter.toLowerCase()))
                      .map((m) => (
                        <label key={m.id} className="panel-item">
                          <input
                            type="checkbox"
                            checked={omit.has(m.id)}
                            onChange={() =>
                              setOmit((set) => {
                                const s = new Set(set);
                                if (!s.delete(m.id)) s.add(m.id);
                                return s;
                              })
                            }
                          />
                          <div>
                            <strong title={m.filename}>{m.projectName || m.displayName || m.filename}</strong>
                          </div>
                        </label>
                      ))}
                  </div>
                  {!!missing.length && (
                    <div className="panel-note">
                      <p>
                        Для запуска копии также исключите зависимые моды ·{" "}
                        {missing.map((m) => m.projectName || m.displayName).join(", ")}
                      </p>
                      <button
                        className="panel-action"
                        onClick={() => setOmit(new Set([...omit, ...missing.map((m) => m.id)]))}
                      >
                        Добавить зависимые к исключениям
                      </button>
                    </div>
                  )}
                  {!!omit.size && (
                    <label className="panel-item">
                      <input type="checkbox" checked={pair} onChange={(e) => setPair(e.target.checked)} />
                      Сравнить с полной сборкой
                    </label>
                  )}
                </div>
              </details>
            )
          )}
          {!!missing.length && <ErrorNote message="В разделе «Сравнить моды» добавьте зависимые моды." />}
          {world && omit.size > 0 && <small>Если мод меняет мир, лучше выбрать главное меню.</small>}
          {world && (
            <label className="panel-item">
              <input type="checkbox" checked={repeat} onChange={(e) => setRepeat(e.target.checked)} />
              Сделать по три замера для точности
            </label>
          )}
          <small>
            {schedule.length === 1 ? "Один запуск" : "Запусков · " + schedule.length} по 75 секунд. Игра закроется сама.
          </small>
          {unsupportedRenderer && (
            <p className="panel-note" role="alert">
              Для замера исключите VulkanMod из теста и снимите «Сравнить с полной сборкой».
            </p>
          )}
          <div>
            <button
              className="primary-button"
              disabled={loading || !!missing.length || unsupportedRenderer}
              onClick={() => void start()}
            >
              Запустить {both ? "сравнение" : "тест"}
            </button>
          </div>
          <details className="fold">
            <summary>Как проходит тест</summary>
            <div className="fold-body">
              <p>Первые 15 секунд игра прогревается. Затем в течение минуты измеряем FPS и задержки.</p>
              <p>При переключении окон отсчёт начнётся заново. Копия мира удалится после теста.</p>
              <p>Для сравнения оставьте те же настройки и питание. Ограничение FPS может скрыть разницу.</p>
              {game.version.startsWith("1.") && <p>Для замера нужен OpenGL.</p>}
            </div>
          </details>
        </>
      )}
      <ErrorNote message={error} />
    </>
  );
}
