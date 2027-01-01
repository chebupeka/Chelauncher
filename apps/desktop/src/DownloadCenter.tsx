import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "./Icon";
import { ErrorNote, Panel } from "./Panel";
import { readError } from "./api";
import { openTransfers } from "./TransferAccess";
import "./styles/downloads.css";

type Row = { id: number; name: string; bytes: number; total?: number; paused: boolean; waiting: boolean };
type Queue = { paused: boolean; limitKib: number; perSecond: number; count: number; rows: Row[]; completed: Row[] };
const storageKey = "chelauncher.transferLimit.v1";

function request(args: { id?: number; paused?: boolean; limitKib?: number } = {}) {
  return invoke<Queue>("transfer_center", args);
}
export function formatSize(bytes: number) {
  const scale = bytes >= 1024 ** 3 ? 3 : bytes >= 1024 ** 2 ? 2 : bytes >= 1024 ? 1 : 0;
  return (
    (bytes / 1024 ** scale).toLocaleString("ru-RU", { maximumFractionDigits: 1 }) + " " + ["Б", "КБ", "МБ", "ГБ"][scale]
  );
}
export function DownloadCenter() {
  const [open, setOpen] = useState(false);
  const [halted, setHalted] = useState(false);
  useEffect(() => {
    try {
      const value = Number(localStorage.getItem(storageKey));
      if (Number.isInteger(value) && value >= 16 && value <= 1048576) void request({ limitKib: value }).catch(() => {});
    } catch {
      /* No rate preference. */
    }
    const show = () => setOpen(true);
    window.addEventListener(openTransfers, show);
    return () => window.removeEventListener(openTransfers, show);
  }, []);
  return (
    <>
      <button
        className="nav-item transfer-toggle"
        data-paused={halted || undefined}
        aria-label="Загрузки"
        onClick={() => setOpen(true)}
      >
        <Icon name="download" />
        <span className="rail-label">Загрузки</span>
      </button>
      {open && createPortal(<Center close={() => setOpen(false)} onHalt={setHalted} />, document.body)}
    </>
  );
}

function Center({ close, onHalt }: { close: () => void; onHalt: (v: boolean) => void }) {
  const [queue, set] = useState<Queue>();
  const [error, setError] = useState("");
  const [custom, setCustom] = useState<string>();
  const latest = useRef(0);
  const changing = useRef(false);
  async function load(args?: Parameters<typeof request>[0]) {
    if (changing.current) return;
    const seq = ++latest.current;
    changing.current = !!args;
    try {
      const result = await request(args);
      if (seq !== latest.current) return;
      set(result);
      setError("");
      onHalt(result.paused || result.rows.some((row) => row.paused));
      if (args?.limitKib !== undefined) {
        try {
          localStorage.setItem(storageKey, String(result.limitKib));
        } catch {
          /* Session only. */
        }
      }
    } catch (e) {
      if (seq === latest.current) setError(readError(e));
    } finally {
      changing.current = false;
    }
  }
  useEffect(() => {
    let live = true,
      timer = 0;
    async function poll() {
      if (!document.hidden) await load();
      if (live) timer = window.setTimeout(poll, 650);
    }
    void poll();
    return () => {
      live = false;
      latest.current++;
      window.clearTimeout(timer);
    };
  }, []);
  const speeds = [0, 128, 256, 512, 1024, 2048, 5120, 10240, 20480, 51200, 102400];
  const limit = queue?.limitKib || 0;
  if (!speeds.includes(limit)) speeds.push(limit);
  return (
    <Panel title="Загрузки" close={close} className="transfers">
      <ErrorNote message={error} />
      {!queue && !error && <span>Открываем…</span>}
      {queue && (
        <>
          <div className="transfer-actions">
            <b>{queue.paused ? "Пауза" : queue.count ? formatSize(queue.perSecond) + "/с" : "Очередь пуста"}</b>
            <button
              className="secondary-button"
              disabled={!queue.count && !queue.paused}
              onClick={() => void load({ paused: !queue.paused })}
            >
              {queue.paused ? "Продолжить всё" : "Пауза для всех"}
            </button>
          </div>
          {queue.rows.length > 0 && (
            <div className="transfer-list">
              {queue.rows.map((item) => (
                <div key={item.id} className="transfer-row">
                  <div>
                    <strong title={item.name}>{item.name}</strong>
                    <small>
                      {queue.paused || item.paused
                        ? "Приостановлено"
                        : item.waiting
                          ? "В очереди"
                          : formatSize(item.bytes) + (item.total ? " из " + formatSize(item.total) : "")}
                    </small>
                    {!!item.total && <progress value={item.bytes} max={item.total} />}
                  </div>
                  <button
                    className="secondary-button"
                    disabled={queue.paused}
                    onClick={() => void load({ id: item.id, paused: !item.paused })}
                  >
                    {item.paused ? "Продолжить" : "Пауза"}
                  </button>
                </div>
              ))}
            </div>
          )}
          <label className="transfer-actions">
            Скорость
            <select
              value={custom === undefined ? limit : -1}
              onChange={(e) => {
                const next = Number(e.target.value);
                if (next === -1) setCustom(String(limit || 1024));
                else {
                  setCustom(undefined);
                  void load({ limitKib: next });
                }
              }}
            >
              {speeds.map((n) => (
                <option key={n} value={n}>
                  {n ? formatSize(n * 1024) + "/с" : "Без ограничений"}
                </option>
              ))}
              <option value="-1">Своя скорость</option>
            </select>
          </label>
          {custom !== undefined && (
            <form
              className="transfer-actions"
              onSubmit={(e) => {
                e.preventDefault();
                void load({ limitKib: Number(custom) });
                setCustom(undefined);
              }}
            >
              <label>
                <input
                  aria-label="КБ в секунду"
                  type="number"
                  step={1}
                  min={16}
                  max={1048576}
                  required
                  value={custom}
                  onChange={(e) => setCustom(e.target.value)}
                />{" "}
                КБ/с
              </label>
              <button className="secondary-button">Сохранить</button>
            </form>
          )}
          {queue.completed.length > 0 && (
            <details>
              <summary>Готово за этот запуск</summary>
              {queue.completed.map((row) => (
                <div className="transfer-row" key={row.id}>
                  <strong title={row.name}>{row.name}</strong>
                  <small>{formatSize(row.bytes)}</small>
                </div>
              ))}
            </details>
          )}
        </>
      )}
    </Panel>
  );
}
