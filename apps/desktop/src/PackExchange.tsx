import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { readError, type Instance } from "./api";
import { Panel, ErrorNote } from "./Panel";

type Report = { path: string; linked: number; included: number; settings: number };
export function PackExchange({
  pack,
  offline,
  close,
  installed,
}: {
  pack?: Instance;
  offline: boolean;
  close: () => void;
  installed: (pack: Instance) => void;
}) {
  const [includeLocal, setLocal] = useState(false);
  const [matchHashes, setMatchHashes] = useState(false);
  const [settings, setSettings] = useState(false);
  const [optional, setOptional] = useState(true);
  const [unlinked, setUnlinked] = useState("");
  const [advanced, setAdvanced] = useState(offline);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<Report>();
  const [error, setError] = useState("");
  async function submit() {
    setBusy(true);
    setError("");
    setUnlinked("");
    try {
      if (pack) {
        const result = await invoke<Report | null>("export_mrpack", {
          instanceId: pack.id,
          includeLocal,
          settings,
          lookup: offline ? "offline" : matchHashes ? "hashes" : "versions",
        });
        if (result) setReport(result);
      } else {
        const result = await invoke<Instance | null>("import_mrpack", { optional });
        if (result) {
          installed(result);
          close();
        }
      }
    } catch (e) {
      const message = readError(e);
      if (pack && message.includes("Без ссылок Modrinth")) {
        setAdvanced(true);
        setUnlinked(message);
        setError("Для части модов нет ссылок. Добавляйте файлы только с разрешения автора.");
      } else {
        setError(message);
      }
    } finally {
      setBusy(false);
    }
  }
  return (
    <Panel
      title={pack ? "Экспорт сборки" : "Импорт сборки"}
      kicker={pack?.displayName}
      close={close}
      busy={busy}
      footer={
        <>
          <button className="secondary-button" disabled={busy} onClick={close}>
            {report ? "Готово" : "Отмена"}
          </button>
          {!report && (
            <button className="primary-button" disabled={busy} onClick={() => void submit()}>
              {busy ? "Подготовка…" : pack ? "Сохранить .mrpack" : "Выбрать .mrpack"}
            </button>
          )}
        </>
      }
    >
      {report ? (
        <>
          <h3>Архив готов</h3>
          <p>
            Передайте другу файл <strong>{report.path.split(/[\\/]/).pop()}</strong>.
          </p>
          <details className="fold">
            <summary>Где файл и что внутри</summary>
            <div className="fold-body">
              <p>{report.path}</p>
              <small>
                Ссылки на моды · {report.linked}　 Моды в архиве · {report.included}　 Другие файлы · {report.settings}
              </small>
            </div>
          </details>
        </>
      ) : pack ? (
        <>
          <p>Друг получит сборку с вашими модами. Миры и профили останутся у вас.</p>
          <details className="fold" open={advanced} onToggle={(e) => setAdvanced(e.currentTarget.open)}>
            <summary>Что добавить в архив</summary>
            <div className="fold-body">
              {offline ? (
                <small>Без интернета моды можно добавить только файлами.</small>
              ) : (
                <label className="panel-item">
                  <input
                    type="checkbox"
                    checked={matchHashes}
                    disabled={busy}
                    onChange={(e) => setMatchHashes(e.target.checked)}
                  />
                  <div>
                    <strong>Найти моды на Modrinth</strong>
                    <small>Для поиска отправим отпечатки файлов. Названия и сами файлы останутся у вас.</small>
                  </div>
                </label>
              )}
              <label className="panel-item">
                <input
                  type="checkbox"
                  checked={includeLocal}
                  disabled={busy}
                  onChange={(e) => setLocal(e.target.checked)}
                />
                <div>
                  <strong>Добавить файлы модов без ссылок</strong>
                  <small>У меня есть разрешение на их передачу.</small>
                </div>
              </label>
              <label className="panel-item">
                <input
                  type="checkbox"
                  checked={settings}
                  disabled={busy}
                  onChange={(e) => setSettings(e.target.checked)}
                />
                <div>
                  <strong>Настройки модов, ресурспаки и шейдеры</strong>
                  <small>Проверьте, что их можно передавать и внутри нет личных данных.</small>
                </div>
              </label>
            </div>
          </details>
          {!advanced && (settings || includeLocal || (matchHashes && !offline)) && (
            <small>
              {[
                includeLocal && "Моды без ссылок",
                settings && "Настройки и ресурсы",
                matchHashes && !offline && "Поиск на Modrinth",
              ]
                .filter(Boolean)
                .join(" · ")}
            </small>
          )}
        </>
      ) : (
        <>
          <p>Создадим отдельную сборку. Открывайте архивы только от тех, кому доверяете.</p>
          <details className="fold">
            <summary>Настроить импорт</summary>
            <div className="fold-body">
              <label className="panel-item">
                <input
                  type="checkbox"
                  disabled={busy}
                  checked={optional}
                  onChange={(e) => setOptional(e.target.checked)}
                />
                Необязательные файлы для игры
              </label>
              <small>Для скачивания модов по ссылкам нужен интернет.</small>
            </div>
          </details>
        </>
      )}
      <ErrorNote message={error} />
      {unlinked && (
        <details className="fold">
          <summary>Какие моды проверить</summary>
          <div className="fold-body">
            <small>{unlinked}</small>
          </div>
        </details>
      )}
    </Panel>
  );
}
