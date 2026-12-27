import { useEffect, useMemo, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { launcherApi, readError, type ContentFile, type Instance, type ModUpdate } from "./api";
import { libraryMods, type LibraryMod } from "./modIndex";
import { compareMods, sameIds, type Difference } from "./modAnalysis";
import { Panel, Tabs, ErrorNote } from "./Panel";
import { fitsInstance, sortedFiles } from "./catalogFiles";

export type ModPanel = "batch" | "graph" | "duplicates" | "compare" | "updates" | "version" | "drop";
export type ModToolRequest = { tab: ModPanel; key?: string; paths?: string[] };
export type ModEvents = {
  changed: (instance: Instance, message: string) => void;
  pending: (key: string, active: boolean) => void;
};
const pages: [ModPanel, string][] = [
  ["batch", "Выделение"],
  ["graph", "Связи"],
  ["duplicates", "Дубликаты"],
  ["compare", "Сравнить"],
];
function toggle<T>(set: Set<T>, id: T) {
  const result = new Set(set);
  if (!result.delete(id)) result.add(id);
  return result;
}
const releaseNames: Record<ContentFile["channel"], string> = { RELEASE: "Релиз", BETA: "Бета", ALPHA: "Альфа" };
const nameOf = (path: string) => path.split(/[\\/]/).pop();

export function useJarDrop(enabled: boolean, targetId?: string) {
  const [request, setRequest] = useState<ModToolRequest>();
  const [drag, setDrag] = useState(false);
  useEffect(() => {
    setRequest(undefined);
    setDrag(false);
  }, [targetId]);
  useEffect(() => {
    if (
      !enabled ||
      !targetId ||
      !(window as Window & { __TAURI_INTERNALS__?: { metadata?: { currentWebview?: unknown } } }).__TAURI_INTERNALS__
        ?.metadata?.currentWebview
    )
      return;
    let active = true;
    const listen = getCurrentWebview()
      .onDragDropEvent(({ payload }) => {
        if (!active || document.querySelector("dialog[open]")) return;
        if (payload.type === "enter") setDrag(payload.paths.some((p) => /\.jar$/i.test(p)));
        if (payload.type === "leave" || payload.type === "drop") setDrag(false);
        if (payload.type === "drop") {
          const paths = payload.paths.filter((p) => /\.jar$/i.test(p));
          if (paths.length) setRequest({ tab: "drop", paths });
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
      void listen.then((stop) => stop?.());
    };
  }, [enabled, targetId]);
  return { request, setRequest, drag };
}

export function ModTools({
  request,
  close,
  target,
  targets,
  rows,
  offline,
  events,
}: {
  request: ModToolRequest;
  close: () => void;
  target: Instance;
  targets: Instance[];
  rows: LibraryMod[];
  offline: boolean;
  events: ModEvents;
}) {
  const [tab, setTab] = useState(request.tab);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [selection, setSelection] = useState(new Set<string>());
  const [updates, setUpdates] = useState<ModUpdate[]>([]);
  const [confirm, setConfirm] = useState(false);
  const [copies, setCopies] = useState<string[][]>([]);
  const [otherId, setOtherId] = useState(targets.find((t) => t.id !== target.id)?.id ?? "");
  const other = targets.find((t) => t.id === otherId);
  const [diff, setDiff] = useState<Difference[]>([]);
  const focused = rows.find((r) => r.key === request.key);
  const mod = focused?.record;
  const [files, setFiles] = useState<ContentFile[]>([]);
  const [version, setVersion] = useState("");
  const pinned = target.overrides?.pinnedMods ?? [];
  const eligible = rows.filter(
    (r) => r.record && r.search.includes(query.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "")),
  );
  const titles = {
    batch: "Управление модами",
    graph: "Граф зависимостей",
    duplicates: "Дубликаты JAR",
    compare: "Сравнение сборок",
    updates: "Проверка обновлений",
    version: focused?.name ?? "Версия мода",
    drop: "Добавить локальные моды",
  };
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    let current = true;
    setError("");
    setConfirm(false);
    setSelection(new Set());
    setLoading(true);
    async function read() {
      if (tab === "updates") {
        const list = await launcherApi.previewUpdates(target.id);
        if (current) {
          setUpdates(list);
          setSelection(new Set(list.map((item) => item.modId)));
        }
      } else if (tab === "duplicates") {
        const groups = await launcherApi.duplicateJars(target.id);
        if (current) setCopies(groups);
      } else if (tab === "compare" && other) {
        const list = await launcherApi.modInventory(other.id);
        if (current) setDiff(compareMods(rows, libraryMods(other.managedMods, list)));
      } else if (tab === "version" && mod && !offline) {
        const provider = mod.modrinthProjectId ? "modrinth" : "curseforge";
        const list = await launcherApi.contentFiles(
          provider,
          mod.modrinthProjectId ?? String(mod.projectId),
          target.minecraftVersion,
          target.loader.loaderType,
        );
        const versions = sortedFiles(
          list.filter(
            (f) =>
              f.downloadUrl && fitsInstance(f, target) && f.fileId !== (mod.modrinthVersionId ?? String(mod.fileId)),
          ),
        );
        if (current) {
          setFiles(versions);
          setVersion(versions[0]?.fileId ?? "");
        }
      }
    }
    void read()
      .catch((e) => {
        if (current) setError(readError(e));
      })
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [tab, target.id, otherId, other?.updatedAt, offline, mod?.id]);
  const run = async (job: () => Promise<[Instance, string]>) => {
    if (busy) return;
    const key = target.id + ":manage:tools";
    setBusy(true);
    setError("");
    events.pending(key, true);
    try {
      const [instance, message] = await job();
      events.changed(instance, message);
      close();
    } catch (e) {
      setError(readError(e));
    } finally {
      events.pending(key, false);
      setBusy(false);
    }
  };
  function apply(list: ModUpdate[]) {
    if (!list.length) return;
    void run(async () => {
      const report = await launcherApi.updateSelected(
        target.id,
        list.map((x) => ({ modId: x.modId, current: x.current, fileId: x.file.fileId })),
      );
      return [
        report.instance,
        "Обновлено модов: " +
          report.updated +
          (report.skipped.length ? ". Пропущено: " + report.skipped.join(" · ") : ""),
      ];
    });
  }
  function batch(remove: boolean) {
    if (remove && !confirm) {
      setConfirm(true);
      return;
    }
    void run(async () => [
      await launcherApi.batchMods(target.id, [...selection], remove),
      remove ? "Выделенные моды удалены" : "Выделенные моды отключены",
    ]);
  }
  const picked = rows.filter((r) => selection.has(r.key));
  const selectedFile = files.find((f) => f.fileId === version);
  const duplicateIds = useMemo(() => sameIds(rows), [rows]);
  return (
    <Panel
      title={titles[tab]}
      kicker={target.displayName}
      busy={busy}
      wide
      close={close}
      footer={
        <>
          {busy && <span role="status">Применяем…</span>}
          {tab === "batch" && (
            <>
              <span className="panel-subtle">Выбрано {selection.size}</span>
              <button
                className="secondary-button"
                disabled={busy || !picked.some((r) => r.enabled) || confirm}
                onClick={() => batch(false)}
              >
                Отключить
              </button>
              <button className="danger-button" disabled={busy || !selection.size} onClick={() => batch(true)}>
                {confirm ? "Подтвердить удаление" : "Удалить"}
              </button>
            </>
          )}
          {tab === "updates" && (
            <button
              className="primary-button"
              disabled={busy || loading || !selection.size || offline}
              onClick={() => apply(updates.filter((u) => selection.has(u.modId)))}
            >
              Обновить · {selection.size}
            </button>
          )}
          {tab === "version" && mod && (
            <button
              className="primary-button"
              disabled={busy || loading || !selectedFile || offline || pinned.includes(mod.id)}
              onClick={() =>
                selectedFile &&
                apply([{ modId: mod.id, current: mod.modrinthVersionId ?? String(mod.fileId), file: selectedFile }])
              }
            >
              Сменить версию
            </button>
          )}
          {tab === "drop" && (
            <button
              className="primary-button"
              disabled={busy}
              onClick={() =>
                void run(async () => [
                  await launcherApi.installLocalJars(target.id, request.paths ?? []),
                  "Локальные моды установлены",
                ])
              }
            >
              Установить · {request.paths?.length}
            </button>
          )}
          <button className="secondary-button" disabled={busy} onClick={confirm ? () => setConfirm(false) : close}>
            {confirm ? "Отмена" : "Закрыть"}
          </button>
        </>
      }
    >
      {pages.some(([id]) => tab === id) && <Tabs items={pages} value={tab} change={setTab} disabled={busy} />}
      {loading && <p role="status">Проверяем файлы…</p>}
      {tab === "batch" && !confirm && (
        <>
          <div className="panel-row">
            <input
              className="grow"
              placeholder="Поиск по установленным модам"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <button className="panel-action" onClick={() => setSelection(new Set(eligible.map((r) => r.key)))}>
              Выбрать найденные
            </button>
            <button className="panel-action" onClick={() => setSelection(new Set())}>
              Сбросить
            </button>
          </div>
          {!eligible.length && <small>{query ? "Совпадений нет." : "Перетащите моды в окно раздела «Моды»."}</small>}
          {rows.some((r) => !r.record) && <small>Файлы из папки mods не участвуют в выделении.</small>}
          <div className="panel-list">
            {eligible.map((r) => (
              <label className="panel-item" key={r.key}>
                <input
                  type="checkbox"
                  checked={selection.has(r.key)}
                  disabled={busy}
                  onChange={() => setSelection((old) => toggle(old, r.key))}
                />
                <div>
                  <strong title={r.filename}>{r.name}</strong>
                </div>
                <small>{r.enabled ? "Включён" : "Отключён"}</small>
              </label>
            ))}
          </div>
        </>
      )}
      {tab === "batch" && confirm && (
        <>
          <p className="panel-note">Удалятся выбранные моды и ненужные им библиотеки. Отменить удаление нельзя.</p>
          {picked.map((m) => (
            <strong key={m.key}>{m.name}</strong>
          ))}
        </>
      )}
      {tab === "updates" && !loading && (
        <>
          {!!pinned.length && <small>Пропущено закреплённых модов · {pinned.length}</small>}
          {!updates.length && !error && <h3>Доступных обновлений нет</h3>}
          <div className="panel-list">
            {updates.map((u) => {
              const row = rows.find((r) => r.key === u.modId);
              return (
                <label key={u.modId} className="panel-item">
                  <input
                    type="checkbox"
                    checked={selection.has(u.modId)}
                    disabled={busy}
                    onChange={() => setSelection((s) => toggle(s, u.modId))}
                  />
                  <div>
                    <strong>{row?.name}</strong>
                    <small>
                      {row?.filename} → {u.file.filename}
                    </small>
                  </div>
                  <small>{releaseNames[u.file.channel]}</small>
                </label>
              );
            })}
          </div>
        </>
      )}
      {tab === "version" && mod && (
        <>
          <div className="panel-item">
            <div>
              <strong>Установлено</strong>
              <small>{mod.filename}</small>
            </div>
            <button
              className="panel-action"
              disabled={busy}
              aria-pressed={pinned.includes(mod.id)}
              onClick={() =>
                void run(async () => [
                  await launcherApi.pinMod(target.id, mod.id, !pinned.includes(mod.id)),
                  pinned.includes(mod.id) ? "Версия откреплена" : "Версия закреплена",
                ])
              }
            >
              {pinned.includes(mod.id) ? "Открепить" : "Закрепить версию"}
            </button>
          </div>
          {pinned.includes(mod.id) && <p>Открепите мод, чтобы менять его версию.</p>}
          {offline ? (
            <p>Для смены версии нужно подключение к интернету.</p>
          ) : files.length ? (
            <div className="panel-list">
              {files.map((f) => (
                <label className="panel-item" key={f.fileId}>
                  <input
                    type="radio"
                    name="version"
                    disabled={busy}
                    checked={version === f.fileId}
                    onChange={() => setVersion(f.fileId)}
                  />
                  <div>
                    <strong>{f.displayName}</strong>
                    <small>{f.filename}</small>
                  </div>
                  <small>{releaseNames[f.channel]}</small>
                </label>
              ))}
            </div>
          ) : (
            !loading && !error && <p>Других совместимых файлов нет.</p>
          )}
        </>
      )}
      {tab === "drop" && (
        <>
          <p className="panel-note">Моды запускают код на вашем ПК. Добавляйте их только из надёжных источников.</p>
          {request.paths?.map((p) => (
            <strong key={p}>{nameOf(p)}</strong>
          ))}
        </>
      )}
      {tab === "graph" && <Graph rows={rows} initial={request.key} />}
      {tab === "duplicates" && !loading && (
        <>
          {!copies.length && !duplicateIds.length && !error && <h3>Дубликатов нет</h3>}
          {!!copies.length && <h3 title="Совпадает SHA-256">Одинаковые файлы</h3>}
          {copies.map((files) => (
            <div key={files[0]} className="panel-note">
              {files.map((f) => (
                <small key={f} style={{ display: "block" }}>
                  {f}
                </small>
              ))}
            </div>
          ))}
          {!!duplicateIds.length && (
            <>
              <h3>Один мод в нескольких файлах</h3>
              <small>Проверьте, что включена только одна версия.</small>
            </>
          )}
          {duplicateIds.map(([id, names]) => (
            <div key={id} className="panel-item">
              <div>
                <strong>{id}</strong>
                {[...names].map((f) => (
                  <small key={f}>{f}</small>
                ))}
              </div>
            </div>
          ))}
        </>
      )}
      {tab === "compare" && (
        <>
          {other ? (
            <>
              <label>
                Сравнить «{target.displayName}» с{" "}
                <select value={otherId} onChange={(e) => setOtherId(e.target.value)}>
                  {targets
                    .filter((t) => t.id !== target.id)
                    .map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.displayName}
                      </option>
                    ))}
                </select>
              </label>
              {!loading && !error && (
                <>
                  <h3>Различий · {diff.length}</h3>
                  <div className="panel-list">
                    {diff.map((d) => (
                      <div key={d.change + d.item.key} className="panel-item">
                        <div>
                          <strong>{d.item.name}</strong>
                          <small>
                            {d.item.filename} · {d.item.enabled ? "вкл." : "выкл."}
                          </small>
                          {d.other && (
                            <small>
                              → {d.other.filename} · {d.other.enabled ? "вкл." : "выкл."}
                            </small>
                          )}
                        </div>
                        <small>
                          {d.change === "changed"
                            ? "Отличается"
                            : "Только " + (d.change === "left" ? target : other).displayName}
                        </small>
                      </div>
                    ))}
                  </div>
                </>
              )}
            </>
          ) : (
            <p>Для сравнения нужна ещё одна сборка с модами.</p>
          )}
        </>
      )}
      <ErrorNote message={error} />
    </Panel>
  );
}

