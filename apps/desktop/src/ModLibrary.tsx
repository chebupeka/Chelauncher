import { useEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from "react";
import { launcherApi, loaderName, type ContentProject, type InstalledMod, type Instance, type ModPreview } from "./api";
import { Icon } from "./Icon";
import { BlockIcon } from "./Pickers";
import {
  filterLibrary,
  installedIndex,
  isLibrary,
  libraryMods,
  projectTitle,
  type LibraryMod,
  type ModFilter,
  type ModOrder,
} from "./modIndex";
import { RequestCache } from "./requestCache";
import packageIcon from "./assets/icons/package.png";
import { ModTools, useJarDrop, type ModEvents, type ModPanel } from "./ModTools";
import { bytesLabel } from "./modAnalysis";
import "./modLibrary.css";

const empty: ModPreview[] = [];
const previews = new RequestCache<ModPreview[]>(3, 10_000);
const downloads = new Intl.NumberFormat("ru-RU", { notation: "compact" });

export function useModLibrary(target?: Instance) {
  const [snapshot, setSnapshot] = useState<{ id: string; updated: string; data: ModPreview[] }>();
  const [failed, setFailed] = useState(false);
  const [revision, setRevision] = useState(0);
  const id = target?.id,
    updated = target?.updatedAt;
  useEffect(() => {
    if (!id || !updated) return;
    let active = true;
    let latest = 0;
    const load = (force: boolean) => {
      const request = ++latest;
      const current = previews.get(id + "/" + updated, () => launcherApi.modInventory(id), force);
      void current.then(
        (result) => {
          if (active && request === latest) {
            setSnapshot({ id, updated, data: result });
            setFailed(false);
          }
        },
        () => {
          if (active && request === latest) setFailed(true);
        },
      );
    };
    setFailed(false);
    load(revision > 0);
    const refresh = () => load(true);
    window.addEventListener("focus", refresh);
    return () => {
      active = false;
      window.removeEventListener("focus", refresh);
    };
  }, [id, updated, revision]);
  const data = snapshot && snapshot.id === id ? snapshot.data : empty;
  const rows = useMemo(() => {
    const mods = target?.managedMods ?? [];
    if (!snapshot || snapshot.updated === updated) return libraryMods(mods, data);
    // Keep icons while refreshing, without briefly showing a removed JAR as a manual mod.
    const stillOwned = new Set(mods.map((mod) => mod.filename.toLowerCase()));
    return libraryMods(
      mods,
      data.filter((item) => stillOwned.has(item.filename.toLowerCase())),
    );
  }, [data, snapshot, target, updated]);
  const find = useMemo(() => installedIndex(rows), [rows]);
  return { rows, find, failed, retry: () => setRevision((n) => n + 1) };
}

export function ModLogo({ url, fallback }: { url?: string | null; fallback?: string | null }) {
  const [broken, setBroken] = useState<string[]>([]);
  const src = [url, fallback].find((item) => item && !broken.includes(item));
  return (
    <span className="mod-logo" aria-hidden="true">
      <img
        alt=""
        loading="lazy"
        decoding="async"
        referrerPolicy="no-referrer"
        src={src || packageIcon}
        onLoad={(e) => {
          e.currentTarget.classList.toggle("pixel-art", e.currentTarget.naturalWidth <= 48);
        }}
        onError={src ? () => setBroken((old) => [...old, src]) : undefined}
      />
    </span>
  );
}

function Origin({ name }: { name: string }) {
  return (
    <span className="mod-origin" data-origin={name}>
      <span aria-hidden="true" />
      {name}
    </span>
  );
}

export function ModResult({
  item,
  match,
  added,
  blocked,
  pending,
  show,
  add,
  menu,
}: {
  item: ContentProject;
  match?: LibraryMod;
  added: boolean;
  pending: boolean;
  blocked: boolean;
  show: () => void;
  add: () => void;
  menu: (e: MouseEvent) => void;
}) {
  const name = projectTitle(item.name);
  const source = item.provider === "modrinth" ? "Modrinth" : "CurseForge";
  const label = added ? "Добавлено" : pending ? "Установка…" : "Добавить";
  return (
    <article className="mod-result" data-state={added ? "added" : undefined} onContextMenu={menu}>
      <button className="mod-result-main" onClick={show} aria-label={"Подробнее о " + name}>
        <ModLogo url={match?.icon || item.iconUrl} fallback={item.iconUrl} />
        <span className="mod-result-heading">
          <strong title={item.name}>{name}</strong>
          <span className="mod-downloads">
            <Icon name="download" size={13} />
            {downloads.format(item.downloadCount)}
          </span>
        </span>
        <span className="mod-description">{item.summary}</span>
      </button>
      <footer>
        {item.projectUrl ? (
          <button
            className="mod-site"
            onClick={() => void launcherApi.openLink(item.projectUrl!)}
            title={"Открыть на " + source}
          >
            <Origin name={source} />
            <span aria-hidden="true">↗</span>
          </button>
        ) : (
          <Origin name={source} />
        )}
        {!added && (
          <button className="mod-versions" onClick={show} title="Выбрать версию" aria-label={"Выбрать версию " + name}>
            <Icon name="layers" size={16} />
          </button>
        )}
        <button
          className="mod-install"
          aria-label={label + " " + name}
          data-installing={(pending && !added) || undefined}
          aria-busy={pending}
          disabled={added || blocked || pending}
          title={match && !match.enabled ? "Уже в сборке, сейчас выключен" : undefined}
          onClick={add}
        >
          <Icon name={added ? "check" : pending ? "download" : "plus"} size={16} />
          {label}
        </button>
      </footer>
    </article>
  );
}

type Change = (mod: InstalledMod, action: "toggle" | "remove", showError?: (message: string) => void) => void;
type WorkspaceProps = {
  target?: Instance;
  targets: Instance[];
  select: (id: string) => void;
  back?: () => void;
  create: () => void;
  library: ReturnType<typeof useModLibrary>;
  local: boolean;
  offline: boolean;
  configured: boolean;
  switchView: (local: boolean) => void;
  browse: (query: string) => void;
  text: string;
  setText: (text: string) => void;
  submit: () => void;
  locked: boolean;
  busyId: string | null;
  events: ModEvents;
  change: Change;
  catalogFilters: ReactNode;
  children: ReactNode;
  page: number;
};

const filters: Array<[ModFilter, string]> = [
  ["all", "Все"],
  ["active", "Включены"],
  ["disabled", "Выключены"],
  ["libraries", "Зависимости"],
];

export function ModWorkspace({
  target,
  targets,
  select,
  back,
  create,
  library,
  local,
  offline,
  switchView,
  configured,
  browse,
  text,
  setText,
  submit,
  locked,
  busyId,
  events,
  change,
  catalogFilters,
  children,
  page,
}: WorkspaceProps) {
  const { rows } = library;
  const { request, setRequest, drag } = useJarDrop(!locked, target?.id);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<ModFilter>("all");
  const [order, setOrder] = useState<ModOrder>("newest");
  const [list, setList] = useState(() => {
    try {
      return localStorage.getItem("chelauncher.modLayout") === "list";
    } catch {
      return false;
    }
  });
  const [selected, setSelected] = useState<string | null>(null);
  const shown = useMemo(() => filterLibrary(rows, query, filter, order), [rows, query, filter, order]);
  const indexed = useMemo(() => new Map(rows.map((mod) => [mod.key, mod])), [rows]);
  const count = useMemo(() => {
    const active = rows.filter((row) => row.enabled).length;
    return { all: rows.length, active, disabled: rows.length - active, libraries: rows.filter(isLibrary).length };
  }, [rows]);
  const scroll = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const chosen = selected ? indexed.get(selected) : undefined;
  const search = local ? query : text;
  const setSearch = local ? setQuery : setText;
  useEffect(() => {
    setSelected(null);
    setFilter("all");
    setQuery("");
  }, [target?.id]);
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = 0;
  }, [target?.id, local, page, search, filter, order]);
  useEffect(() => {
    function focusSearch(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.code === "KeyF" && !document.querySelector('[aria-modal="true"]')) {
        event.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    }
    window.addEventListener("keydown", focusSearch);
    return () => window.removeEventListener("keydown", focusSearch);
  }, []);
  const switchLayout = (next: boolean) => {
    setList(next);
    try {
      localStorage.setItem("chelauncher.modLayout", next ? "list" : "grid");
    } catch {
      /* Per-session setting. */
    }
  };
  return (
    <section className="mod-workspace" aria-label="Моды">
      <div className="mod-header">
        <div className="mod-context">
          {back && (
            <button className="mod-back" aria-label="К сборкам" title="К сборкам" onClick={back}>
              <Icon name="arrow" size={18} />
            </button>
          )}
          {target ? (
            <label className="mod-target-picker">
              <BlockIcon kind={target.loader.loaderType} size={26} />
              <span>
                <strong title={target.displayName}>{target.displayName}</strong>
                <small>
                  {loaderName(target.loader.loaderType)} · {target.minecraftVersion}
                </small>
              </span>
              <Icon name="chevron" size={17} />
              <select aria-label="Выбрать сборку" value={target.id} onChange={(e) => select(e.target.value)}>
                {targets.map((t) => (
                  <option value={t.id} key={t.id}>
                    {t.displayName} · {loaderName(t.loader.loaderType)} {t.minecraftVersion}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <button className="secondary-button" disabled={offline} onClick={create}>
              <Icon name="plus" size={16} />
              Создать сборку
            </button>
          )}
          <div className="mod-tabs" role="group" aria-label="Раздел модов">
            <button aria-pressed={local} disabled={!target} onClick={() => switchView(true)}>
              <Icon name="layers" size={17} />В сборке <span>{rows.length}</span>
            </button>
            <button aria-pressed={!local} disabled={offline} onClick={() => switchView(false)}>
              <Icon name="puzzle" size={17} />
              Каталог
            </button>
          </div>
        </div>
        <div className="mod-actions">
          <form
            className="mod-search"
            role="search"
            onSubmit={(e) => {
              e.preventDefault();
              if (!local) submit();
            }}
          >
            <Icon name="search" size={19} />
            <input
              ref={input}
              aria-label={local ? "Поиск по модам сборки" : "Поиск по каталогу"}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") setSearch("");
              }}
              placeholder={
                local
                  ? "Найти по названию, версии или файлу…"
                  : configured
                    ? "Поиск модов на Modrinth и CurseForge…"
                    : "Поиск модов на Modrinth…"
              }
            />
            {search ? (
              <button
                type="button"
                aria-label="Очистить поиск"
                onClick={() => {
                  setSearch("");
                  input.current?.focus();
                }}
              >
                <Icon name="close" size={16} />
              </button>
            ) : (
              <kbd>Ctrl F</kbd>
            )}
          </form>
          {local ? (
            <button
              className="secondary-button mod-update"
              onClick={() => setRequest({ tab: "updates" })}
              disabled={offline || locked || !target?.managedMods.length}
            >
              <Icon name="download" size={16} />
              {busyId === "update" ? "Проверяем…" : "Обновить все"}
            </button>
          ) : (
            <button className="primary-button mod-search-button" onClick={submit}>
              Найти
            </button>
          )}
        </div>
        {local ? (
          <div className="mod-local-filters">
            <div className="mod-pills" role="group" aria-label="Состояние модов">
              {filters.map(([id, label]) => (
                <button key={id} onClick={() => setFilter(id)} aria-pressed={filter === id}>
                  {label}
                  <span>{count[id]}</span>
                </button>
              ))}
            </div>
            <button
              className="mod-tool-open panel-action"
              title="Выделение, связи, дубликаты и сравнение сборок"
              onClick={() => setRequest({ tab: "batch" })}
              disabled={!target || locked}
            >
              Инструменты
            </button>
            <label className="mod-sort">
              {order === "newest" ? "Сначала новые" : order === "name" ? "По имени" : "По источнику"}
              <Icon name="chevron" size={14} />
              <select
                aria-label="Сортировка модов"
                value={order}
                onChange={(e) => setOrder(e.target.value as ModOrder)}
              >
                <option value="newest">Сначала новые</option>
                <option value="name">По имени</option>
                <option value="source">По источнику</option>
              </select>
            </label>
            <div className="mod-layout" role="group" aria-label="Вид модов">
              <button aria-pressed={!list} aria-label="Карточки модов" onClick={() => switchLayout(false)}>
                <Icon name="grid" size={15} />
              </button>
              <button aria-pressed={list} aria-label="Список модов" onClick={() => switchLayout(true)}>
                <Icon name="list" size={17} />
              </button>
            </div>
          </div>
        ) : (
          catalogFilters
        )}
      </div>
      {!target && <div className="mod-info">Чтобы добавить мод, выберите или создайте сборку с загрузчиком модов.</div>}
      {local && library.failed && (
        <div className="mod-info" role="status">
          Не удалось прочитать данные файлов. <button onClick={library.retry}>Повторить</button>
        </div>
      )}
      <div className="mod-scroll" ref={scroll}>
        {local ? (
          <>
            <span role="status" className="sr-only">
              Найдено модов {shown.length}
            </span>
            {shown.length ? (
              <div className={"mod-shelf" + (list ? " rows" : "")}>
                {shown.map((row) => (
                  <LibraryTile
                    key={row.key}
                    row={row}
                    open={() => setSelected(row.key)}
                    locked={locked}
                    busy={busyId === row.key}
                    change={change}
                  />
                ))}
              </div>
            ) : (
              <div className="mod-empty">
                <Icon name="puzzle" size={32} />
                <strong>{!rows.length ? "В сборке пока нет модов" : "Подходящих модов нет"}</strong>
                {(filter !== "all" || query) && (
                  <button
                    className="secondary-button"
                    onClick={() => {
                      setQuery("");
                      setFilter("all");
                    }}
                  >
                    Сбросить фильтры
                  </button>
                )}
                {!offline && (
                  <button className="primary-button" onClick={() => browse(query)}>
                    {query ? "Искать в каталоге" : "Открыть каталог"}
                  </button>
                )}
              </div>
            )}
          </>
        ) : (
          children
        )}
      </div>
      {drag && <div className="jar-drop">Добавить JAR в «{target?.displayName}»</div>}
      {request && target && (
        <ModTools
          request={request}
          target={target}
          targets={targets}
          rows={rows}
          offline={offline}
          events={events}
          close={() => setRequest(undefined)}
        />
      )}
      {chosen && local && (
        <ModInspector
          key={chosen.key}
          row={chosen}
          all={indexed}
          select={setSelected}
          close={() => setSelected(null)}
          locked={locked}
          change={change}
          pinned={!!target?.overrides?.pinnedMods?.includes(chosen.key)}
          tools={(tab) => {
            setSelected(null);
            setRequest({ tab, key: chosen.key });
          }}
        />
      )}
    </section>
  );
}

