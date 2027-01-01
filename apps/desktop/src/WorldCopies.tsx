import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Panel, ErrorNote } from "./Panel";
import { Icon } from "./Icon";
import { formatSize } from "./DownloadCenter";
import { type Instance, readError } from "./api";

type Backup = { id: string; name: string; created: number; bytes: number; automatic: boolean };
type Result = { enabled: boolean; message: string; snapshots: Backup[]; warning?: string };
type Change = "export" | "restore" | "import" | "delete";
type Action = Change | "enable" | "disable" | "list" | "backup";
type Room = "offline" | "microsoft";
const names: Record<Change, string> = {
  restore: "Восстановить",
  import: "Принять мир",
  export: "Передать",
  delete: "Удалить копию",
};

export function WorldCopies({
  packs,
  initialId = "",
  room,
  close,
}: {
  packs: Instance[];
  initialId?: string;
  room?: Room;
  close: () => void;
}) {
  const [instanceId, select] = useState(initialId);
  const [data, set] = useState<Result>();
  const [busy, working] = useState(false);
  const [error, setError] = useState("");
  const [pending, confirm] = useState<{ which: Change; item?: Backup }>();
  const request = useRef(0);
  async function run(which: Action, item?: Backup) {
    const number = ++request.current;
    working(true);
    setError("");
    confirm(undefined);
    try {
      const response = await invoke<Result>("world_copies", {
        target: { instanceId: instanceId || null, room: room ?? null },
        which,
        id: item?.id ?? null,
      });
      if (request.current === number) set(response);
    } catch (e) {
      if (request.current === number) setError(readError(e));
    } finally {
      if (request.current === number) working(false);
    }
  }
  useEffect(() => {
    set(undefined);
    void run("list");
    return () => {
      request.current++;
    };
  }, [instanceId, room]);
  return (
    <Panel title={room ? "Мир комнаты" : "Миры и копии"} close={close} busy={busy} className="copies">
      {!room && (
        <label className="panel-row">
          <span>Где играли</span>
          <select
            className="grow"
            aria-label="Где играли"
            value={instanceId}
            disabled={busy}
            onChange={(e) => select(e.target.value)}
          >
            <option value="">Быстрый запуск</option>
            {packs.map((p) => (
              <option key={p.id} value={p.id}>
                {p.displayName}
              </option>
            ))}
          </select>
        </label>
      )}
      {data && !room && (
        <label className="panel-item">
          <input
            type="checkbox"
            checked={data.enabled}
            disabled={busy}
            onChange={(e) => void run(e.target.checked ? "enable" : "disable")}
          />
          <div>
            <strong>Сохранять миры автоматически</strong>
            <small>Три последние копии каждого мира, включая Together.</small>
          </div>
        </label>
      )}
      <ErrorNote message={error || data?.warning} />
      <div className="panel-row">
        <button className="primary-button" disabled={busy} onClick={() => void run("backup")}>
          <Icon name="plus" size={16} />
          Создать копию
        </button>
        <button className="secondary-button" disabled={busy} onClick={() => confirm({ which: "import" })}>
          <Icon name="download" size={16} />
          Принять мир
        </button>
      </div>
      {busy ? (
        <p role="status">Подождите…</p>
      ) : !error && data?.message ? (
        <p role="status">{data.message}</p>
      ) : (
        data?.snapshots.length === 0 && <p>Здесь появятся копии ваших миров.</p>
      )}
      {data?.snapshots.map((item) => (
        <div className="panel-item" key={item.id}>
          <div className="grow">
            <strong>{room ? "Мир комнаты" : item.name}</strong>
            <small>
              {new Date(item.created).toLocaleString("ru-RU", { dateStyle: "medium", timeStyle: "short" })} ·{" "}
              {formatSize(item.bytes)}
              {item.automatic ? " · Авто" : ""}
            </small>
          </div>
          <div className="panel-row">
            <button className="secondary-button" disabled={busy} onClick={() => confirm({ which: "restore", item })}>
              Восстановить
            </button>
            <button className="secondary-button" disabled={busy} onClick={() => confirm({ which: "export", item })}>
              Передать
            </button>
            <button
              className="icon-button"
              disabled={busy}
              title="Удалить копию"
              aria-label="Удалить копию"
              onClick={() => confirm({ which: "delete", item })}
            >
              <Icon name="trash" size={16} />
            </button>
          </div>
        </div>
      ))}
      {pending && (
        <Panel
          title={names[pending.which]}
          close={() => confirm(undefined)}
          footer={
            <>
              <button className="secondary-button" onClick={() => confirm(undefined)}>
                Назад
              </button>
              <button
                className={pending.which === "delete" ? "danger-button" : "primary-button"}
                onClick={() => void run(pending.which, pending.item)}
              >
                {pending.which === "import"
                  ? "Выбрать архив"
                  : pending.which === "export"
                    ? "Сохранить ZIP"
                    : names[pending.which]}
              </button>
            </>
          }
        >
          {pending.which === "delete" ? (
            <p>Удалить эту копию навсегда? Сам мир останется.</p>
          ) : pending.which === "export" ? (
            <p>Передавайте архив только друзьям. В нём есть мир и данные игроков. Моды отправляются отдельно.</p>
          ) : (
            <>
              {pending.which === "import" && (
                <p>Выберите ZIP из Chelauncher от друга, которому доверяете. Используйте ту же версию игры и сборку.</p>
              )}
              <p>
                {room
                  ? "Этот мир станет миром комнаты. Сначала сохраним предыдущий."
                  : "В списке миров появится отдельное сохранение. Ваш мир останется на месте."}
              </p>
            </>
          )}
        </Panel>
      )}
    </Panel>
  );
}
