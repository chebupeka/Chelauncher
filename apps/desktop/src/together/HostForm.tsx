import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { NetworkPicker, type LanChoice } from "./NetworkPicker";
import { readError, type Instance, type Profile } from "../api";
import { Icon } from "../Icon";
import { ErrorNote } from "../Panel";
import { InternetHint } from "./Sharing";
import { PlayerLine, type RoomMode } from "./RoomAccess";

type Row = { name: string; filename: string; excluded: string | null; included: boolean; size: number };
type Preview = { plan: { files: Row[]; issues: string[] }; lan: string | null; networks: LanChoice[]; stamp: string };
const slots = [2, 4, 6, 8, 12, 16];
const ramOptions = [1, 2, 3, 4, 6, 8];
const difficulties = [
  ["peaceful", "Мирная"],
  ["easy", "Лёгкая"],
  ["normal", "Нормальная"],
  ["hard", "Сложная"],
];
const modes = [
  ["survival", "Выживание"],
  ["creative", "Творческий"],
  ["adventure", "Приключение"],
  ["spectator", "Наблюдатель"],
];
const distances = [3, 4, 6, 8, 10, 12, 16, 20, 24, 32];
const initialRules = { difficulty: "easy", gamemode: "survival", distance: 8 };
function roomRules(value?: typeof initialRules) {
  return {
    difficulty: difficulties.some(([key]) => key === value?.difficulty) ? value!.difficulty : initialRules.difficulty,
    gamemode: modes.some(([key]) => key === value?.gamemode) ? value!.gamemode : initialRules.gamemode,
    distance: value && distances.includes(value.distance) ? value.distance : initialRules.distance,
  };
}
type Setup = { rules: typeof initialRules; port: string; players: number; ram: number; omit: string[] };

const validPort = (p: string) => /^\d{4,5}$/.test(p) && +p >= 1024 && +p <= 65535;
function previousSetup(key: string): Setup {
  const fallback: Setup = { rules: initialRules, port: "25565", players: 4, ram: 2048, omit: [] };
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "{}") as Partial<Setup>;
    return {
      rules: roomRules(saved.rules),
      port: typeof saved.port === "string" && validPort(saved.port) ? saved.port : fallback.port,
      players: saved.players && slots.includes(saved.players) ? saved.players : fallback.players,
      ram: saved.ram && ramOptions.includes(saved.ram / 1024) ? saved.ram : fallback.ram,
      omit: Array.isArray(saved.omit) ? saved.omit.filter((f) => typeof f === "string" && /\.jar$/i.test(f)) : [],
    };
  } catch {
    return fallback;
  }
}