function Graph({ rows, initial }: { rows: LibraryMod[]; initial?: string }) {
  const [id, setId] = useState(
    initial ?? rows.find((r) => r.dependencies.length || r.dependants.length)?.key ?? rows[0]?.key,
  );
  const byKey = useMemo(() => new Map(rows.map((r) => [r.key, r])), [rows]);
  const item = byKey.get(id);
  if (!item) return <p>Сборка пока пуста.</p>;
  const branch = (ids: string[], title: string) => (
    <div className="graph-branch">
      <strong>{title}</strong>
      {!ids.length && <small>Нет связей</small>}
      {ids.map((k) => (
        <button key={k} className="panel-action" onClick={() => setId(k)}>
          {byKey.get(k)?.name}
        </button>
      ))}
    </div>
  );
  return (
    <>
      <select aria-label="Центральный мод" value={id} onChange={(e) => setId(e.target.value)}>
        {rows.map((r) => (
          <option key={r.key} value={r.key}>
            {r.name}
          </option>
        ))}
      </select>
      <div className="mod-graph">
        {branch(item.dependants, "Зависят от него")}
        <span>→</span>
        <div className="graph-center">
          <strong>{item.name}</strong>
          <small>{item.version}</small>
        </div>
        <span>→</span>
        {branch(item.dependencies, "Ему нужны")}
      </div>
      <p>Нажмите на мод, чтобы увидеть его связи.</p>
    </>
  );
}