type TileProps = { row: LibraryMod; change: Change; locked: boolean };
function Switch({ row, change, locked }: TileProps) {
  const record = row.record;
  if (!record) return <span className="mod-readonly">{row.enabled ? "Включён" : "Выключен"}</span>;
  return (
    <button
      className="mod-switch"
      type="button"
      role="switch"
      aria-checked={row.enabled}
      disabled={locked}
      title={row.enabled ? "Выключить" : "Включить"}
      aria-label={(row.enabled ? "Выключить " : "Включить ") + row.name}
      onClick={() => change(record, "toggle")}
    >
      <span />
    </button>
  );
}

function LibraryTile({ row, open, locked, busy, change }: TileProps & { open: () => void; busy: boolean }) {
  return (
    <article
      className="mod-tile"
      data-enabled={row.enabled}
      aria-busy={busy}
      onContextMenu={(e) => {
        e.preventDefault();
        open();
      }}
    >
      <button type="button" className="mod-tile-main" onClick={open} aria-label={"Сведения о " + row.name}>
        <ModLogo url={row.icon} />
        <span className="mod-tile-copy">
          <strong title={row.name}>{row.name}</strong>
          <span className="mod-version" title={row.version || row.filename}>
            {row.version || row.filename}
          </span>
          <span className="mod-tile-meta">
            <Origin name={row.source} />
            {row.preview?.sizeBytes != null && <small className="mod-size">{bytesLabel(row.preview.sizeBytes)}</small>}
            {row.dependants.length > 0 && (
              <span className="mod-relations" title="Количество зависимых модов">
                <Icon name="layers" size={13} />
                {row.dependants.length}
              </span>
            )}
          </span>
        </span>
      </button>
      <div className="mod-tile-actions">
        <Switch row={row} change={change} locked={locked} />
        <button className="mod-more" title="Управление модом" aria-label={"Управление " + row.name} onClick={open}>
          <Icon name="more" size={18} />
        </button>
      </div>
    </article>
  );
}

