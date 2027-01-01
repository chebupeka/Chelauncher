import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { ErrorNote, Panel } from "./Panel";
import { formatSize } from "./DownloadCenter";
import { readError } from "./api";
import { Icon } from "./Icon";
type Usage = {
  path: string;
  free?: number;
  total: number;
  games: number;
  packs: number;
  backups: number;
  cache: number;
  temporary: number;
  logs: number;
  freed: number;
};
type Progress = { done: number; total: number };
export function Storage({ close }: { close: () => void }) {
  const [data, set] = useState<Usage>();
  const [logs, includeLogs] = useState(false);
  const [cleanup, removeOld] = useState(false);
  const [error, setError] = useState("");
  const [step, choose] = useState<"scan" | "clean" | "move">("scan");
  const [path, setPath] = useState("");
  const [busy, working] = useState(false);
  const [progress, track] = useState<Progress>();
  const [stopping, stop] = useState(false);
  const first = useRef(false);
  async function action(run: () => Promise<void>) {
    if (busy) return;
    setError("");
    working(true);
    try {
      await run();
    } catch (e) {
      setError(readError(e));
      choose("scan");
    } finally {
      working(false);
    }
  }
  async function scan(clean = false) {
    await action(async () => {
      set(await invoke<Usage>("storage_usage", { clean, logs }));
      choose("scan");
    });
  }
  useEffect(() => {
    if (!first.current) {
      first.current = true;
      void scan();
    }
  }, []);
  const moving = step === "move" && busy;
  useEffect(() => {
    if (!moving) return;
    const poll = window.setInterval(
      () =>
        void invoke<Progress>("storage_progress", { cancel: false })
          .then(track)
          .catch(() => {}),
      450,
    );
    return () => window.clearInterval(poll);
  }, [moving]);
  async function pick() {
    await action(async () => {
      const next = await invoke<string | null>("storage_choose");
      if (next) {
        setPath(next);
        choose("move");
        removeOld(false);
        track(undefined);
        stop(false);
      }
    });
  }
  const cleanable = data ? data.cache + data.temporary + (logs ? data.logs : 0) : 0;
  const target = progress?.total || 0;
  const copied = progress?.done || 0;
  return (
    <Panel
      title={step === "move" ? "Перенос игры" : step === "clean" ? "Очистить файлы?" : "Место на диске"}
      close={close}
      busy={busy}
      className="disk-panel"
    >
      <ErrorNote message={error} />
      {!data && (
        <>
          {busy ? (
            <p role="status">Считаем размер…</p>
          ) : (
            <button className="secondary-button" onClick={() => void scan()}>
              Повторить
            </button>
          )}
        </>
      )}
      {data && step === "scan" && (
        <>
          <div className="panel-item">
            <div className="grow">
              <strong>{formatSize(data.total)} занято</strong>
              <small>
                {data.path}
                {data.free != null ? " · Свободно " + formatSize(data.free) : ""}
              </small>
            </div>
            <button className="secondary-button" disabled={busy} onClick={() => void pick()}>
              <Icon name="folder" size={16} />
              Перенести
            </button>
          </div>
          <div className="disk-breakdown">
            <span>Игра и Java</span>
            <strong>{formatSize(data.games)}</strong>
            <span>Сборки и комнаты</span>
            <strong>{formatSize(data.packs)}</strong>
            <span>Копии миров</span>
            <strong>{formatSize(data.backups)}</strong>
            <span>Кеш и старые загрузки</span>
            <strong>{formatSize(data.cache + data.temporary)}</strong>
          </div>
          {data.freed > 0 && <p role="status">Освобождено {formatSize(data.freed)}</p>}
          {data.logs > 0 && (
            <label className="panel-row">
              <input type="checkbox" checked={logs} onChange={(e) => includeLogs(e.target.checked)} />
              Также убрать журналы старше двух недель · {formatSize(data.logs)}
            </label>
          )}
          <div className="panel-row">
            <button className="primary-button" disabled={busy || !cleanable} onClick={() => choose("clean")}>
              {cleanable ? "Освободить " + formatSize(cleanable) : "Всё чисто"}
            </button>
            <button className="secondary-button" disabled={busy} onClick={() => void scan()}>
              {busy ? "Проверяем…" : "Проверить ещё раз"}
            </button>
          </div>
        </>
      )}
      {data && step === "clean" && (
        <>
          <p>
            Уберём кеш, незаконченные загрузки старше двух дней{logs ? " и старые журналы" : ""}. Миры, моды и копии
            останутся.
          </p>
          <p>Для повторной загрузки списка версий понадобится интернет.</p>
          <div className="panel-row">
            <button className="secondary-button" disabled={busy} onClick={() => choose("scan")}>
              Назад
            </button>
            <button className="primary-button" disabled={busy} onClick={() => void scan(true)}>
              {busy ? "Очищаем…" : "Очистить"}
            </button>
          </div>
        </>
      )}
      {data && step === "move" && (
        <>
          <small>Из папки</small>
          <strong>{data.path}</strong>
          <small>В папку</small>
          <strong>{path}</strong>
          {moving ? (
            <>
              <p role="status">
                {stopping
                  ? "Отменяем…"
                  : !target
                    ? "Проверяем файлы…"
                    : copied >= target
                      ? "Завершаем перенос…"
                      : formatSize(copied) + " из " + formatSize(target)}
              </p>
              <progress value={target ? copied : undefined} max={target || 1} />
              <button
                className="secondary-button"
                disabled={stopping || (!!target && copied >= target)}
                onClick={() => {
                  stop(true);
                  void invoke("storage_progress", { cancel: true }).catch(() => stop(false));
                }}
              >
                Отменить перенос
              </button>
            </>
          ) : (
            <>
              <p>После проверки файлов Chelauncher перезапустится.</p>
              <label className="panel-row">
                <input type="checkbox" checked={cleanup} onChange={(e) => removeOld(e.target.checked)} />
                Удалить проверенные оригиналы со старого диска
              </label>
              <div className="panel-row">
                <button className="secondary-button" onClick={() => choose("scan")}>
                  Назад
                </button>
                <button
                  className="primary-button"
                  onClick={() => void action(() => invoke("storage_move", { cleanup }))}
                >
                  Перенести и перезапустить
                </button>
              </div>
            </>
          )}
        </>
      )}
    </Panel>
  );
}