export function useHostForm(pack: Instance, visible: boolean) {
  const key = ["together.v1", pack.id, pack.minecraftVersion, pack.loader.loaderType, pack.loader.version].join(".");
  const [values, setValues] = useState(() => previousSetup(key));
  const [revision, setRevision] = useState(0);
  const [info, setInfo] = useState<Preview>();
  const [network, setNetwork] = useState("local");
  const [accepted, setAccepted] = useState(false);
  const [scanError, setScanError] = useState("");
  const [scanning, setScanning] = useState(false);
  const { port, ram, players, omit } = values;
  const address =
    network === "local" || network === "internet"
      ? "127.0.0.1"
      : info?.networks.some((item) => item.address === network)
        ? network
        : undefined;
  const change = (patch: Partial<Setup>) => setValues((prev) => ({ ...prev, ...patch }));
  function reset() {
    setAccepted(false);
    setNetwork("local");
  }
  useEffect(() => {
    if (!visible) return;
    let live = true;
    setScanning(true);
    setScanError("");
    const timer = setTimeout(() => {
      void invoke<Preview>("together_preview", { instanceId: pack.id, omit })
        .then((data) => {
          if (!live) return;
          setInfo(data);
          setNetwork((prev) =>
            prev === "internet" || data.networks.some((item) => item.address === prev) ? prev : "local",
          );
        })
        .catch((e) => {
          if (live) {
            setScanError(readError(e));
            setInfo(undefined);
          }
        })
        .finally(() => {
          if (live) setScanning(false);
        });
    }, 100);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [visible, pack.id, revision, omit]);

  const ready = !!info && !scanning && !info.plan.issues.length && !!address && accepted && validPort(port);
  async function start(mode: RoomMode, profile?: Profile) {
    if (!ready || !info || !address || (mode === "offline" && !profile)) return;
    await invoke("start_together", {
      options: {
        instanceId: pack.id,
        stamp: info.stamp,
        omit,
        mode,
        profileId: mode === "offline" ? profile?.profileId : null,
        address,
        internet: mode === "offline" && network === "internet",
        port: Number(port),
        players,
        rules: values.rules,
        memoryMib: ram,
        acceptEula: accepted,
      },
    });
    // Save pack preferences only. Sharing, EULA, mode and credentials are per session.
    try {
      const names = new Set(info.plan.files.map((f) => f.filename));
      localStorage.setItem(
        key,
        JSON.stringify({ port, players, ram, rules: values.rules, omit: omit.filter((name) => names.has(name)) }),
      );
    } catch {
      /* The server has already been requested. */
    }
    reset();
  }
  return {
    values,
    change,
    info,
    scanning,
    scanError,
    accepted,
    setAccepted,
    network,
    setNetwork,
    refresh: () => setRevision((n) => n + 1),
    reset,
    start,
    ready,
  };
}

export function HostForm({
  form,
  mode,
  setMode,
  profile,
  busy,
  pickProfile,
  folder,
}: {
  form: ReturnType<typeof useHostForm>;
  mode: RoomMode;
  setMode: (mode: RoomMode) => void;
  profile?: Profile;
  busy: boolean;
  pickProfile: () => void;
  folder: React.ReactNode;
}) {
  const {
    values: { players, port, ram, omit, rules },
    info,
    change,
    scanning,
    scanError,
    network,
    setNetwork,
    refresh,
  } = form;
  const included = info?.plan.files.filter((row) => row.included).length ?? 0;
  const offline = mode === "offline";
  const internet = offline && network === "internet";
  const lan = network !== "local" && !internet;
  function access(next: string) {
    setNetwork(next);
    form.setAccepted(false);
  }
  const [advanced, setAdvanced] = useState(false);
  const hasIssues = !!info?.plan.issues.length;
  useEffect(() => {
    if (hasIssues) setAdvanced(true);
  }, [hasIssues]);
  return (
    <>
      {offline ? (
        <PlayerLine profile={profile} pickProfile={pickProfile} />
      ) : (
        <div className="panel-note">Для этого мира нужен вход в Microsoft.</div>
      )}
      <div className="room-choices" role="group" aria-label="Доступ">
        <button type="button" aria-pressed={network === "local"} disabled={busy} onClick={() => access("local")}>
          <Icon name="monitor" />
          Играть одному
        </button>
        {offline && (
          <button type="button" aria-pressed={internet} disabled={busy} onClick={() => access("internet")}>
            <Icon name="globe" />
            Через интернет
          </button>
        )}
        <button
          type="button"
          aria-pressed={lan}
          disabled={!info?.lan || busy}
          onClick={() => {
            if (info?.lan) access(info.lan);
          }}
        >
          <Icon name="lan" />
          Локальная сеть
        </button>
      </div>
      {internet && <InternetHint />}
      {lan && (
        <p className="room-hint">
          {offline
            ? "Подключитесь к одной домашней сети. После запуска создайте код для друга."
            : "В комнату смогут войти игроки из этой сети."}
        </p>
      )}
      {!offline && !lan && info && !info.lan && (
        <p className="room-hint">Для игры с друзьями подключите компьютер к домашней сети.</p>
      )}
      {scanError && (
        <>
          <ErrorNote message={scanError} />
          <button className="panel-action" onClick={refresh}>
            Проверить ещё раз
          </button>
        </>
      )}
      {!validPort(port) && <ErrorNote message="В настройках комнаты укажите порт от 1024 до 65535." />}
      {hasIssues && <ErrorNote message="Проверьте моды перед запуском комнаты." />}
      <details className="fold" open={advanced} onToggle={(e) => setAdvanced(e.currentTarget.open)}>
        <summary>Настройки комнаты</summary>
        <div className="fold-body">
          <div className="together-controls">
            <label>
              Профили
              <select value={mode} onChange={(e) => setMode(e.target.value as RoomMode)}>
                <option value="offline">Офлайн</option>
                <option value="microsoft">С проверкой Microsoft</option>
              </select>
            </label>
            <label>
              Игроков
              <select value={players} onChange={(e) => change({ players: +e.target.value })}>
                {slots.map((n) => (
                  <option key={n}>{n}</option>
                ))}
              </select>
            </label>
            <label>
              Порт
              <input
                type="number"
                min={1024}
                max={65535}
                value={port}
                onChange={(e) => change({ port: e.target.value })}
              />
            </label>
            <label>
              Память сервера
              <select value={ram} onChange={(e) => change({ ram: +e.target.value })}>
                {ramOptions.map((n) => (
                  <option key={n} value={n * 1024}>
                    {n} ГБ
                  </option>
                ))}
              </select>
            </label>
          </div>
          <div className="together-controls room-rules">
            <label>
              Сложность
              <select
                value={rules.difficulty}
                onChange={(e) => change({ rules: { ...rules, difficulty: e.target.value } })}
              >
                {difficulties.map(([key, title]) => (
                  <option key={key} value={key}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Режим игры
              <select
                value={rules.gamemode}
                onChange={(e) => change({ rules: { ...rules, gamemode: e.target.value } })}
              >
                {modes.map(([key, title]) => (
                  <option key={key} value={key}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Дальность
              <select
                value={rules.distance}
                onChange={(e) => change({ rules: { ...rules, distance: +e.target.value } })}
              >
                {distances.map((n) => (
                  <option key={n} value={n}>
                    {n} {n < 5 ? "чанка" : "чанков"}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {lan && info && (
            <label className="panel-row">
              Сеть
              <NetworkPicker choices={info.networks} active={network} disabled={busy} onChange={access} />
            </label>
          )}
          <small>У офлайн-профилей и профилей Microsoft разные миры.</small>
          <div className="panel-row">
            <h3 className="grow">
              {scanning ? "Проверяем моды…" : "Моды · " + included + " из " + (info?.plan.files.length ?? 0)}
            </h3>
            <button className="panel-action" disabled={scanning || busy} onClick={refresh}>
              Проверить заново
            </button>
          </div>
          {info?.plan.issues.map((issue) => (
            <ErrorNote message={issue} key={issue} />
          ))}
          {info && info.plan.files.length > 0 && (
            <>
              <div className="panel-list together-mods">
                {info.plan.files.map((row) => (
                  <label key={row.filename} className="panel-item">
                    <input
                      type="checkbox"
                      checked={!row.excluded && !omit.includes(row.filename)}
                      disabled={!!row.excluded || busy}
                      onChange={(e) =>
                        change({
                          omit: e.currentTarget.checked
                            ? omit.filter((v) => v !== row.filename)
                            : [...omit, row.filename],
                        })
                      }
                    />
                    <div>
                      <strong title={row.filename}>{row.name}</strong>
                    </div>
                    {!!row.excluded && <small>{row.excluded}</small>}
                  </label>
                ))}
              </div>
              {omit.length > 0 && (
                <small>
                  Отключение модов может убрать предметы из мира. Перед изменением сохраняется одна запасная копия.
                </small>
              )}
            </>
          )}
          <div className="panel-row">{folder}</div>
        </div>
      </details>
    </>
  );
}
