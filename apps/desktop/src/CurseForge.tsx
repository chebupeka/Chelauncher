import { type CSSProperties, type FormEvent, useEffect, useState } from "react";
import { launcherApi, loaderName, normalizedName, readError, type ContentCategory, type ContentDetails, type ContentFile, type ContentKind, type ContentProject, type GameTarget, type InstalledMod, type Instance, type LoaderType, type MinecraftVersion } from "./api";
import { useContextMenu, type MenuEntry } from "./ContextMenu";
import { BlockIcon, Hotbar, VaultPicker, loaderSlots, versionLayers, type Slot, type VaultLayer } from "./Pickers";
import { parseChoice } from "./QuickPlay";
import { RichText } from "./RichText";
import packageIcon from "./assets/icons/package.png";

type CatalogProps = {
  configured: boolean;
  instances: Instance[];
  versions: MinecraftVersion[];
  targetId: string | null;
  initialQuery?: string | null;
  initialKind?: ContentKind | null;
  gameRunning: boolean;
  pendingMods: string[];
  onPendingChange: (key: string, active: boolean) => void;
  onCreate: () => void;
  onBack: () => void;
  onInstalled: (instance: Instance, modName?: string) => void;
  onChanged: (instance: Instance, message: string) => void;
  onMessage: (message: string) => void;
  onBusyChange: (busy: boolean) => void;
};

/** A place a pack or map can go: an instance or the remembered quick-launch version. */
type AssetTarget = { id: string; label: string; target: GameTarget; minecraftVersion: string; loader: LoaderType };

const tabs: { kind: ContentKind; label: string }[] = [
  { kind: "MODPACK", label: "Сборки" },
  { kind: "MOD", label: "Моды" },
  { kind: "RESOURCE_PACK", label: "Ресурспаки" },
  { kind: "SHADER_PACK", label: "Шейдеры" },
  { kind: "WORLD", label: "Карты" },
];
const genreNames: Record<ContentCategory, string> = {
  TECH: "Индустрия", MAGIC: "Магия", ADVENTURE: "Приключения", EXPLORATION: "Исследование", SCI_FI: "Фантастика", QUESTS: "Квесты",
  SKYBLOCK: "Скайблок", HARDCORE: "Хардкор", EXPERT: "Экспертные", HORROR: "Хоррор", COMBAT: "PvP", MULTIPLAYER: "Мультиплеер",
  VANILLA_PLUS: "Ванилла+", LIGHTWEIGHT: "Лёгкие", KITCHEN_SINK: "Огромные", MINI_GAME: "Мини-игры", WORLD_GEN: "Мир и биомы",
  MOBS: "Мобы", EQUIPMENT: "Снаряжение", STORAGE: "Хранение", FOOD: "Еда и фермы", UTILITY: "Удобство", OPTIMIZATION: "Оптимизация",
  DECORATION: "Декор", MAPS: "Карты и HUD", TRANSPORT: "Транспорт", REDSTONE: "Редстоун", CREATE: "Create", LIBRARY: "Библиотеки",
};
/** The sites sort only mods and modpacks by genre, each kind with its own set. */
const kindGenres: Partial<Record<ContentKind, ContentCategory[]>> = {
  MODPACK: ["TECH", "MAGIC", "ADVENTURE", "EXPLORATION", "SCI_FI", "QUESTS", "SKYBLOCK", "HARDCORE", "EXPERT", "HORROR", "COMBAT", "MULTIPLAYER", "VANILLA_PLUS", "LIGHTWEIGHT", "KITCHEN_SINK", "MINI_GAME"],
  MOD: ["TECH", "MAGIC", "ADVENTURE", "WORLD_GEN", "MOBS", "EQUIPMENT", "STORAGE", "FOOD", "UTILITY", "OPTIMIZATION", "DECORATION", "MAPS", "TRANSPORT", "REDSTONE", "CREATE", "HORROR", "LIBRARY"],
};
const providerLabel = (provider: ContentProject["provider"]) => provider === "modrinth" ? "Modrinth" : "CurseForge";
const isAsset = (kind: ContentKind) => kind === "RESOURCE_PACK" || kind === "SHADER_PACK" || kind === "WORLD";

function quickTarget(): AssetTarget | null {
  try {
    const stored = localStorage.getItem("chelauncher.minecraftVersion");
    if (!stored) return null;
    const { version, loader } = parseChoice(stored);
    return { id: "quick", label: `Быстрый запуск · ${loader === "VANILLA" ? "Minecraft" : loaderName(loader)} ${version}`, target: { minecraftVersion: version, loaderType: loader }, minecraftVersion: version, loader };
  } catch { return null; }
}