function ModInspector({
  row,
  change,
  locked,
  all,
  select,
  close,
  tools,
  pinned,
}: TileProps & {
  tools: (tab: ModPanel) => void;
  pinned: boolean;
  all: Map<string, LibraryMod>;
  select: (key: string) => void;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState("");
  const alert = useRef<HTMLParagraphElement>(null);
  const act: Change = (mod, action) => {
    setError("");
    change(mod, action, setError);
  };
  const confirmRemoval = (next: boolean) => {
    setError("");
    setConfirm(next);
  };
  useEffect(() => {
    if (error || confirm) alert.current?.scrollIntoView({ block: "nearest" });
  }, [error, confirm]);
  useEffect(() => {
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, []);
  const related = (keys: string[], label: string) =>
    keys.length > 0 && (
      <section>
        <h3>
          {label} <small>{keys.length}</small>
        </h3>
        <div className="mod-related">
          {keys.map((key) => {
            const item = all.get(key)!;
            return (
              <button key={key} onClick={() => select(key)}>
                <ModLogo url={item.icon} />
                <span>{item.name}</span>
                <Icon name="arrow" size={15} />
              </button>
            );
          })}
        </div>
      </section>
    );
  return (
    <dialog
      ref={dialog}
      className="mod-inspector"
      aria-modal="true"
      aria-labelledby="inspected-title"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div>
        <header>
          <ModLogo url={row.icon} />
          <div>
            <h2 id="inspected-title">{row.name}</h2>
            <Origin name={row.source} />
          </div>
          <button className="icon-button" aria-label="Закрыть" onClick={close}>
            <Icon name="close" size={16} />
          </button>
        </header>
        <div className="mod-inspector-body">
          <div className="mod-inspector-state">
            <strong>{row.enabled ? "Включён" : "Выключен"}</strong>
            {row.record && <Switch row={row} locked={locked || confirm} change={act} />}
          </div>
          <dl>
            {row.version && (
              <>
                <dt>Версия</dt>
                <dd>{row.version}</dd>
              </>
            )}
            <dt>Файл</dt>
            <dd>{row.filename}</dd>
            <dt>Размер</dt>
            <dd>{bytesLabel(row.preview?.sizeBytes)}</dd>
            {!!row.preview?.modIds.length && (
              <>
                <dt>ID мода</dt>
                <dd>{row.preview.modIds.join(", ")}</dd>
              </>
            )}
          </dl>
          <div className="panel-row">
            {(row.record?.modrinthProjectId || row.record?.projectId != null) && (
              <button className="panel-action" onClick={() => tools("version")} disabled={locked}>
                {pinned ? "Версия закреплена" : "Версии и закрепление"}
              </button>
            )}
            <button className="panel-action" onClick={() => tools("graph")}>
              Граф связей
            </button>
          </div>
          {related(row.dependencies, "Зависимости")}
          {related(row.dependants, "Используют этот мод")}
          {!row.record && <p>Файл добавлен вручную. Управление доступно в папке mods этой сборки.</p>}
          {error && (
            <p role="alert" ref={alert}>
              {error}
            </p>
          )}
          {confirm && !error && (
            <p role="alert" ref={alert}>
              Удалить «{row.name}» из сборки? Неиспользуемые автоматические зависимости тоже будут удалены.
            </p>
          )}
        </div>
        {row.record && (
          <footer>
            <button
              className="secondary-button mod-remove"
              onClick={() => (confirm ? act(row.record!, "remove") : confirmRemoval(true))}
              disabled={locked}
            >
              <Icon name="trash" size={16} />
              {confirm ? "Подтвердить удаление" : "Удалить мод"}
            </button>
            <button className="secondary-button" onClick={() => (confirm ? confirmRemoval(false) : close())}>
              {confirm ? "Отмена" : "Закрыть"}
            </button>
          </footer>
        )}
      </div>
    </dialog>
  );
}
