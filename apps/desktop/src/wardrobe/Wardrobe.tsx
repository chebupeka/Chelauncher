import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";
import { launcherApi, readError, type Profile, type SkinModel } from "../api";
import { Panel, Tabs, ErrorNote } from "../Panel";
import { SkinViewer } from "../SkinViewer";
import { rememberSkin } from "../PlayerHead";
import { designCount, variantsPerStyle, designAt, styles } from "./designs";
import {
  dataUrl,
  pngBytes,
  remember,
  readSkin,
  listSkins,
  removeEntry,
  recordProfileSkin,
  type Appearance,
  type SkinRecord,
} from "./library";
import { browse, createdSkin, frontTexture, loadTexture, type Page, type MineSkin } from "./texture";
import { importCollection } from "./importCollection";
import { SkinEditor } from "./SkinEditor";
import { AppearanceBuilder } from "./AppearanceBuilder";
import "./wardrobe.css";

const size = 18;
type Section = "studio" | "online" | "saved" | "history";
type Entry = number | SkinRecord | MineSkin;
const sections: [Section, string][] = [
  ["studio", "Мастерская"],
  ["online", "MineSkin"],
  ["saved", "Коллекции"],
  ["history", "История"],
];
function random(limit: number) {
  return Math.floor(Math.random() * limit);
}
function keyOf(item: Entry) {
  return typeof item === "number" ? "n" + item : "uuid" in item ? item.uuid : item.key;
}
function Tile({
  item,
  selected,
  select,
  disabled,
}: {
  item: Entry;
  selected: boolean;
  select: (a: Appearance) => void;
  disabled: boolean;
}) {
  const [tile, setTile] = useState<{ skin: Appearance; front: string }>(),
    [error, setError] = useState(""),
    [retry, setRetry] = useState(0);
  useEffect(() => {
    let active = true;
    async function render() {
      const skin =
        typeof item === "number" ? createdSkin(item) : "uuid" in item ? await loadTexture(item) : await readSkin(item);
      const front = await frontTexture(skin);
      if (active) setTile({ skin, front });
    }
    void render().catch((e) => {
      if (active) setError(readError(e));
    });
    return () => {
      active = false;
    };
  }, [item, retry]);
  return (
    <button
      className="skin-tile"
      disabled={disabled || (!error && !tile)}
      aria-pressed={selected}
      title={error || tile?.skin.name}
      onClick={() => {
        if (tile) select(tile.skin);
        else {
          setError("");
          setRetry(retry + 1);
        }
      }}
    >
      {tile ? (
        <>
          <img alt="" src={tile.front} />
          <span>{tile.skin.name}</span>
        </>
      ) : (
        <span>{error ? "Повторить" : "…"}</span>
      )}
    </button>
  );
}
export function Wardrobe({
  profile,
  png,
  onProfile,
  close,
}: {
  profile: Profile;
  png: number[] | null;
  onProfile: (v: Profile) => void;
  close: () => void;
}) {
  const owner = profile.profileId;
  const [section, setSection] = useState<Section>("studio"),
    [style, setStyle] = useState(-1),
    [page, setPage] = useState(0);
  const [all, setAll] = useState<SkinRecord[]>([]),
    [collection, setCollection] = useState(""),
    [addTo, setAddTo] = useState("Избранное");
  const [search, setSearch] = useState(""),
    [number, setNumber] = useState("");
  const [onlineQuery, setOnlineQuery] = useState(""),
    [onlineFilter, setOnlineFilter] = useState("");
  const [online, setOnline] = useState<Page[]>([]),
    [loading, setLoading] = useState(false),
    [feedError, setFeedError] = useState(""),
    [retry, setRetry] = useState(0);
  const [error, setError] = useState(""),
    [note, setNote] = useState(""),
    [busy, setBusy] = useState(false),
    [edit, setEdit] = useState(false),
    [building, setBuilding] = useState(false);
  const [skin, setSkin] = useState<Appearance>(() =>
    png ? { url: dataUrl(new Uint8Array(png)), model: profile.skinModel, name: "Текущий скин" } : createdSkin(0),
  );
  const [selection, setSelection] = useState(png ? "" : "n0");
  const scroll = useRef<HTMLDivElement>(null);
  const localFiles = useRef<HTMLInputElement>(null);
  const [importing, setImporting] = useState<AbortController>();
  const destination = collection || addTo.trim().slice(0, 40) || "Избранное";
  const collections = useMemo(
    () => Array.from(new Set(["Избранное", ...all.flatMap((v) => v.sets)])).sort((a, b) => a.localeCompare(b, "ru")),
    [all],
  );
  const stored = useMemo(
    () =>
      all
        .filter(
          (v) =>
            (section === "saved" ? (collection ? v.sets.includes(collection) : v.sets.length > 0) : v.used > 0) &&
            v.name.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()),
        )
        .sort((a, b) => (section === "history" ? b.used - a.used : b.updated - a.updated)),
    [section, search, collection, all],
  );
  const limit = section === "studio" ? (style === -1 ? designCount : variantsPerStyle) : stored.length;
  const pages = Math.max(1, Math.ceil(limit / size));
  const feed = section === "online";
  const entries: Entry[] =
    section === "studio"
      ? Array.from({ length: Math.max(0, Math.min(size, limit - size * page)) }, (_, i) =>
          designAt(i + size * page, style < 0 ? undefined : style),
        )
      : feed
        ? (online[page]?.skins ?? [])
        : stored.slice(page * size, (page + 1) * size);
  const chosen = all.find((s) => s.key === selection);
  async function refresh() {
    setAll(await listSkins(owner));
  }
  useEffect(() => {
    void refresh().catch((e) => setError(readError(e)));
  }, [owner]);
  useEffect(() => {
    if (!feed && page >= pages) setPage(pages - 1);
    scroll.current?.scrollTo(0, 0);
  }, [section, pages, page, style, collection, search]);
  useEffect(() => {
    if (!feed || online[page]) return;
    const cursor = page === 0 ? null : online[page - 1]?.next;
    let active = true;
    setFeedError("");
    setLoading(true);
    const timer = setTimeout(() => {
      browse(cursor, onlineFilter)
        .then((result) => {
          if (!active) return;
          setOnline((old) => {
            const pages = old.slice();
            pages[page] = result;
            return pages;
          });
        })
        .catch((e) => {
          if (active) setFeedError(readError(e));
        })
        .finally(() => {
          if (active) setLoading(false);
        });
    }, 150);
    return () => {
      active = false;
      clearTimeout(timer);
      setLoading(false);
    };
  }, [page, feed, online, retry, onlineFilter]);
  function searchCatalog(query: string) {
    setOnlineFilter(query.trim());
    setOnlineQuery(query.trim());
    setOnline([]);
    setPage(0);
    setFeedError("");
    scroll.current?.scrollTo(0, 0);
  }
  function choose(value: Appearance, key = "") {
    setSkin(value);
    setSelection(key);
    setError("");
    setNote("");
  }
  function go(id: number) {
    const type = id % styles.length;
    const filtered = style < 0 ? -1 : type;
    setStyle(filtered);
    setPage(Math.floor((filtered === -1 ? id : Math.floor(id / styles.length)) / size));
    choose(createdSkin(id), "n" + id);
  }
  async function action(run: () => Promise<string>) {
    setError("");
    setNote("");
    setBusy(true);
    try {
      setNote(await run());
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  }
  async function addFiles(files: File[]) {
    const controller = new AbortController();
    setImporting(controller);
    try {
      return await importCollection(owner, files, destination, all, controller.signal, (n) =>
        setNote("Импорт PNG · " + n + " из " + files.length),
      );
    } finally {
      setImporting(undefined);
      setNote("");
      setSearch("");
      setPage(0);
      const updated = await listSkins(owner);
      setAll(updated);
      if (updated.some((v) => v.sets.includes(destination))) setCollection(destination);
    }
  }
  async function wear() {
    const bytes = Array.from(pngBytes(skin.url));
    if (png) await recordProfileSkin(owner, png, profile.skinModel, "Предыдущий скин");
    const result = await launcherApi.setProfileSkin(owner, bytes, skin.model);
    rememberSkin(result, bytes);
    onProfile(result);
    try {
      await remember(owner, skin);
      await refresh();
    } catch (e) {
      return "Скин надет. Ошибка записи в историю. " + readError(e);
    }
    return "Новый скин появится при следующем запуске.";
  }
  async function save() {
    const name = addTo.trim() || "Избранное";
    const key = await remember(owner, skin, name);
    await refresh();
    setSelection(key);
    return "Добавлено в «" + name + "»";
  }
  async function remove(set?: string) {
    if (!chosen) return "";
    await removeEntry(chosen, set);
    await refresh();
    return set ? "Удалено из «" + set + "»" : "Запись удалена из истории";
  }
  return (
    <Panel
      title="Гардероб"
      kicker={profile.nickname}
      close={close}
      wide
      busy={busy}
      className="wardrobe"
      footer={
        <>
          <div className="grow" role="status">
            {error ? <ErrorNote message={error} /> : <small>{note}</small>}
          </div>
          <button
            className="secondary-button"
            disabled={busy}
            onClick={() =>
              void action(async () =>
                (await invoke<boolean>("export_skin", { png: Array.from(pngBytes(skin.url)) })) ? "PNG сохранён" : "",
              )
            }
          >
            Экспорт PNG
          </button>
          <button className="primary-button" disabled={busy} onClick={() => void action(wear)}>
            Надеть
          </button>
        </>
      }
    >
      <div className="wardrobe-layout">
        <div className="skin-shelf">
          <Tabs<Section>
            items={sections}
            value={section}
            disabled={busy}
            change={(s) => {
              setSection(s);
              setPage(0);
              setSearch("");
              setFeedError("");
              setNote("");
            }}
          />
          {section === "studio" ? (
            <div className="panel-row">
              <select
                aria-label="Стиль одежды"
                value={style}
                onChange={(e) => {
                  setStyle(+e.target.value);
                  setPage(0);
                }}
              >
                <option value={-1}>Все стили</option>
                {styles.map((name, i) => (
                  <option key={i} value={i}>
                    {name}
                  </option>
                ))}
              </select>
              <form
                className="panel-row grow"
                onSubmit={(e) => {
                  e.preventDefault();
                  const n = Number(number);
                  if (Number.isInteger(n) && n > 0 && n <= designCount) go(n - 1);
                  else setError("Введите номер от 1 до " + designCount);
                }}
              >
                <input
                  className="grow"
                  inputMode="numeric"
                  placeholder="№ образа"
                  aria-label="Номер образа"
                  value={number}
                  maxLength={10}
                  onChange={(e) => setNumber(e.target.value)}
                />
                <button className="panel-action">Найти</button>
              </form>
              <button
                className="panel-action"
                onClick={() => go(designAt(random(limit), style < 0 ? undefined : style))}
              >
                Случайный
              </button>
            </div>
          ) : feed ? (
            <form
              className="panel-row"
              onSubmit={(event) => {
                event.preventDefault();
                searchCatalog(onlineQuery);
              }}
            >
              <input
                type="search"
                className="grow"
                aria-label="Поиск скинов MineSkin"
                placeholder="Поиск на MineSkin, например Knight"
                value={onlineQuery}
                maxLength={48}
                onChange={(e) => setOnlineQuery(e.target.value)}
              />
              <button className="panel-action" disabled={busy || loading}>
                Найти
              </button>
              {!!onlineFilter && (
                <button className="panel-action" type="button" disabled={busy} onClick={() => searchCatalog("")}>
                  Все скины
                </button>
              )}
            </form>
          ) : (
            <div className="panel-row">
              {section === "saved" && (
                <select
                  value={collection}
                  aria-label="Коллекция"
                  disabled={busy}
                  onChange={(e) => {
                    setCollection(e.target.value);
                    setPage(0);
                  }}
                >
                  <option value="">Все коллекции</option>
                  {collections.map((s) => (
                    <option key={s}>{s}</option>
                  ))}
                </select>
              )}
              {section === "saved" && (
                <>
                  <input
                    hidden
                    ref={localFiles}
                    type="file"
                    accept=".png,image/png"
                    aria-label="PNG для коллекции"
                    multiple
                    onChange={(event) => {
                      const files = Array.from(event.currentTarget.files ?? []);
                      event.currentTarget.value = "";
                      if (files.length && !busy) void action(() => addFiles(files));
                    }}
                  />
                  {importing ? (
                    <button className="panel-action" onClick={() => importing.abort()}>
                      Остановить
                    </button>
                  ) : (
                    <button
                      className="panel-action"
                      title={"Добавить один или несколько скинов в «" + destination + "»"}
                      disabled={busy}
                      onClick={() => localFiles.current?.click()}
                    >
                      Импорт PNG
                    </button>
                  )}
                </>
              )}
              <input
                className="grow"
                disabled={busy}
                placeholder="Поиск по названию"
                value={search}
                onChange={(e) => {
                  setSearch(e.target.value);
                  setPage(0);
                }}
              />
            </div>
          )}
          <div className="skin-tiles" ref={scroll}>
            {entries.map((item) => (
              <Tile
                key={keyOf(item)}
                item={item}
                disabled={busy}
                selected={keyOf(item) === selection}
                select={(s) => choose(s, keyOf(item))}
              />
            ))}
            {!entries.length && (
              <div>
                {feedError ? (
                  <>
                    <ErrorNote message={feedError} />
                    <button className="panel-action" onClick={() => setRetry(retry + 1)}>
                      Повторить
                    </button>
                  </>
                ) : loading ? (
                  "Загрузка…"
                ) : section === "saved" ? (
                  "Добавьте скины через «Импорт PNG»."
                ) : section === "history" ? (
                  "Здесь будут последние 60 надетых скинов."
                ) : feed && onlineFilter ? (
                  "Скинов не найдено. Попробуйте другое название."
                ) : (
                  "Скинов пока нет."
                )}
              </div>
            )}
          </div>
          <div className="panel-row skin-paging">
            <button className="panel-action" disabled={page === 0 || busy} onClick={() => setPage(page - 1)}>
              ← Назад
            </button>
            <small>
              {section === "studio"
                ? limit.toLocaleString("ru-RU") + " комбинаций"
                : feed
                  ? "MineSkin"
                  : "Скинов " + limit}{" "}
              · стр. {(page + 1).toLocaleString("ru-RU")}
            </small>
            <button
              className="panel-action"
              disabled={busy || (feed ? !online[page]?.next : page + 1 >= pages)}
              onClick={() => setPage(page + 1)}
            >
              Дальше →
            </button>
          </div>
        </div>
        <aside className="skin-inspector">
          <div className="skin-stage-preview">
            <SkinViewer src={skin.url} slim={skin.model === "SLIM"} scale={5} />
          </div>
          {skin.design != null && (
            <button className="skin-customize panel-action" disabled={busy} onClick={() => setBuilding(true)}>
              Конструктор образа
            </button>
          )}
          <input
            aria-label="Название скина"
            value={skin.name}
            disabled={busy}
            maxLength={60}
            onChange={(e) => setSkin({ ...skin, name: e.target.value })}
          />
          <div className="panel-row">
            <Tabs<SkinModel>
              value={skin.model}
              disabled={busy}
              items={[
                ["CLASSIC", "Classic"],
                ["SLIM", "Slim"],
              ]}
              change={(model) => {
                setSkin(
                  skin.design == null
                    ? { ...skin, model }
                    : { ...createdSkin(skin.design, model === "SLIM"), name: skin.name },
                );
                setSelection("");
              }}
            />
            <button className="panel-action" disabled={busy} onClick={() => setEdit(true)}>
              Изменить
            </button>
          </div>
          <div className="panel-row">
            <input
              list="skin-collections"
              className="grow"
              maxLength={40}
              aria-label="Добавить в коллекцию"
              placeholder="Новая коллекция"
              value={addTo}
              onChange={(e) => setAddTo(e.target.value)}
            />
            <datalist id="skin-collections">
              {collections.map((s) => (
                <option key={s} value={s} />
              ))}
            </datalist>
            <button className="panel-action" disabled={busy} onClick={() => void action(save)}>
              Сохранить
            </button>
          </div>
          {skin.credit && (
            <button
              className="skin-link"
              onClick={() =>
                void action(async () => {
                  await launcherApi.openLink("https://mineskin.org/" + skin.credit);
                  return "";
                })
              }
            >
              Открыть на MineSkin ↗
            </button>
          )}
          {chosen && (
            <div className="panel-row">
              {chosen.sets.map((s) => (
                <button
                  className="skin-link"
                  key={s}
                  disabled={busy}
                  onClick={() => void action(() => remove(s))}
                  title="Убрать из коллекции"
                >
                  {s} ×
                </button>
              ))}
              {section === "history" && chosen.used > 0 && (
                <button className="skin-link" disabled={busy} onClick={() => void action(() => remove())}>
                  Убрать из истории
                </button>
              )}
            </div>
          )}
        </aside>
      </div>
      {building && skin.design != null && (
        <AppearanceBuilder
          skin={skin}
          initial={skin.design}
          close={() => setBuilding(false)}
          apply={(next) => {
            setBuilding(false);
            choose(next, "n" + next.design);
            if (next.design != null) {
              setNumber(String(next.design + 1));
              if (section === "studio") {
                if (style !== -1) setStyle(next.design % styles.length);
                setPage(Math.floor((style === -1 ? next.design : Math.floor(next.design / styles.length)) / size));
              }
            }
          }}
        />
      )}
      {edit && (
        <SkinEditor
          skin={skin}
          close={() => setEdit(false)}
          apply={(v) => {
            choose(v);
            setEdit(false);
            setNote("Сохраните образ в коллекцию или наденьте его.");
          }}
        />
      )}
    </Panel>
  );
}