export function modInstalled(instance: Instance | undefined, item: ContentProject) {
  const name = normalizedName(item.name);
  return Boolean(instance?.managedMods.some(mod =>
    (item.provider === "curseforge" && String(mod.projectId) === item.projectId)
    || (item.provider === "modrinth" && mod.modrinthProjectId === item.projectId)
    || (Boolean(name) && Boolean(mod.projectName) && normalizedName(mod.projectName!) === name)));
}

export function CurseForgeCatalog({ configured, instances, versions, targetId: initialTargetId, initialQuery, initialKind, gameRunning, pendingMods, onPendingChange, onCreate, onBack, onInstalled, onChanged, onMessage, onBusyChange }: CatalogProps) {
  const targets = instances.filter(instance => instance.state === "READY" && instance.loader.loaderType !== "VANILLA");
  const [targetId, setTargetId] = useState(initialTargetId ?? targets[0]?.id ?? "");
  const target = targets.find(instance => instance.id === targetId);
  const quick = quickTarget();
  const assetTargets: AssetTarget[] = [
    ...instances.filter(instance => instance.state === "READY").map(instance => ({ id: instance.id, label: `${instance.displayName} · ${instance.minecraftVersion} · ${loaderName(instance.loader.loaderType)}`, target: { instanceId: instance.id }, minecraftVersion: instance.minecraftVersion, loader: instance.loader.loaderType })),
    ...(quick ? [quick] : []),
  ];
  const [assetTargetId, setAssetTargetId] = useState(initialTargetId ?? assetTargets[0]?.id ?? "");
  const assetTarget = assetTargets.find(item => item.id === assetTargetId);
  const [kind, setKind] = useState<ContentKind>(initialKind ?? (initialTargetId || initialQuery ? "MOD" : "MODPACK"));
  const [text, setText] = useState(initialQuery ?? "");
  const [query, setQuery] = useState(initialQuery ?? "");
  const [modBusy, setModBusy] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [loader, setLoader] = useState<LoaderType | "">("");
  const [genre, setGenre] = useState<ContentCategory | "">("");
  const [page, setPage] = useState(0);
  const [refresh, setRefresh] = useState(0);
  const [results, setResults] = useState<ContentProject[]>([]);
  const [total, setTotal] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [project, setProject] = useState<ContentProject | null>(null);
  const [dialogInstalling, setDialogInstalling] = useState(false);
  const [installError, setInstallError] = useState("");
  const [assetPending, setAssetPending] = useState<string[]>([]);
  const [assetsInstalled, setAssetsInstalled] = useState<string[]>([]);
  const [packBusy, setPackBusy] = useState<string | null>(null);
  // Quick "Добавить" installs run in parallel; the version dialog and pack installs lock the catalog.
  const installing = dialogInstalling || Boolean(packBusy);
  const targetPending = target ? pendingMods.filter(key => key.startsWith(`${target.id}:`)).length : 0;
  const filterVersion = kind === "MOD" ? target?.minecraftVersion ?? "" : isAsset(kind) ? assetTarget?.minecraftVersion ?? "" : version;
  // For Quilt both sites also return Fabric mods.
  const filterLoader = kind === "MOD" ? target?.loader.loaderType ?? "" : kind === "MODPACK" ? loader : "";
  const genres = kindGenres[kind] ?? [];
  const openMenu = useContextMenu();

  useEffect(() => {
    let active = true;
    setBusy(true); setError(""); setResults([]);
    launcherApi.searchContent(kind, query, page, filterVersion || null, filterLoader || null, genre || null)
      .then(result => { if (active) { setResults(result.items); setTotal(result.totalCount); } })
      .catch(reason => { if (active) { setError(readError(reason)); setTotal(0); } })
      .finally(() => { if (active) setBusy(false); });
    return () => { active = false; };
  }, [kind, query, filterVersion, filterLoader, genre, page, refresh]);

  function search(event: FormEvent) { event.preventDefault(); setPage(0); setQuery(text.trim()); setRefresh(value => value + 1); }
  function changeKind(next: ContentKind, nextQuery = "") { setKind(next); setPage(0); setGenre(""); setProject(null); setInstallError(""); setText(nextQuery); setQuery(nextQuery); }
  function cardMenu(item: ContentProject): MenuEntry[] {
    return [
      { label: "Описание", icon: "list", onSelect: () => setProject(item) },
      ...(item.projectUrl ? [{ label: `На ${providerLabel(item.provider)}`, icon: "arrow", onSelect: () => void launcherApi.openLink(item.projectUrl!) } satisfies MenuEntry] : []),
    ];
  }
  const pages = Math.max(1, Math.ceil(Math.min(total, 10000) / 20));

  async function addMod(item: ContentProject) {
    const destination = target;
    if (!destination || installing || gameRunning) return;
    const key = modKey(destination.id, item);
    if (pendingMods.includes(key)) return;
    onPendingChange(key, true); setInstallError("");
    try {
      // The core picks the newest fitting file and falls back to the other site when needed.
      onInstalled(await launcherApi.installContentMod(destination.id, item.provider, item.projectId), item.name);
    } catch (reason) { setInstallError(`«${item.name}»: ${readError(reason)}`); }
    finally { onPendingChange(key, false); }
  }

  async function addAsset(item: ContentProject) {
    const destination = assetTarget;
    if (!destination || gameRunning) return;
    const key = `${destination.id}:${item.provider}:${item.projectId}`;
    if (assetPending.includes(key)) return;
    setAssetPending(current => [...current, key]); setInstallError("");
    try {
      const installedAs = await launcherApi.installContentAsset(destination.target, item.provider, item.projectId);
      setAssetsInstalled(current => [...current, key]);
      onMessage(`«${installedAs}» установлен: ${destination.label}`);
    } catch (reason) { setInstallError(`«${item.name}»: ${readError(reason)}`); }
    finally { setAssetPending(current => current.filter(value => value !== key)); }
  }

  async function installPack(item: ContentProject) {
    if (installing || gameRunning) return;
    setPackBusy(item.projectId); setInstallError(""); onBusyChange(true);
    try {
      // Newest release for the chosen Minecraft version, or overall when no filter is set.
      const [file] = sortedFiles(await launcherApi.contentFiles(item.provider, item.projectId, version || null, null));
      if (!file) { setInstallError(`«${item.name}»: нет доступных версий сборки${version ? ` для Minecraft ${version}` : ""}.`); return; }
      onInstalled(await launcherApi.installCurseforgeModpack(item.projectId, file.fileId, item.name, `CurseForge-${item.projectId}-${Date.now().toString(36)}`));
    } catch (reason) { setInstallError(`«${item.name}»: ${readError(reason)}`); }
    finally { setPackBusy(null); onBusyChange(false); }
  }

  async function changeMod(mod: InstalledMod, action: "toggle" | "remove") {
    if (!target || modBusy) return;
    const name = mod.displayName || mod.filename;
    setModBusy(mod.id); setInstallError("");
    try {
      if (action === "toggle") onChanged(await launcherApi.setModEnabled(target.id, mod.id, !mod.enabled), `«${name}» ${mod.enabled ? "выключен" : "включён"}`);
      else onChanged(await launcherApi.removeMod(target.id, mod.id), `«${name}» удалён из сборки`);
    } catch (reason) { setInstallError(readError(reason)); }
    finally { setModBusy(null); }
  }

  async function updateAll() {
    if (!target || modBusy) return;
    setModBusy("update"); setInstallError("");
    try {
      const report = await launcherApi.updateMods(target.id);
      const kept = report.skipped.length ? `Не обновлены: ${report.skipped.join("; ")}` : "";
      onChanged(report.instance, report.updated ? `Обновлено модов: ${report.updated}${kept && `. ${kept}`}` : kept || "Все моды уже последних версий");
    } catch (reason) { setInstallError(readError(reason)); }
    finally { setModBusy(null); }
  }

  const modsLocked = Boolean(modBusy) || gameRunning || targetPending > 0;
  const placeholder = { MODPACK: "Поиск по сборкам…", MOD: "Поиск по модам…", RESOURCE_PACK: "Поиск по ресурспакам…", SHADER_PACK: "Поиск по шейдерам…", WORLD: "Поиск по картам…" }[kind];
  return <div className="page-scroll catalog-page">
    <div className="catalog-content">
      <Hotbar label="Категории каталога" className="catalog-kinds" value={kind} disabled={installing} onChange={next => changeKind(next)} slots={tabs.map(tab => ({ value: tab.kind, label: tab.label, art: <BlockIcon kind={tab.kind} /> }))} />
      {kind === "MOD" && <section className="mod-target" data-glass>
        {initialTargetId && <button className="secondary-button" disabled={installing} onClick={onBack}>← К сборкам</button>}
        {targets.length > 0 && <Hotbar label="Сборка для добавления модов" className="target-bar" value={targetId} disabled={installing} onChange={next => { setTargetId(next); setPage(0); setInstallError(""); }} slots={targets.map(instanceSlot)} />}
        {!targets.length && <div className="mod-target-empty"><span>Нет сборок с модами.</span><button className="primary-button" disabled={gameRunning} onClick={onCreate}>+ Создать сборку</button></div>}
        {target && <span className="settings-footnote">Установлено: {target.managedMods.length}</span>}
      </section>}
      {isAsset(kind) && <section className="mod-target" data-glass>
        {assetTargets.length > 0 && <Hotbar label="Куда установить" className="target-bar" value={assetTargetId} onChange={next => { setAssetTargetId(next); setPage(0); setInstallError(""); }} slots={assetTargets.map(assetSlot)} />}
        {!assetTargets.length && <div className="mod-target-empty"><span>Нет сборок и версий.</span><button className="primary-button" disabled={gameRunning} onClick={onCreate}>+ Создать сборку</button></div>}
      </section>}
      {kind === "SHADER_PACK" && assetTarget && (assetTarget.loader === "VANILLA"
        ? <p className="settings-footnote">Шейдерам нужна сборка Fabric или Quilt с модом Iris.</p>
        : <p className="settings-footnote">Нужен мод {assetTarget.loader === "FORGE" ? "Oculus" : "Iris"}. <button className="skin-link" onClick={() => changeKind("MOD", assetTarget.loader === "FORGE" ? "Oculus" : "Iris")}>Найти мод</button></p>)}
      {kind === "MOD" && target && target.managedMods.length > 0 && <section className="installed-mods" data-glass>
        <div className="installed-mods-toolbar"><h2>Инвентарь сборки · {target.managedMods.length}</h2><button className="secondary-button" disabled={modsLocked} onClick={() => void updateAll()}>{modBusy === "update" ? "Проверяем обновления…" : "Обновить все"}</button></div>
        <ModInventory key={target.id} mods={target.managedMods} busyId={modBusy} locked={modsLocked} onChange={(mod, action) => void changeMod(mod, action)} />
      </section>}
      {installError && <div className="curseforge-error" role="alert">{installError}</div>}
      {gameRunning && <p className="settings-footnote">Устанавливать можно после завершения игры.</p>}
      {targetPending > 0 && <p className="settings-footnote" role="status">Устанавливаем модов: {targetPending}</p>}
      {!configured && <p className="settings-footnote">CurseForge недоступен, показываем Modrinth.</p>}
      <form className="catalog-filters" onSubmit={search}>
        <label className="catalog-search" data-glass><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden="true"><circle cx="10.5" cy="10.5" r="6.5" /><path d="m16 16 5 5" /></svg><input aria-label="Поиск по каталогу" value={text} disabled={installing} onChange={event => setText(event.target.value)} placeholder={placeholder} /></label>
        <button className="primary-button" disabled={busy || installing} type="submit">Найти</button>
      </form>
      {kind === "MODPACK" && <div className="curseforge-filters">
        <VaultPicker label="Версия Minecraft" value={version} disabled={installing} display={version || "Все версии"} onChange={next => { setVersion(next); setPage(0); }} layers={[{ key: "any", label: "Любая", items: [{ value: "", label: "Все версии" }] }, ...versionLayers(versions.filter(item => item.releaseType === "release"))]} />
        <Hotbar<LoaderType | ""> label="Загрузчик" value={loader} disabled={installing} onChange={next => { setLoader(next); setPage(0); }} slots={[{ value: "", label: "Все", art: <BlockIcon kind="ALL" /> }, ...loaderSlots(["FABRIC", "FORGE", "NEO_FORGE", "QUILT"], loaderName)]} />
      </div>}
      {genres.length > 0 && <Hotbar<ContentCategory | ""> label="Жанр" className="genre-bar" value={genre} disabled={installing} onChange={next => { setGenre(next); setPage(0); }} slots={[{ value: "", label: "Все жанры", art: <BlockIcon kind="ALL" size={18} /> }, ...genres.map(id => ({ value: id, label: genreNames[id], art: <BlockIcon kind={id} size={18} /> }))]} />}
      <div className="catalog-section-title"><h2>{query ? "Результаты поиска" : "Популярное"}</h2><span>{total.toLocaleString("ru-RU")} проектов</span></div>
      {error && <div className="curseforge-error" role="alert">{error}<button className="catalog-link" onClick={() => setRefresh(value => value + 1)}>Повторить</button></div>}
      {busy && <div className="empty-results" role="status">Загружаем каталог…</div>}
      {!busy && !error && results.length === 0 && <div className="empty-results">Ничего не найдено</div>}
      <div className="catalog-grid">{results.map(item => {
        const installed = item.kind === "MOD" && modInstalled(target, item);
        const pending = Boolean(target && pendingMods.includes(modKey(target.id, item)));
        const assetKey = assetTarget ? `${assetTarget.id}:${item.provider}:${item.projectId}` : "";
        const assetBusy = assetPending.includes(assetKey);
        const assetDone = assetsInstalled.includes(assetKey);
        // The whole card opens the project page; its own buttons and links keep their actions.
        return <article className="catalog-card" data-glass key={`${item.provider}:${item.projectId}`} onClick={event => { if (!(event.target as Element).closest("button, a")) setProject(item); }} onContextMenu={event => openMenu(event, cardMenu(item), item.name)}>
          <div className="catalog-cover curseforge-cover">{item.iconUrl ? <img src={item.iconUrl} alt="" loading="lazy" /> : <img className="cover-placeholder" src={packageIcon} alt="" />}</div>
          <div className="catalog-card-body"><h3 title={item.name}><button type="button" className="card-title" onClick={() => setProject(item)}>{item.name}</button></h3><p>{item.summary}</p><div className="card-badges"><span className="badge">↓ {new Intl.NumberFormat("ru-RU", { notation: "compact" }).format(item.downloadCount)}</span><span className={`badge provider-${item.provider}`}>{providerLabel(item.provider)}</span></div>
            {item.kind === "MOD"
              ? <><button className={`catalog-link mod-add-button ${installed ? "mod-is-installed" : ""}`} disabled={installing || gameRunning || !target || installed || pending} onClick={() => void addMod(item)} aria-label={installed ? `${item.name} уже установлен` : `Добавить ${item.name}`}><span aria-hidden="true">{installed ? "✓" : "+"}</span>{installed ? "Установлен" : pending ? "Добавляем…" : "Добавить"}</button><button className="mod-version-link" disabled={installing || gameRunning || !target} onClick={() => setProject(item)}>Выбрать другую версию</button></>
              : isAsset(item.kind)
                ? <><button className={`catalog-link mod-add-button ${assetDone ? "mod-is-installed" : ""}`} disabled={gameRunning || !assetTarget || assetBusy || assetDone} onClick={() => void addAsset(item)} aria-label={assetDone ? `${item.name} установлен` : `Установить ${item.name}`}><span aria-hidden="true">{assetDone ? "✓" : "+"}</span>{assetDone ? "Установлен" : assetBusy ? "Скачиваем…" : "Установить"}</button><button className="mod-version-link" disabled={gameRunning || !assetTarget} onClick={() => setProject(item)}>Выбрать другую версию</button></>
                : <button className="catalog-link mod-add-button" disabled={installing || gameRunning} onClick={() => void installPack(item)} aria-label={`Установить сборку ${item.name}`}><span aria-hidden="true">↓</span>{packBusy === item.projectId ? "Устанавливаем…" : "Установить"}</button>}
            {item.projectUrl && <a className="curseforge-website" href={item.projectUrl} target="_blank" rel="noreferrer">На {providerLabel(item.provider)} ↗</a>}
          </div>
        </article>; })}</div>
      {!busy && !error && pages > 1 && <div className="curseforge-pagination"><button className="secondary-button" disabled={page === 0 || installing} onClick={() => setPage(value => value - 1)}>Назад</button><span>Страница {page + 1} из {pages}</span><button className="secondary-button" disabled={page + 1 >= pages || installing} onClick={() => setPage(value => value + 1)}>Далее</button></div>}
    </div>
    {project && <ProjectDialog key={`${project.provider}:${project.projectId}`} project={project} instances={instances} assetTargets={assetTargets} preferredTargetId={isAsset(project.kind) ? assetTargetId : targetId} packVersion={version} locked={Boolean(packBusy) || gameRunning} onClose={() => setProject(null)} onInstalled={instance => { setProject(null); onInstalled(instance); }} onAssetInstalled={message => { setProject(null); onMessage(message); }} onBusyChange={value => { setDialogInstalling(value); onBusyChange(value); }} />}
  </div>;
}

