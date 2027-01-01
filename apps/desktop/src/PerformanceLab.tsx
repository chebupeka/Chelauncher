import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  loaderName,
  readError,
  type GameTarget,
  type Instance,
  type LoaderType,
  type Profile,
  type VanillaMode,
} from "./api";
import { Panel, Tabs, ErrorNote } from "./Panel";
import { readSamples } from "./vanillaPerformance";
import {
  fpsGoals,
  history,
  includeOlderSamples,
  measuredAdvice,
  labels,
  presets,
  pretty,
  recommend,
  videoProposal,
  targetKey,
  type Hardware,
  type Preset,
  type VideoState,
} from "./tuning";
import { PerformanceHistory } from "./PerformanceHistory";
import { LiveTuning } from "./LiveTuning";
import { Benchmark } from "./Benchmark";
import "./performance.css";

export type LabTarget = { id?: string; version: string; loader: LoaderType };
type Tab = "live" | "recommend" | "runtime" | "bench" | "history";
const gb = (n: number) => (n / 1024).toLocaleString("ru-RU", { maximumFractionDigits: 1 }) + " ГБ";
const deviceFallback: Hardware = {
  cpu: "Не определён",
  cores: 0,
  threads: 0,
  installedMib: 0,
  totalMib: 0,
  freeMib: 0,
  laptop: false,
  onBattery: false,
  gpus: [],
};
export function PerformanceLab({
  game,
  pack,
  profile,
  close,
  changed,
  mode,
}: {
  game: LabTarget;
  pack?: Instance;
  profile?: Profile;
  close: () => void;
  changed: (p: Instance) => void;
  mode: VanillaMode;
}) {
  const [tab, setTab] = useState<Tab>("recommend");
  const [hw, setHw] = useState<Hardware>();
  const [hwError, setHwError] = useState("");
  const [gpuId, setGpu] = useState(0);
  const [preset, setPreset] = useState<Preset>("balanced");
  const [selectedGoal, setGoal] = useState(60);
  const goal = preset === "laptop" ? 60 : selectedGoal;
  const [video, setVideo] = useState<VideoState>();
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [runs, setRuns] = useState(history);
  const target = useMemo<GameTarget>(
    () => (game.id ? { instanceId: game.id } : { minecraftVersion: game.version, loaderType: game.loader }),
    [game],
  );
  const key = targetKey(target);
  const gpu = hw?.gpus[gpuId];
  const advice = recommend(
    hw ?? deviceFallback,
    gpu,
    preset,
    goal,
    pack?.managedMods.filter((m) => m.enabled).length ?? 0,
    game.version,
  );
  const measured = measuredAdvice(runs, key, video?.current, goal, gpu?.hz);
  const { options, changes } = videoProposal(advice.values, video?.current ?? {});
  const tabs: [Tab, string][] = [
    ["recommend", "Оптимизатор"],
    ["live", "В игре"],
    ["bench", "Тест FPS"],
    ["history", "История"],
  ];
  if (pack) tabs.splice(1, 0, ["runtime", "Java и память"]);
  useEffect(() => {
    let current = true;
    void invoke<Hardware>("hardware_profile")
      .then((data) => {
        if (!current) return;
        setHw(data);
        setGpu(
          Math.max(
            0,
            data.gpus.findIndex((g) => g.width),
          ),
        );
        if (data.onBattery) setPreset("laptop");
      })
      .catch((e) => {
        if (current) {
          setHwError(readError(e));
          setHw(deviceFallback);
        }
      });
    void invoke<VideoState>("video_options", { target, desired: null, restore: false, expected: null })
      .then((data) => {
        if (current) setVideo(data);
      })
      .catch((e) => {
        if (current) setError(readError(e));
      });
    return () => {
      current = false;
    };
  }, [target]);
  async function apply(restore: boolean) {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      setVideo(
        await invoke<VideoState>("video_options", {
          target,
          desired: restore ? null : Object.fromEntries(changes),
          expected: restore ? null : video?.current,
          restore,
        }),
      );
      setMessage(restore ? "Предыдущие значения восстановлены." : "Графика изменится при следующем запуске.");
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Panel
      title="Производительность"
      kicker={(pack ? pack.displayName + " · " : "") + loaderName(game.loader) + " " + game.version}
      close={close}
      wide
      busy={busy}
      className="lab-dialog"
      footer={
        tab === "recommend" ? (
          <>
            <span className="panel-subtle">{message}</span>
            {video?.canRestore && (
              <button className="secondary-button" disabled={busy} onClick={() => void apply(true)}>
                Вернуть прежние
              </button>
            )}
            <button
              className="primary-button"
              disabled={busy || !hw || !changes.length}
              onClick={() => void apply(false)}
            >
              Применить графику
            </button>
          </>
        ) : undefined
      }
    >
      <Tabs items={tabs} value={tab} change={setTab} disabled={busy} />
      {tab === "recommend" && (
        <>
          {!hw ? (
            <p role="status">Проверяем компьютер…</p>
          ) : (
            <>
              <ErrorNote message={hwError} />
              <Tabs items={presets} value={preset} change={setPreset} disabled={busy} />
              <div className="panel-row">
                <strong>Цель по FPS</strong>
                {fpsGoals.map((n) => (
                  <button
                    key={n}
                    className="panel-action"
                    disabled={busy || (preset === "laptop" && n !== 60)}
                    title={preset === "laptop" && n !== 60 ? "Для цели выше 60 FPS смените профиль" : undefined}
                    aria-pressed={goal === n}
                    onClick={() => setGoal(n)}
                  >
                    {n}
                  </button>
                ))}
              </div>
              {!video ? (
                !error && <p role="status">Проверяем настройки игры…</p>
              ) : options.length === 0 ? (
                <p className="panel-note">Запустите игру один раз и закройте её. Тогда сможем подобрать графику.</p>
              ) : changes.length === 0 ? (
                <p className="panel-note" role="status">
                  Графика уже настроена для этого режима.
                </p>
              ) : (
                <>
                  <div className="lab-preview">
                    {changes.slice(0, 3).map(([k, v]) => (
                      <div key={k}>
                        <small>{labels[k]}</small>
                        <span>
                          {pretty(k, video.current[k])} → <strong>{pretty(k, v)}</strong>
                        </span>
                      </div>
                    ))}
                  </div>
                  {changes.some(([k, v]) => k === "simulationDistance" && +v < +video.current[k]) && (
                    <small>Дальние фермы и мобы будут замирать раньше.</small>
                  )}
                  {changes.some(([k]) => k === "enableVsync") && (
                    <small>Без синхронизации на экране могут быть разрывы изображения.</small>
                  )}
                  {changes.length > 3 && (
                    <details className="fold">
                      <summary>Все изменения · {changes.length}</summary>
                      <div className="fold-body">
                        <table className="lab-table">
                          <thead>
                            <tr>
                              <th>Настройка</th>
                              <th>Сейчас</th>
                              <th>После</th>
                            </tr>
                          </thead>
                          <tbody>
                            {changes.map(([k, v]) => (
                              <tr key={k}>
                                <td>{labels[k]}</td>
                                <td>{pretty(k, video.current[k])}</td>
                                <td className="changed">{pretty(k, v)}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </details>
                  )}
                </>
              )}
              {advice.memoryWarning && (
                <p role="status" className="panel-note">
                  {advice.memoryWarning}
                </p>
              )}
              <details className="fold">
                <summary>Почему такие настройки</summary>
                <div className="fold-body">
                  {measured && <p className="panel-note">{measured}</p>}
                  <p>
                    Память для игры · {gb(advice.memory)}
                    {pack ? " на вкладке «Java и память»." : " в настройках запуска."}
                  </p>
                  {!options.length && advice.values.renderDistance && (
                    <p>Рекомендуемая прорисовка · {pretty("renderDistance", advice.values.renderDistance)}</p>
                  )}
                  {advice.reasons.map((reason) => (
                    <p key={reason}>{reason}</p>
                  ))}
                </div>
              </details>
              <details className="fold">
                <summary>Мой компьютер</summary>
                <div className="fold-body">
                  <div className="lab-specs">
                    <div>
                      <small>Процессор</small>
                      <strong>{hw.cpu}</strong>
                      <small>
                        {hw.cores || "—"} ядер · {hw.threads || "—"} потоков
                      </small>
                    </div>
                    <div>
                      <small>Видеокарта</small>
                      {hw.gpus.length > 1 ? (
                        <select
                          aria-label="Видеокарта для расчёта"
                          value={gpuId}
                          onChange={(e) => setGpu(Number(e.target.value))}
                        >
                          {hw.gpus.map((g, i) => (
                            <option key={i} value={i}>
                              {g.name}
                            </option>
                          ))}
                        </select>
                      ) : (
                        <strong>{gpu?.name ?? "Нет данных"}</strong>
                      )}
                      <small>{gpu?.vramMib ? gb(gpu.vramMib) + " видеопамяти" : "Видеопамять неизвестна"}</small>
                    </div>
                    <div>
                      <small>Оперативная память</small>
                      <strong>{hw.installedMib ? gb(hw.installedMib) : "—"}</strong>
                      <small>{hw.freeMib ? "Свободно " + gb(hw.freeMib) : "Нет данных"}</small>
                    </div>
                    <div>
                      <small>Экран</small>
                      <strong>{gpu?.width ? gpu.width + " × " + gpu.height : "Нет данных"}</strong>
                      <small>
                        {gpu?.hz ? gpu.hz + " Гц" : ""}
                        {hw.laptop ? (hw.onBattery ? " · Батарея" : " · Сеть") : ""}
                      </small>
                    </div>
                  </div>
                </div>
              </details>
            </>
          )}
          <ErrorNote message={error} />
        </>
      )}
      {tab === "live" && (
        <LiveTuning
          target={target}
          goal={goal}
          runs={runs.filter((r) => r.key === key)}
          busy={busy}
          setBusy={setBusy}
        />
      )}
      {tab === "runtime" && pack && (
        <RuntimePanel pack={pack} suggested={advice.memory} busy={busy} setBusy={setBusy} changed={changed} />
      )}
      {tab === "history" && (
        <PerformanceHistory runs={includeOlderSamples(runs, readSamples(), key, game.version, game.loader)} />
      )}
      {tab === "bench" && (
        <Benchmark
          target={target}
          game={game}
          profile={profile}
          mode={mode}
          pack={pack}
          busy={busy}
          setBusy={setBusy}
          recorded={setRuns}
          finished={() => setTab("history")}
        />
      )}
    </Panel>
  );
}

function RuntimePanel({
  pack,
  suggested,
  busy,
  setBusy,
  changed,
}: {
  pack: Instance;
  suggested: number;
  busy: boolean;
  setBusy: (v: boolean) => void;
  changed: (p: Instance) => void;
}) {
  const [memory, setMemory] = useState(pack.overrides?.memoryMib?.toString() ?? "");
  const [java, setJava] = useState(pack.overrides?.javaExecutable ?? "");
  const [args, setArgs] = useState(pack.overrides?.extraJvmArgs?.join(" ") ?? "");
  const [error, setError] = useState(""),
    [note, setNote] = useState("");
  async function save() {
    setBusy(true);
    setError("");
    setNote("");
    try {
      const updated = await invoke<Instance>("set_pack_runtime", {
        instanceId: pack.id,
        memory: memory ? Number(memory) : null,
        java: java || null,
        args: args.trim().split(/\s+/).filter(Boolean),
      });
      changed(updated);
      setNote("Сохранено только для этой сборки.");
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  }
  async function choose() {
    try {
      const file = await invoke<string | null>("choose_runtime");
      if (file) setJava(file);
    } catch (e) {
      setError(readError(e));
    }
  }
  return (
    <>
      <h3>Память для этой сборки, МБ</h3>
      <div className="panel-row">
        <input
          aria-label="Память сборки в МБ"
          type="number"
          min={1024}
          step={256}
          placeholder="По умолчанию"
          value={memory}
          onChange={(e) => setMemory(e.target.value)}
        />
        <button className="panel-action" onClick={() => setMemory(String(suggested))}>
          Рекомендуется · {gb(suggested)}
        </button>
      </div>
      <details className="fold">
        <summary>Настроить Java · {java || args ? "свои настройки" : "авто"}</summary>
        <div className="fold-body">
          <h3>Файл Java</h3>
          <div className="panel-row">
            <input aria-label="Java сборки" readOnly className="grow" placeholder="По умолчанию" value={java} />
            <button className="panel-action" onClick={() => void choose()}>
              Выбрать
            </button>
            <button className="panel-action" onClick={() => setJava("")}>
              Авто
            </button>
          </div>
          {java && <p>Выбирайте Java из надёжного источника. Часть функций CJAVA может быть недоступна.</p>}
          <h3>Дополнительные аргументы JVM</h3>
          <input
            aria-label="Аргументы JVM сборки"
            placeholder="Через пробел, без -Xmx"
            value={args}
            onChange={(e) => setArgs(e.target.value)}
          />
          <small>Эти параметры добавятся к общим настройкам.</small>
        </div>
      </details>
      <div className="panel-row">
        <button className="primary-button" onClick={() => void save()} disabled={busy}>
          Сохранить
        </button>
        <button
          className="secondary-button"
          onClick={() => {
            setMemory("");
            setArgs("");
            setJava("");
            setNote("Нажмите «Сохранить» для сброса.");
          }}
        >
          Сбросить
        </button>
        <small>{note}</small>
      </div>
      <ErrorNote message={error} />
    </>
  );
}
