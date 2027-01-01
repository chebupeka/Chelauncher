import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { inTauri, readError } from "./api";
import { Panel, ErrorNote } from "./Panel";
import { checkingStartup } from "./connection";
type State = {
  version: string;
  automatic: boolean;
  localServices: boolean;
  ready?: string;
  previous?: string;
  available?: string;
  message: string;
};
type Action = "status" | "automatic" | "check" | "download" | "local" | "apply" | "rollback" | "enable" | "disable";
function command(which: Action, version?: string) {
  return invoke<State>("launcher_update", { which, version: version ?? null });
}
export function useStartupUpdate(ready: boolean, notify: (message: string) => void) {
  useEffect(() => {
    if (!ready || !inTauri() || checkingStartup()) return;
    const timer = window.setTimeout(() => {
      void command("automatic")
        .then((data) => {
          if (data?.ready && data.message) notify(data.message);
        })
        .catch(() => {
          /* Manual checks show errors. */
        });
    }, 12000);
    return () => window.clearTimeout(timer);
  }, [ready]);
}
export function Updates({ close }: { close: () => void }) {
  const [data, set] = useState<State>();
  const [busy, work] = useState<Action>();
  const [confirm, ask] = useState<"apply" | "rollback" | "enable">();
  const [error, fail] = useState("");
  async function run(action: Action) {
    ask(undefined);
    fail("");
    work(action);
    try {
      set(await command(action, data?.available));
    } catch (e) {
      fail(readError(e));
    } finally {
      work(undefined);
    }
  }
  useEffect(() => {
    void run("status");
  }, []);
  const locked = !!busy;
  return (
    <Panel
      title="Обновления"
      kicker={data ? "Chelauncher " + data.version : undefined}
      busy={busy === "apply" || busy === "rollback"}
      close={close}
      className="updates"
    >
      <ErrorNote message={error} />
      {data && (
        <>
          <label className="panel-item">
            <input
              type="checkbox"
              checked={data.automatic}
              disabled={locked}
              onChange={(e) => {
                if (e.target.checked && data.localServices) ask("enable");
                else void run(e.target.checked ? "enable" : "disable");
              }}
            />
            <div>
              <strong>Обновлять автоматически</strong>
              <small>Проверенные версии устанавливаются при следующем запуске.</small>
            </div>
          </label>
          {data.ready && (
            <div className="panel-item">
              <strong className="grow">Готова версия {data.ready}</strong>
              <button disabled={locked} className="primary-button" onClick={() => ask("apply")}>
                Установить
              </button>
            </div>
          )}
          {data.available && data.available !== data.ready && (
            <button className="primary-button" disabled={locked} onClick={() => void run("download")}>
              Скачать {data.available}
            </button>
          )}
          {data.previous && (
            <button className="secondary-button" disabled={locked} onClick={() => ask("rollback")}>
              Вернуться к {data.previous}
            </button>
          )}
        </>
      )}
      {busy ? (
        <p role="status">
          {busy === "download"
            ? "Загружаем…"
            : busy === "rollback" || busy === "apply"
              ? "Перезапускаем…"
              : "Подождите…"}
        </p>
      ) : (
        data?.message && <p role="status">{data.message}</p>
      )}
      <div className="panel-row">
        <button className="secondary-button" disabled={locked} onClick={() => void run("check")}>
          Проверить обновления
        </button>
        <button className="secondary-button" disabled={locked} onClick={() => void run("local")}>
          Из файла
        </button>
      </div>
      {confirm && (
        <Panel
          title={
            confirm === "rollback"
              ? "Вернуть прежнюю версию?"
              : confirm === "apply"
                ? "Установить обновление?"
                : "Включить автообновления?"
          }
          close={() => ask(undefined)}
          footer={
            <button className="primary-button" onClick={() => void run(confirm)}>
              {confirm === "enable" ? "Включить" : "Перезапустить"}
            </button>
          }
        >
          {confirm !== "enable" && <p>Сборки и миры останутся. Chelauncher перезапустится.</p>}
          {data?.localServices && confirm !== "rollback" && (
            <p>Обновления используют общедоступную версию без личных ключей CurseForge и ИИ.</p>
          )}
        </Panel>
      )}
    </Panel>
  );
}