const instanceSlot = (instance: Instance): Slot<string> => ({ value: instance.id, label: <><b>{instance.displayName}</b><small>{loaderName(instance.loader.loaderType)} {instance.minecraftVersion}</small></>, art: <BlockIcon kind={instance.loader.loaderType} /> });
const assetSlot = (item: AssetTarget): Slot<string> => ({ value: item.id, label: <><b>{item.id === "quick" ? "Быстрый запуск" : item.label.split(" · ")[0]}</b><small>{item.loader === "VANILLA" ? "Minecraft" : loaderName(item.loader)} {item.minecraftVersion}</small></>, art: <BlockIcon kind={item.loader} /> });

/** Two letters standing in for a mod's icon, in a colour derived from its name. */
function itemGlyph(name: string) {
  const words = name.replace(/[^\p{L}\p{N} ]/gu, " ").split(/\s+/).filter(Boolean);
  const letters = words.length > 1 ? words[0][0] + words[1][0] : (words[0] ?? "?").slice(0, 2);
  let hue = 0;
  for (const character of name) hue = (hue * 31 + character.charCodeAt(0)) % 360;
  return { letters: letters.toLocaleUpperCase("ru-RU"), hue };
}

/** Installed mods as an inventory: pick a slot to see its tooltip and actions. */
function ModInventory({ mods, busyId, locked, onChange }: { mods: InstalledMod[]; busyId: string | null; locked: boolean; onChange: (mod: InstalledMod, action: "toggle" | "remove") => void }) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const selected = mods.find(mod => mod.id === selectedId);
  const name = (mod: InstalledMod) => mod.displayName || mod.filename;
  const empty = (9 - mods.length % 9) % 9;
  return <div className="inventory">
    <div className="inventory-grid">
      {mods.map((mod, index) => {
        const glyph = itemGlyph(name(mod));
        return <button key={mod.id ?? `${mod.fileId ?? mod.filename}-${index}`} type="button" className={`inv-slot ${mod.enabled ? "" : "off"}`} aria-pressed={mod.id === selectedId} aria-label={name(mod)} style={{ "--hue": glyph.hue } as CSSProperties} onClick={() => { setSelectedId(mod.id === selectedId ? null : mod.id); setConfirm(false); }}>
          <span className="inv-item" aria-hidden="true">{glyph.letters}</span>
          {busyId === mod.id && <span className="inv-busy" aria-hidden="true" />}
          <span className="inv-tip" aria-hidden="true">{name(mod)}</span>
        </button>;
      })}
      {Array.from({ length: empty }, (_, index) => <span key={`empty-${index}`} className="inv-slot empty" aria-hidden="true" />)}
    </div>
    {selected && <div className="mc-tooltip" role="status">
      <strong>{name(selected)}</strong>
      <span>{selected.modrinthProjectId ? "Modrinth" : "CurseForge"} · {busyId === selected.id ? "Сохраняем…" : selected.enabled ? "Включён" : "Выключен"}</span>
      <div className="mc-tooltip-actions">
        <button type="button" disabled={locked || !selected.id} onClick={() => onChange(selected, "toggle")}>{selected.enabled ? "Выключить" : "Включить"}</button>
        {confirm
          ? <><button type="button" className="danger" disabled={locked || !selected.id} onClick={() => { setConfirm(false); onChange(selected, "remove"); }}>Точно удалить</button><button type="button" onClick={() => setConfirm(false)}>Отмена</button></>
          : <button type="button" className="danger" disabled={locked || !selected.id} onClick={() => setConfirm(true)}>Удалить</button>}
      </div>
    </div>}
  </div>;
}

function modKey(instanceId: string, item: ContentProject) { return `${instanceId}:${item.provider}:${item.projectId}`; }

/** Mirrors the core: only CurseForge leaves files untagged, a Modrinth file without a mod loader is a plugin or datapack. */
function fitsInstance(file: ContentFile, target: Instance) {
  const loader = target.loader.loaderType;
  return file.minecraftVersions.includes(target.minecraftVersion)
    && ((file.provider === "curseforge" && !file.loaders.length) || file.loaders.includes(loader) || (loader === "QUILT" && file.loaders.includes("FABRIC")));
}

function fileLayers(files: ContentFile[]): VaultLayer[] {
  const channels: [ContentFile["channel"], string][] = [["RELEASE", "Релизы"], ["BETA", "Беты"], ["ALPHA", "Альфы"]];
  return channels.map(([channel, label], index) => ({ key: channel, label, deep: index > 0, items: files.filter(file => file.channel === channel).map(file => ({ value: file.fileId, label: file.displayName, hint: file.minecraftVersions.slice(0, 3).join(", ") })) }))
    .filter(layer => layer.items.length);
}

function sortedFiles(files: ContentFile[]) {
  const rank = { RELEASE: 0, BETA: 1, ALPHA: 2 };
  // CurseForge ids grow over time; Modrinth already lists newest first, so keep its order.
  return files.map((file, index) => ({ file, index }))
    .sort((a, b) => rank[a.file.channel] - rank[b.file.channel] || (Number(b.file.fileId) || 0) - (Number(a.file.fileId) || 0) || a.index - b.index)
    .map(item => item.file);
}

/** Mirrors the core: on Quilt the Quilt build of a release goes before its Fabric build. */
function nativeFirst(files: ContentFile[], loader: LoaderType) {
  if (loader !== "QUILT") return files;
  const words = (name: string) => name.toLocaleLowerCase().split(/[^\p{L}\p{N}]+/u)
    .filter(word => word && !["fabric", "quilt", "forge", "neoforge"].includes(word)).join(" ");
  const release = (file: ContentFile) => `${words(file.filename)}|${words(file.displayName)}`;
  const result: ContentFile[] = [];
  for (const file of files) {
    if (result.includes(file)) continue;
    const key = release(file);
    // Names without a version number tell nothing about the release.
    const twin = !file.loaders.includes("QUILT") && /\d/.test(key)
      ? files.find(other => !result.includes(other) && other.loaders.includes("QUILT") && other.channel === file.channel && release(other) === key)
      : undefined;
    if (twin) result.push(twin);
    result.push(file);
  }
  return result;
}

/** Release versions without duplicates, newest first. */
function newestFirst(versions: string[]) {
  const parts = (value: string) => value.split(".").map(Number);
  return [...new Set(versions.filter(value => /^\d+(\.\d+){1,2}$/.test(value)))].sort((a, b) => {
    const [left, right] = [parts(a), parts(b)];
    for (let index = 0; index < 3; index++) {
      const delta = (right[index] ?? 0) - (left[index] ?? 0);
      if (delta) return delta;
    }
    return 0;
  });
}

type ProjectDialogProps = {
  project: ContentProject;
  instances: Instance[];
  assetTargets: AssetTarget[];
  preferredTargetId: string;
  /** The catalog's version filter: a pack's files for it come first. */
  packVersion: string;
  /** Another install or a running game: the page can be read but not installed from. */
  locked: boolean;
  onClose: () => void;
  onInstalled: (instance: Instance) => void;
  onAssetInstalled: (message: string) => void;
  onBusyChange: (busy: boolean) => void;
};

/** A project's page as in TLauncher: pictures and the author's description above the version to install. */
function ProjectDialog({ project, instances, assetTargets, preferredTargetId, packVersion, locked, onClose, onInstalled, onAssetInstalled, onBusyChange }: ProjectDialogProps) {
  const mod = project.kind === "MOD";
  const asset = isAsset(project.kind);
  const pack = project.kind === "MODPACK";
  const targets = instances.filter(instance => instance.state === "READY" && instance.loader.loaderType !== "VANILLA");
  const [targetId, setTargetId] = useState(preferredTargetId || (asset ? assetTargets[0]?.id : targets[0]?.id) || "");
  const target = targets.find(instance => instance.id === targetId);
  const assetTarget = assetTargets.find(item => item.id === targetId);
  const [details, setDetails] = useState<ContentDetails | null>(null);
  const [detailsFailed, setDetailsFailed] = useState(false);
  const [shot, setShot] = useState<number | null>(null);
  const [files, setFiles] = useState<ContentFile[]>([]);
  const [fileId, setFileId] = useState("");
  const [loading, setLoading] = useState(true);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const selected = files.find(file => file.fileId === fileId);
  const installed = mod && modInstalled(target, project);
  const gallery = details?.gallery ?? [];
  const versions = newestFirst(details?.minecraftVersions ?? []);
  const updated = details?.updatedAt ? new Date(details.updatedAt).toLocaleDateString("ru-RU") : null;
  const base = project.provider === "modrinth" ? "https://modrinth.com" : "https://www.curseforge.com";

  useEffect(() => {
    function keys(event: KeyboardEvent) {
      if (event.key === "Escape") { if (shot !== null) setShot(null); else if (!installing) onClose(); }
      else if (shot !== null && gallery.length > 1 && (event.key === "ArrowRight" || event.key === "ArrowLeft")) setShot((shot + (event.key === "ArrowRight" ? 1 : gallery.length - 1)) % gallery.length);
    }
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [installing, onClose, shot, gallery.length]);

  useEffect(() => {
    let active = true;
    launcherApi.contentDetails(project.provider, project.projectId)
      .then(result => { if (active) setDetails(result); })
      .catch(() => { if (active) setDetailsFailed(true); });
    return () => { active = false; };
  }, [project.provider, project.projectId]);

  useEffect(() => {
    let active = true;
    setFiles([]); setFileId(""); setError(""); setLoading(true);
    if ((mod && !target) || (asset && !assetTarget)) { setLoading(false); return; }
    const versionFilter = mod ? target!.minecraftVersion : pack ? packVersion || null : null;
    // The core widens Quilt to Fabric on each site; Modrinth without the filter also lists plugins.
    const loaderFilter = mod ? target!.loader.loaderType : null;
    launcherApi.contentFiles(project.provider, project.projectId, versionFilter, loaderFilter)
      .then(available => {
        if (!active) return;
        // Resource packs and maps keep working across versions, so files for the chosen one just come first.
        const compatible = mod ? nativeFirst(sortedFiles(available.filter(file => fitsInstance(file, target!))), target!.loader.loaderType)
          : asset ? sortedFiles(available).sort((a, b) => Number(b.minecraftVersions.includes(assetTarget!.minecraftVersion)) - Number(a.minecraftVersions.includes(assetTarget!.minecraftVersion)))
            : sortedFiles(available);
        setFiles(compatible); setFileId(compatible[0]?.fileId ?? "");
      })
      .catch(reason => { if (active) setError(readError(reason)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [project.provider, project.projectId, mod, asset, pack, packVersion, targetId, target?.minecraftVersion, target?.loader.loaderType, assetTarget?.minecraftVersion, retry]);

  async function install(event: FormEvent) {
    event.preventDefault();
    if (!selected || locked || (mod && !target) || (asset && !assetTarget)) return;
    setInstalling(true); setError(""); onBusyChange(true);
    try {
      if (asset) {
        const installedAs = await launcherApi.installContentAsset(assetTarget!.target, project.provider, project.projectId, selected.fileId);
        onAssetInstalled(`«${installedAs}» установлен: ${assetTarget!.label}`);
      } else if (pack) {
        onInstalled(await launcherApi.installCurseforgeModpack(project.projectId, selected.fileId, project.name, `CurseForge-${project.projectId}-${Date.now().toString(36)}`));
      } else {
        onInstalled(await launcherApi.installContentMod(target!.id, project.provider, project.projectId, selected.fileId));
      }
    } catch (reason) { setError(readError(reason)); }
    finally { setInstalling(false); onBusyChange(false); }
  }

  const image = shot === null ? null : gallery[shot];
  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget && !installing) onClose(); }}>
    <div className="create-modal project-page" data-glass role="dialog" aria-modal="true" aria-labelledby="project-title">
      <header className="project-head">
        <span className="project-icon">{project.iconUrl ? <img src={project.iconUrl} alt="" /> : <img className="cover-placeholder" src={packageIcon} alt="" />}</span>
        <div className="project-heading">
          <h2 id="project-title">{project.name}</h2>
          <p className="project-meta">{[details?.authors.slice(0, 3).join(", "), `↓ ${new Intl.NumberFormat("ru-RU", { notation: "compact" }).format(project.downloadCount)}`, updated].filter(Boolean).join(" · ")}</p>
          <div className="card-badges">
            {details?.categories.map(id => <span className="badge genre-badge" key={id}><BlockIcon kind={id} size={13} />{genreNames[id]}</span>)}
            {details?.loaders.map(item => <span className="badge" key={item}>{loaderName(item)}</span>)}
            {versions.length > 0 && <span className="badge" title={versions.join(", ")}>{versions.slice(0, 3).join(" · ")}{versions.length > 3 ? ` +${versions.length - 3}` : ""}</span>}
          </div>
        </div>
        <button className="icon-button" aria-label="Закрыть" disabled={installing} onClick={onClose}>✕</button>
      </header>
      <div className="project-body">
        {gallery.length > 0 && <div className="project-gallery">{gallery.map((item, index) => <button type="button" key={item.url} className="project-thumb" title={item.title} onClick={() => setShot(index)}><img src={item.thumbnailUrl ?? item.url} alt={item.title} loading="lazy" /></button>)}</div>}
        {details?.descriptionHtml
          ? <RichText html={details.descriptionHtml} base={base} />
          : <p className="project-summary">{details || detailsFailed ? project.summary : "Загружаем описание…"}</p>}
      </div>
      <form className="project-install" onSubmit={install}>
        {mod && targets.length > 0 && <Hotbar label="Установить в сборку" className="target-bar" value={targetId} disabled={installing} onChange={setTargetId} slots={targets.map(instanceSlot)} />}
        {asset && assetTargets.length > 0 && <Hotbar label="Установить в" className="target-bar" value={targetId} disabled={installing} onChange={setTargetId} slots={assetTargets.map(assetSlot)} />}
        {mod && targets.length === 0 && <p className="settings-footnote">Нет сборок с модами.</p>}
        {project.distributionAllowed === false && <p className="settings-footnote">Автор запретил загрузку через лаунчеры. Кнопка «Добавить» попробует Modrinth.</p>}
        {error && <div className="curseforge-error" role="alert">{error}{!files.length && <button type="button" className="catalog-link" onClick={() => setRetry(value => value + 1)}>Повторить</button>}</div>}
        <div className="project-install-row">
          <VaultPicker label="Версия" value={fileId} disabled={loading || installing || !files.length} placeholder={loading ? "Загружаем…" : "Нет совместимых версий"} onChange={setFileId} layers={fileLayers(files)} />
          {project.projectUrl && <button type="button" className="secondary-button" onClick={() => void launcherApi.openLink(project.projectUrl!)}>{providerLabel(project.provider)} ↗</button>}
          <button className="primary-button" type="submit" disabled={locked || loading || installing || !selected || Boolean(installed) || (mod && !target) || (asset && !assetTarget)}>{installing ? "Установка…" : installed ? "Установлен" : "Установить"}</button>
        </div>
      </form>
    </div>
    {image && <div className="project-lightbox" role="dialog" aria-label={image.title || project.name} onMouseDown={() => setShot(null)}>
      <img src={image.url} alt={image.title} />
      {image.title && <span>{image.title}</span>}
      {gallery.length > 1 && <>
        <button type="button" className="lightbox-step previous" aria-label="Предыдущий снимок" onMouseDown={event => { event.stopPropagation(); setShot((shot! + gallery.length - 1) % gallery.length); }}>‹</button>
        <button type="button" className="lightbox-step next" aria-label="Следующий снимок" onMouseDown={event => { event.stopPropagation(); setShot((shot! + 1) % gallery.length); }}>›</button>
      </>}
    </div>}
  </div>;
}
