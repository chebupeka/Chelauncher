import { type CSSProperties, type FormEvent, type MouseEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { launcherApi, loaderName, readError, type BoostOptions, type ContentKind, type GameTarget, type GlobalSettings, type InstalledGames, type Instance, type LoaderType, type LoaderVersion, type MinecraftVersion, type ProcessExit, type Profile, type SystemMemory } from "./api";
import { CurseForgeCatalog } from "./CurseForge";
import { ModpackGenerator } from "./ModpackGenerator";
import { BoostDialog, BoostOptionsPanel, effectiveBoostOptions, readBoostOptions, saveBoostOptions } from "./FpsBoost";
import { CrashDialog, LaunchProgressBar } from "./LaunchFeedback";
import { QuickPlay, type LoaderVersionLists } from "./QuickPlay";
import { AccountPage, AccountSwitcher } from "./Account";
import { PlayerHead } from "./PlayerHead";
import { markVisit, recordSession } from "./activity";
import { BlockIcon, ChoiceTile, Hotbar, MemoryBar, VaultPicker, loaderSlots, versionLayers } from "./Pickers";
import { SeasonalScene, currentSeason, readAtmospherePreference, type Season } from "./SeasonalScene";
import { Icon, type IconName } from "./Icon";
import { useContextMenu, type MenuEntry } from "./ContextMenu";
import { DeleteDialog } from "./DeleteDialog";
import { useOnline } from "./connection";
import heroImage from "./assets/scenes/hero.png";
import vanillaImage from "./assets/scenes/vanilla.png";
import netherImage from "./assets/scenes/nether.png";
import winterImage from "./assets/scenes/winter.png";
import springImage from "./assets/scenes/spring.webp";
import oceanImage from "./assets/scenes/ocean.webp";
import cavesImage from "./assets/scenes/caves.webp";
import endImage from "./assets/scenes/end.webp";
import desertImage from "./assets/scenes/desert.webp";
import successIcon from "./assets/icons/success.png";
import errorIcon from "./assets/icons/error.png";
import infoIcon from "./assets/icons/info.png";

type Page = "play" | "instances" | "catalog" | "generator" | "settings" | "account";
const accountKey = "chelauncher.account";
// The rail is an inventory column: digits 1–5 pick a page, like hotbar slots in the game.
// `network` pages have nothing to show offline and stay closed until the internet returns.
const navigation: { page: Page; icon: IconName; label: string; network?: boolean }[] = [
  { page: "play", icon: "play", label: "Играть" },
  { page: "instances", icon: "home", label: "Сборки" },
  { page: "catalog", icon: "grid", label: "Каталог", network: true },
  { page: "generator", icon: "sparkles", label: "ИИ-сборка", network: true },
  { page: "settings", icon: "settings", label: "Настройки" },
];
const scenes = [heroImage, vanillaImage, netherImage, winterImage, oceanImage, cavesImage, endImage, desertImage];
/** A pack keeps its scene for life: it is picked from the id, not from the pack's place in the list. */
function sceneFor(id: string) {
  let hash = 0;
  for (const char of id) hash = (hash * 31 + char.charCodeAt(0)) | 0;
  return scenes[Math.abs(hash) % scenes.length];
}
const seasonWorlds: Record<Season, string> = { autumn: heroImage, winter: winterImage, spring: springImage, summer: vanillaImage };
type Notice = { text: string; kind: "success" | "error" | "info" };
const noticeIcons: Record<Notice["kind"], string> = { success: successIcon, error: errorIcon, info: infoIcon };
const starters: { name: string; directory: string; loader: LoaderType; image: string }[] = [
  { name: "Моё приключение", directory: "MyAdventure", loader: "VANILLA", image: heroImage },
  { name: "Лесной мир", directory: "ForestWorld", loader: "FABRIC", image: vanillaImage },
  { name: "Огненный мир", directory: "FireWorld", loader: "VANILLA", image: netherImage },
  { name: "Зимняя долина", directory: "WinterValley", loader: "VANILLA", image: winterImage },
];
const modLoaders: LoaderType[] = ["FABRIC", "FORGE", "NEO_FORGE", "QUILT"];
/** Only the very first start has no saved version lists; past this the launcher opens and they keep loading. */
const startupListsTimeoutMs = 10_000;
const inTauri = () => Boolean((window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__);

export function App() {
  const [booting, setBooting] = useState(() => inTauri());
  const [page, setPage] = useState<Page>("play");
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [profileId, setProfileId] = useState<string | null>(null);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [loaderGames, setLoaderGames] = useState<LoaderVersionLists>({});
  const [versionsLoading, setVersionsLoading] = useState(true);
  const [versionsError, setVersionsError] = useState("");
  const [catalogTargetId, setCatalogTargetId] = useState<string | null>(null);
  const [catalogQuery, setCatalogQuery] = useState<string | null>(null);
  const [catalogKind, setCatalogKind] = useState<ContentKind | null>(null);
  const [creating, setCreating] = useState(false);
  const [createBusy, setCreateBusy] = useState(false);
  const [createError, setCreateError] = useState("");
  const [instanceName, setInstanceName] = useState("");
  const [instanceVersion, setInstanceVersion] = useState("");
  const [loaderType, setLoaderType] = useState<LoaderType>("FABRIC");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersion[]>([]);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const [boostOnCreate, setBoostOnCreate] = useState(true);
  const [boostOptions, setBoostOptions] = useState<BoostOptions>(readBoostOptions);
  const [boostDialog, setBoostDialog] = useState<Instance | null>(null);
  const [deleting, setDeleting] = useState<Instance | null>(null);
  const openMenu = useContextMenu();
  const [curseforgeConfigured, setCurseforgeConfigured] = useState(false);
  const [aiConfigured, setAiConfigured] = useState(false);
  const [contentBusy, setContentBusy] = useState(false);
  const [pendingMods, setPendingMods] = useState<string[]>([]);
  const [launchingId, setLaunchingId] = useState<string | null>(null);
  const [launchTitle, setLaunchTitle] = useState("");
  const [crash, setCrash] = useState<{ title: string; exit: ProcessExit } | null>(null);
  const [memoryMib, setMemoryMib] = useState(4096);
  const [memoryAuto, setMemoryAuto] = useState(true);
  const [systemMemory, setSystemMemory] = useState<SystemMemory>({ totalMib: null, recommendedMib: null });
  const [windowWidth, setWindowWidth] = useState("");
  const [windowHeight, setWindowHeight] = useState("");
  const [fullscreen, setFullscreen] = useState(false);
  const [jvmArgs, setJvmArgs] = useState("");
  const [settingsBusy, setSettingsBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [instanceQuery, setInstanceQuery] = useState("");
  const [view, setView] = useState<"grid" | "list">("grid");
  const [season, setSeason] = useState(currentSeason);
  const [atmosphereEnabled, setAtmosphereEnabled] = useState(readAtmospherePreference);
  const online = useOnline();
  const wasOnline = useRef(online);
  const [installed, setInstalled] = useState<InstalledGames>({ versions: [], instanceIds: [] });

  useEffect(() => {
    const timer = window.setInterval(() => setSeason(currentSeason()), 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, []);
  // The accent colour follows the season, including dialogs rendered outside the app frame.
  useEffect(() => { document.documentElement.dataset.season = season; }, [season]);

  useEffect(() => {
    function pickSlot(event: KeyboardEvent) {
      const index = Number(event.key) - 1;
      if (event.defaultPrevented || event.ctrlKey || event.altKey || event.metaKey || contentBusy || !(index >= 0 && index < navigation.length) || (!online && navigation[index].network)) return;
      // Typing, a focused hotbar or slider, or an open dialog keeps the digit for itself.
      if ((event.target as HTMLElement).closest?.("input, textarea, select, [contenteditable='true'], [role='radiogroup'], [role='slider']") || document.querySelector("[aria-modal='true']")) return;
      goTo(navigation[index].page);
    }
    window.addEventListener("keydown", pickSlot);
    return () => window.removeEventListener("keydown", pickSlot);
  }, [contentBusy, online]);

  useEffect(() => {
    if (wasOnline.current === online) return;
    wasOnline.current = online;
    if (!inTauri()) return;
    void refreshInstalled();
    if (!online) return;
    // Lists that failed while the internet was gone load again as soon as it is back.
    if (versionsError) void loadVersions();
    if (modLoaders.some(loader => !loaderGames[loader])) void loadLoaderGames();
  }, [online]);
  // The catalog and the generator need the internet; offline the library of installed packs takes their place.
  useEffect(() => {
    if (!online && !contentBusy && navigation.some(item => item.page === page && item.network)) setPage("instances");
  }, [online, contentBusy, page]);

  function toggleAtmosphere() {
    const next = !atmosphereEnabled;
    setAtmosphereEnabled(next);
    try { localStorage.setItem("chelauncher.atmosphere", next ? "on" : "off"); }
    catch { /* The setting still works when browser storage is unavailable. */ }
  }

  useEffect(() => {
    if (booting || !inTauri()) return;
    // Hidden WebView windows can pause animation frames; reveal after React commits.
    void invoke("finish_startup").catch(fail);
  }, [booting]);

  useEffect(() => {
    if (!inTauri()) return;
    const started = Date.now();
    // Version lists are part of starting up: the splash stays until they are in,
    // but a slow network never keeps the launcher closed for longer than this.
    const lists = Promise.race([
      Promise.allSettled([loadVersions(), loadLoaderGames()]),
      new Promise(resolve => window.setTimeout(resolve, startupListsTimeoutMs)),
    ]);
    Promise.allSettled([launcherApi.profiles(), launcherApi.instances(), launcherApi.settings()])
      .then(async ([p, i, s]) => {
        if (p.status === "fulfilled") {
          setProfiles(p.value);
          let remembered: string | null = null;
          try { remembered = localStorage.getItem(accountKey); } catch { /* Falls back to the first account. */ }
          setProfileId(p.value.find(profile => profile.profileId === remembered)?.profileId ?? p.value[0]?.profileId ?? null);
        }
        if (i.status === "fulfilled") { setInstances(i.value); setSelectedId(i.value[0]?.id ?? null); }
        if (s.status === "fulfilled") applySettings(s.value);
        const failed = [p, i, s].find(x => x.status === "rejected");
        if (failed?.status === "rejected") fail(failed.reason);
        await lists;
        window.setTimeout(() => setBooting(false), Math.max(0, 550 - (Date.now() - started)));
      });
    // RAM is detected in the background right after start; ask again shortly if it is not ready.
    const readMemory = (attempt: number) => launcherApi.systemMemory().then(memory => {
      setSystemMemory(memory);
      if (memory.totalMib === null && attempt < 10) window.setTimeout(() => void readMemory(attempt + 1), 1500);
    }).catch(() => undefined);
    void readMemory(0);
    void refreshInstalled();
    launcherApi.curseforgeConfigured().then(setCurseforgeConfigured).catch(fail);
    launcherApi.aiConfigured().then(setAiConfigured).catch(fail);
  }, []);

  useEffect(() => {
    if (!instanceVersion || loaderType === "VANILLA" || !inTauri()) { setLoaderVersions([]); setLoaderVersion(""); setLoaderLoading(false); return; }
    let active = true;
    setLoaderVersions([]); setLoaderVersion(""); setLoaderLoading(true); setCreateError("");
    launcherApi.loaderVersions(instanceVersion, loaderType).then(available => {
      if (!active) return;
      setLoaderVersions(available);
      setLoaderVersion(available.find(x => x.stable)?.version ?? available[0]?.version ?? "");
    }).catch(error => { if (active) setCreateError(readError(error)); })
      .finally(() => { if (active) setLoaderLoading(false); });
    return () => { active = false; };
  }, [instanceVersion, loaderType]);


  const activeProfile = profiles.find(x => x.profileId === profileId) ?? profiles[0];
  const downloadedIds = new Set(installed.instanceIds);
  // Offline only packs whose game is already downloaded can start, so the library shows just them.
  const shownInstances = online ? instances : instances.filter(x => downloadedIds.has(x.id));
  const selected = shownInstances.find(x => x.id === selectedId) ?? shownInstances[0];

  // Opening the launcher with an account counts the day for its streak, also past midnight.
  useEffect(() => {
    const id = activeProfile?.profileId;
    if (!id) return;
    markVisit(id);
    const timer = window.setInterval(() => markVisit(id), 10 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [activeProfile?.profileId]);
  const filteredInstances = shownInstances.filter(x => x.displayName.toLocaleLowerCase("ru-RU").includes(instanceQuery.toLocaleLowerCase("ru-RU")));
  const filteredStarters = starters.filter(card => card.name.toLocaleLowerCase("ru-RU").includes(instanceQuery.toLocaleLowerCase("ru-RU")));
  // Parallel mod installs keep navigation free but the game cannot start until they finish.
  const launchBlocked = contentBusy || pendingMods.length > 0;
  // The backdrop is the world itself: sharp on the play screen, the selected pack's scene behind the library.
  const worldImage = page === "instances" && selected ? sceneFor(selected.id) : seasonWorlds[season];

  useEffect(() => {
    if (!creating) return;
    function closeOnEscape(event: KeyboardEvent) {
      if (event.key === "Escape" && !createBusy) setCreating(false);
    }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [creating, createBusy]);

  // Delete in the library asks to remove the selected pack, as in a file manager.
  useEffect(() => {
    if (page !== "instances" || !selected || launchingId !== null || launchBlocked) return;
    const target = selected;
    function deleteOnKey(event: KeyboardEvent) {
      if (event.key !== "Delete" || event.defaultPrevented) return;
      if ((event.target as HTMLElement).closest?.("input, textarea, [contenteditable='true']") || document.querySelector("[aria-modal='true']")) return;
      setDeleting(target);
    }
    window.addEventListener("keydown", deleteOnKey);
    return () => window.removeEventListener("keydown", deleteOnKey);
  }, [page, selected, launchingId, launchBlocked]);

  async function loadVersions() {
    setVersionsLoading(true); setVersionsError("");
    try {
      const available = await launcherApi.versions();
      setVersions(available);
      setInstanceVersion(current => current || available.find(item => item.releaseType === "release")?.id || available[0]?.id || "");
      if (!available.length) setVersionsError("Каталог версий пуст. Попробуйте обновить его.");
    } catch (error) { setVersionsError(readError(error)); }
    finally { setVersionsLoading(false); }
  }
  function refreshInstalled() {
    return launcherApi.installedGames().then(setInstalled).catch(() => undefined);
  }
  /** Each loader list arrives on its own; a slow or failing one never holds back the others. */
  function loadLoaderGames() {
    return Promise.allSettled(modLoaders.map(loader => launcherApi.loaderGameVersions(loader)
      .then(games => setLoaderGames(current => ({ ...current, [loader]: games })))));
  }

  function openCreate(starter?: typeof starters[number]) {
    setInstanceName(starter?.name ?? "");
    setLoaderType(starter?.loader ?? "FABRIC");
    setCreateError(""); setCreating(true);
  }
  function notify(text: string, kind: Notice["kind"] = "success") { setNotice({ text, kind }); }
  function fail(error: unknown) { notify(readError(error), "error"); }
  function goTo(next: Page) {
    if (next === "catalog") { setCatalogTargetId(null); setCatalogQuery(null); setCatalogKind(null); }
    setPage(next);
  }
  function openMods(instance: Instance) {
    setSelectedId(instance.id); setCatalogTargetId(instance.id); setPage("catalog");
  }
  /** Everything a pack can do, on right click of its card or of the spotlight. */
  function instanceMenu(instance: Instance): MenuEntry[] {
    const busy = launchingId !== null || launchBlocked;
    const ready = instance.state === "READY";
    const modTools: MenuEntry[] = instance.loader.loaderType === "VANILLA" ? [] : [
      { label: "Моды", icon: "puzzle", disabled: launchingId !== null || contentBusy || !ready || !online, onSelect: () => openMods(instance) },
      { label: "FPS boost", icon: "bolt", disabled: launchingId !== null || contentBusy || !ready || !online || pendingMods.includes(`${instance.id}:fps-boost`), onSelect: () => setBoostDialog(instance) },
    ];
    return [
      { label: launchingId === instance.id ? "Запуск…" : "Играть", icon: "play", disabled: busy || !ready, onSelect: () => void launch(instance) },
      ...modTools,
      { label: "Папка сборки", icon: "folder", onSelect: () => void openFolder(() => launcherApi.openInstanceFolder(instance.id)) },
      { label: "Проверить файлы", icon: "wrench", disabled: busy || !ready || !online, onSelect: () => void repair({ instanceId: instance.id }, instance.displayName) },
      "separator",
      { label: "Удалить", icon: "trash", hint: "Del", danger: true, disabled: busy, onSelect: () => setDeleting(instance) },
    ];
  }
  function forgetInstance(instance: Instance) {
    setDeleting(null);
    setInstances(current => current.filter(item => item.id !== instance.id));
    setSelectedId(current => current === instance.id ? null : current);
    setCatalogTargetId(current => current === instance.id ? null : current);
    notify(`Сборка «${instance.displayName}» удалена`);
  }
  /** Only one account is signed in at a time; switching replaces it, as in Steam. */
  function signIn(profile: Profile) {
    setProfiles(current => current.some(x => x.profileId === profile.profileId) ? current : [...current, profile]);
    setProfileId(profile.profileId); setSwitcherOpen(false);
    try { localStorage.setItem(accountKey, profile.profileId); } catch { /* The choice lasts until restart. */ }
  }
  function openAccount() {
    if (activeProfile) setPage("account"); else setSwitcherOpen(true);
  }
  async function createInstance(event: FormEvent) {
    event.preventDefault();
    if (createBusy || (loaderType !== "VANILLA" && (loaderLoading || !loaderVersion))) return;
    setCreateBusy(true); setCreateError("");
    try {
      const instance = await launcherApi.createInstance(instanceName.trim(), `Pack-${crypto.randomUUID()}`, instanceVersion, loaderType, loaderType === "VANILLA" ? null : loaderVersion);
      setInstances(current => [...current, instance]); setSelectedId(instance.id);
      setInstanceName(""); setCreating(false); setPage("instances");
      notify(`Сборка «${instance.displayName}» создана`);
      if (boostOnCreate && loaderType !== "VANILLA") void fpsBoost(instance, boostOptions);
    } catch (error) { setCreateError(readError(error)); }
    finally { setCreateBusy(false); }
  }
  async function fpsBoost(instance: Instance, options: BoostOptions) {
    const key = `${instance.id}:fps-boost`;
    setPendingMods(current => [...current, key]);
    notify(`FPS boost для «${instance.displayName}»: ставим моды…`, "info");
    try {
      // The saved choice may name a core this loader lacks; the install gets what the tiles show.
      const catalog = await launcherApi.fpsBoostMods(instance.loader.loaderType).catch(() => null);
      const report = await launcherApi.installFpsBoost(instance.id, catalog ? effectiveBoostOptions(options, catalog) : options);
      mergeInstance(report.instance);
      const parts = [
        report.installed.length ? `поставлено: ${report.installed.join(", ")}` : "",
        report.alreadyPresent.length ? `уже было: ${report.alreadyPresent.length}` : "",
        report.unavailable.length ? `нет под эту версию: ${report.unavailable.join(", ")}` : "",
        // Each entry carries its own reason: the core, another mod or the loader.
        report.skipped.length ? `пропущено: ${report.skipped.join(", ")}` : "",
        report.failed.length ? `не удалось: ${report.failed.join("; ")}` : "",
      ].filter(Boolean);
      notify(`FPS boost для «${instance.displayName}» — ${parts.join("; ") || "готово"}`);
    } catch (error) { fail(error); }
    finally { setPendingMods(current => current.filter(item => item !== key)); }
  }
  async function runGame(id: string, title: string, profileId: string, start: () => Promise<ProcessExit>) {
    setLaunchingId(id); setLaunchTitle(title); setNotice(null); setCrash(null);
    try {
      const started = Date.now();
      const exit = await start();
      recordSession(profileId, title, Date.now() - started);
      notify(exit.success ? `${title}: игра завершена` : `${title}: код завершения ${exit.code ?? "неизвестен"}`, exit.success ? "info" : "error");
      if (!exit.success) setCrash({ title, exit });
    } catch (error) { fail(error); }
    finally { setLaunchingId(null); void refreshInstalled(); }
  }
  async function launch(instance: Instance) {
    if (!activeProfile) { setSwitcherOpen(true); return; }
    const profile = activeProfile.profileId;
    await runGame(instance.id, instance.displayName, profile, () => launcherApi.launchInstance(instance.id, profile));
  }
  async function launchVersion(version: string, loader: LoaderType) {
    if (!activeProfile) { setSwitcherOpen(true); return; }
    const profile = activeProfile.profileId;
    await runGame("quick", `${loader === "VANILLA" ? "Minecraft" : loaderLabel(loader)} ${version}`, profile, () => launcherApi.launchVersion(version, loader, profile));
  }
  async function repair(target: GameTarget, title: string) {
    if (!activeProfile) { setSwitcherOpen(true); return; }
    setLaunchingId("repair"); setLaunchTitle(`Проверка: ${title}`); setNotice(null);
    try {
      const report = await launcherApi.repairGame(target, activeProfile.profileId);
      const downloaded = report.downloadedBytes / (1024 * 1024);
      notify(`${title}: ${downloaded >= 0.05 ? `скачано заново ${downloaded.toLocaleString("ru-RU", { maximumFractionDigits: 1 })} МБ` : "всё в порядке"}`);
    } catch (error) { fail(error); }
    finally { setLaunchingId(null); void refreshInstalled(); }
  }
  async function openFolder(open: () => Promise<void>) {
    try { await open(); } catch (error) { fail(error); }
  }
  function applySettings(settings: GlobalSettings) {
    setMemoryMib(settings.memoryMib);
    setMemoryAuto(settings.memoryAuto ?? true);
    setWindowWidth(settings.gameWindow?.width ? String(settings.gameWindow.width) : "");
    setWindowHeight(settings.gameWindow?.height ? String(settings.gameWindow.height) : "");
    setFullscreen(settings.gameWindow?.fullscreen ?? false);
    setJvmArgs((settings.extraJvmArgs ?? []).join(" "));
  }
  async function saveLaunchOptions() {
    const width = windowWidth.trim() ? Number(windowWidth) : null;
    const height = windowHeight.trim() ? Number(windowHeight) : null;
    if ((width === null) !== (height === null)) { notify("Укажите и ширину, и высоту окна или оставьте оба поля пустыми", "error"); return; }
    setSettingsBusy(true);
    try {
      const settings = await launcherApi.setLaunchOptions({ memoryAuto, memoryMib, gameWindow: { width, height, fullscreen }, extraJvmArgs: jvmArgs.split(/\s+/).filter(Boolean) });
      applySettings(settings);
      notify("Настройки запуска сохранены");
    } catch (error) { fail(error); }
    finally { setSettingsBusy(false); }
  }
  function mergeInstance(instance: Instance) {
    // Parallel installs can answer out of order; keep the newest manifest in its original slot.
    setInstances(current => current.some(item => item.id === instance.id)
      ? current.map(item => item.id === instance.id && !(Date.parse(item.updatedAt) > Date.parse(instance.updatedAt)) ? instance : item)
      : [...current, instance]);
  }
  function windowAction(action: "minimize" | "maximize" | "close") {
    if (!inTauri()) return;
    const appWindow = getCurrentWindow();
    void (action === "minimize" ? appWindow.minimize() : action === "maximize" ? appWindow.toggleMaximize() : appWindow.close());
  }

  return <div className="app-frame" data-page={page} style={{ "--world": `url(${worldImage})` } as CSSProperties}>
    <SeasonalScene season={season} enabled={atmosphereEnabled} />
    <aside className="rail">
      <nav className="nav-list" aria-label="Основная навигация">
        {navigation.map((item, index) => <NavButton key={item.page} icon={item.icon} hotkey={index + 1} active={page === item.page} disabled={contentBusy || (!online && item.network)} offline={!online && item.network} onClick={() => goTo(item.page)}>{item.label}</NavButton>)}
      </nav>
      <button className={`rail-profile ${page === "account" ? "active" : ""}`} aria-label={activeProfile ? `Личный кабинет ${activeProfile.nickname}` : "Войти"} aria-current={page === "account" ? "page" : undefined} disabled={contentBusy} onClick={openAccount}><PlayerHead profile={activeProfile} size={40} /><span className="tip">{activeProfile?.nickname ?? "Войти"}</span></button>
    </aside>
    <div className="workspace">
      <div className="drag-region" data-tauri-drag-region />
      <div className="window-controls" data-tauri-drag-region><button aria-label="Свернуть" onClick={() => windowAction("minimize")}><Icon name="minimize" size={16} /></button><button aria-label="Развернуть" onClick={() => windowAction("maximize")}><Icon name="maximize" size={14} /></button><button aria-label="Закрыть" onClick={() => windowAction("close")}><Icon name="close" size={16} /></button></div>
      {!online && <div className="offline-badge" role="status"><Icon name="offline" size={15} />Офлайн</div>}
      {page === "play" && <QuickPlay versions={versions} loaderVersions={loaderGames} installed={installed.versions} offline={!online} loading={versionsLoading} error={versionsError} profile={activeProfile} launching={launchingId === "quick"} disabled={launchingId !== null || launchBlocked} onRetry={() => void loadVersions()} onProfile={openAccount} onLaunch={(version, loader) => void launchVersion(version, loader)} onOpenFolder={(version, loader) => void openFolder(() => launcherApi.openVersionFolder(version, loader))} onRepair={(version, loader) => void repair({ minecraftVersion: version, loaderType: loader }, `${loader === "VANILLA" ? "Minecraft" : loaderLabel(loader)} ${version}`)} onCreate={() => openCreate()} />}
      {page === "instances" && <div className="page-scroll">
        <section className="spotlight" onContextMenu={selected ? event => openMenu(event, instanceMenu(selected), selected.displayName) : undefined}>
          <h1>{selected?.displayName ?? (online ? "Новая сборка" : "Офлайн")}</h1>
          {selected && <InstanceChips instance={selected} downloaded={downloadedIds.has(selected.id)} />}
          <div className="hero-actions"><button className="play-button" disabled={launchingId !== null || launchBlocked || (!selected && !online)} onClick={() => selected ? void launch(selected) : openCreate()}><Icon name={selected ? "play" : "plus"} size={20} fill={Boolean(selected)} />{selected ? launchingId === selected.id ? "Запуск…" : "Играть" : "Создать сборку"}</button>{selected?.loader.loaderType !== "VANILLA" && selected && <button className="primary-button" disabled={launchingId !== null || contentBusy || selected.state !== "READY" || !online} onClick={() => openMods(selected)}><Icon name="puzzle" size={17} />Моды</button>}{selected && selected.loader.loaderType !== "VANILLA" && <button className={`primary-button ${selected.overrides?.performanceFlags ? "boost-on" : ""}`} disabled={launchingId !== null || contentBusy || selected.state !== "READY" || !online || pendingMods.includes(`${selected.id}:fps-boost`)} onClick={() => setBoostDialog(selected)} title="Моды на оптимизацию (Sodium/Embeddium, Lithium, FerriteCore, EntityCulling, ModernFix и другие) и флаги Java для плавных кадров"><Icon name="bolt" size={16} fill={Boolean(selected.overrides?.performanceFlags)} />{pendingMods.includes(`${selected.id}:fps-boost`) ? "Ставим FPS boost…" : "FPS boost"}</button>}{selected && <button className="tool-slot" onClick={() => void openFolder(() => launcherApi.openInstanceFolder(selected.id))}><Icon name="folder" size={19} /><span className="tip">Папка сборки</span></button>}{selected && <button className="tool-slot" disabled={launchingId !== null || launchBlocked || selected.state !== "READY" || !online} onClick={() => void repair({ instanceId: selected.id }, selected.displayName)}><Icon name="wrench" size={18} /><span className="tip">Проверить и починить файлы</span></button>}{selected && <button className="tool-slot danger-slot" disabled={launchingId !== null || launchBlocked} onClick={() => setDeleting(selected)}><Icon name="trash" size={18} /><span className="tip">Удалить сборку</span></button>}</div>
        </section>
        <section className="library" id="my-instances">
          <div className="library-toolbar"><div className="library-heading"><h2>{online ? "Мои сборки" : "Установленные сборки"}<span className="collection-count">{shownInstances.length || (online ? starters.length : 0)}</span></h2></div><div className="toolbar-actions"><label className="library-search" data-glass><Icon name="search" size={18} /><input value={instanceQuery} onChange={event => setInstanceQuery(event.target.value)} placeholder="Найти сборку…" aria-label="Поиск по сборкам" /></label><div className="view-toggle" data-glass aria-label="Вид списка"><button className={view === "grid" ? "active" : ""} aria-label="Плитки" aria-pressed={view === "grid"} onClick={() => setView("grid")}><Icon name="grid" size={18} /></button><button className={view === "list" ? "active" : ""} aria-label="Список" aria-pressed={view === "list"} onClick={() => setView("list")}><Icon name="list" size={19} /></button></div><button className="primary-button" disabled={!online} onClick={() => openCreate()}><Icon name="plus" size={18} />Создать сборку</button></div></div>
          <div className={`instance-grid ${view === "list" ? "list-view" : ""}`}>
            {shownInstances.length ? filteredInstances.map(instance => <CollectionCard key={instance.id} name={instance.displayName} image={sceneFor(instance.id)} chips={<InstanceChips instance={instance} downloaded={downloadedIds.has(instance.id)} />} selected={selected?.id === instance.id} onSelect={() => setSelectedId(instance.id)} action={launchingId === instance.id ? "Запуск…" : "Играть"} disabled={launchingId !== null || launchBlocked || instance.state !== "READY"} onAction={() => void launch(instance)} onMods={online && instance.loader.loaderType !== "VANILLA" ? () => openMods(instance) : undefined} onMenu={event => { setSelectedId(instance.id); openMenu(event, instanceMenu(instance), instance.displayName); }} />) : online && filteredStarters.map(card => <CollectionCard key={card.name} name={card.name} image={card.image} chips={<LoaderChips loader={card.loader} version={versions.find(version => version.releaseType === "release")?.id ?? "Minecraft"} />} action="Создать" starter onAction={() => openCreate(card)} onMenu={event => openMenu(event, [{ label: "Создать", icon: "plus", onSelect: () => openCreate(card) }], card.name)} />)}
          </div>
          {!shownInstances.length && !online
            ? <div className="empty-results"><Icon name="offline" size={25} /><strong>Нет установленных сборок</strong></div>
            : (shownInstances.length ? filteredInstances.length === 0 : filteredStarters.length === 0) && <div className="empty-results"><Icon name="search" size={25} /><strong>Сборки не найдены</strong></div>}
        </section>
      </div>}
      {page === "catalog" && <CurseForgeCatalog key={`${catalogTargetId ?? "browse"}:${catalogQuery ?? ""}:${catalogKind ?? ""}`} configured={curseforgeConfigured} instances={instances} versions={versions} targetId={catalogTargetId} initialQuery={catalogQuery} initialKind={catalogKind} gameRunning={launchingId !== null} pendingMods={pendingMods} onPendingChange={(key, active) => setPendingMods(current => active ? [...current, key] : current.filter(item => item !== key))} onCreate={() => openCreate()} onBack={() => setPage("instances")} onBusyChange={setContentBusy} onChanged={(instance, text) => { mergeInstance(instance); notify(text); }} onMessage={notify} onInstalled={(instance, modName) => {
        mergeInstance(instance);
        setSelectedId(instance.id); notify(modName ? `«${modName}» добавлен в «${instance.displayName}»` : `Сборка «${instance.displayName}» установлена`);
      }} />}
      {page === "generator" && <ModpackGenerator configured={aiConfigured} catalogConfigured={curseforgeConfigured} versions={versions} gameRunning={launchingId !== null} onBusyChange={setContentBusy} onOpen={() => setPage("instances")} onInstalled={instance => {
        setInstances(current => current.some(item => item.id === instance.id) ? current.map(item => item.id === instance.id ? instance : item) : [...current, instance]);
        setSelectedId(instance.id);
      }} />}
      {page === "account" && activeProfile && <AccountPage key={activeProfile.profileId} profile={activeProfile} onSwitch={() => setSwitcherOpen(true)} onProfile={profile => setProfiles(current => current.map(item => item.profileId === profile.profileId ? profile : item))} />}
      {page === "settings" && <div className="page-scroll settings-page">
        <div className="settings-grid">
          <section className="settings-card" data-glass><div className="settings-icon"><Icon name="layers" size={24} /></div><h2>Память для игры</h2>
            <div className="settings-switch-row"><span>Подбирать автоматически</span><button type="button" className="toggle-switch" role="switch" aria-label="Подбирать память автоматически" aria-checked={memoryAuto} onClick={() => setMemoryAuto(value => !value)}><span /></button></div>
            <div className="memory-value">{memoryAuto ? systemMemory.recommendedMib ? systemMemory.recommendedMib / 1024 : "…" : memoryMib / 1024} <span>ГБ{systemMemory.totalMib ? ` из ${Math.round(systemMemory.totalMib / 1024)}` : ""}</span></div>
            <MemoryBar value={memoryAuto ? systemMemory.recommendedMib ?? 0 : memoryMib} recommended={systemMemory.recommendedMib} onChange={memoryAuto ? undefined : setMemoryMib} />
            <button className="primary-button settings-save" disabled={settingsBusy} onClick={() => void saveLaunchOptions()}>{settingsBusy ? "Сохранение…" : "Сохранить"}</button></section>
          <section className="settings-card" data-glass><div className="settings-icon"><Icon name="monitor" size={24} /></div><h2>Окно игры</h2>
            <div className="window-size"><label>Ширина<input inputMode="numeric" value={windowWidth} onChange={event => setWindowWidth(event.target.value.replace(/\D/g, ""))} placeholder="1280" disabled={fullscreen} /></label><span aria-hidden="true">×</span><label>Высота<input inputMode="numeric" value={windowHeight} onChange={event => setWindowHeight(event.target.value.replace(/\D/g, ""))} placeholder="720" disabled={fullscreen} /></label></div>
            <div className="settings-switch-row"><span>Полноэкранный режим</span><button type="button" className="toggle-switch" role="switch" aria-label="Полноэкранный режим" aria-checked={fullscreen} onClick={() => setFullscreen(value => !value)}><span /></button></div>
            <details className="advanced-options"><summary>Аргументы Java</summary><input aria-label="Аргументы Java" value={jvmArgs} onChange={event => setJvmArgs(event.target.value)} placeholder="-XX:+UseG1GC" spellCheck={false} /></details>
            <button className="primary-button settings-save" disabled={settingsBusy} onClick={() => void saveLaunchOptions()}>{settingsBusy ? "Сохранение…" : "Сохранить"}</button></section>
          <section className="settings-card atmosphere-settings" data-glass><div className="settings-icon"><Icon name="palette" size={24} /></div><div><h2>Сезонная атмосфера</h2></div><button type="button" className="toggle-switch" role="switch" aria-label="Сезонная атмосфера" aria-checked={atmosphereEnabled} onClick={toggleAtmosphere}><span /></button></section>
        </div>
      </div>}
      {launchingId && <LaunchProgressBar title={launchTitle} onError={text => notify(text, "error")} />}
      {notice && <div className="toast" key={notice.text} data-kind={notice.kind} role={notice.kind === "error" ? "alert" : "status"}><span className="toast-icon" aria-hidden="true"><img src={noticeIcons[notice.kind]} alt="" /></span><span className="toast-text">{notice.text}</span><button aria-label="Закрыть сообщение" onClick={() => setNotice(null)}><Icon name="close" size={14} /></button></div>}
    </div>
    {boostDialog && <BoostDialog instance={boostDialog} onClose={() => setBoostDialog(null)} onConfirm={options => { const target = boostDialog; setBoostDialog(null); setBoostOptions(options); void fpsBoost(target, options); }} />}
    {(switcherOpen || (!booting && inTauri() && !profiles.length)) && <AccountSwitcher profiles={profiles} activeId={activeProfile?.profileId} onPick={signIn} onCreated={profile => { signIn(profile); notify(`Добро пожаловать, ${profile.nickname}`); }} onClose={activeProfile ? () => setSwitcherOpen(false) : undefined} />}
    {crash && <CrashDialog title={crash.title} exit={crash.exit} onClose={() => setCrash(null)} />}
    {deleting && <DeleteDialog instance={deleting} onClose={() => setDeleting(null)} onDeleted={forgetInstance} />}
    {creating && <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget && !createBusy) setCreating(false); }}><div className="create-modal" data-glass role="dialog" aria-modal="true" aria-labelledby="create-title"><div className="modal-head"><div><h2 id="create-title">Создать сборку</h2></div><button className="icon-button" aria-label="Закрыть" disabled={createBusy} onClick={() => setCreating(false)}><Icon name="close" size={22} /></button></div><form onSubmit={createInstance} className="create-form"><label htmlFor="instance-name">Название сборки<input id="instance-name" value={instanceName} disabled={createBusy} onChange={event => setInstanceName(event.target.value)} placeholder="Мой мир с модами" required autoFocus /></label><Hotbar label="Тип сборки" value={loaderType} disabled={createBusy} onChange={setLoaderType} slots={loaderSlots(["FABRIC", "FORGE", "NEO_FORGE", "QUILT", "VANILLA"], loaderLabel)} /><div className="form-row"><VaultPicker label="Версия Minecraft" layers={versionLayers(versions)} value={instanceVersion} disabled={createBusy || versionsLoading} placeholder={versionsLoading ? "Загружаем…" : "Выбрать"} onChange={setInstanceVersion} />{loaderType !== "VANILLA" && <VaultPicker label={loaderLabel(loaderType)} title={`Версия ${loaderLabel(loaderType)}`} value={loaderVersion} disabled={createBusy || loaderLoading || !loaderVersions.length} placeholder={loaderLoading ? "Подбираем…" : "Недоступен"} onChange={setLoaderVersion} layers={[{ key: "stable", label: "Стабильные", items: loaderVersions.filter(item => item.stable).map(item => ({ value: item.version, label: item.version })) }, { key: "unstable", label: "Тестовые", deep: true, items: loaderVersions.filter(item => !item.stable).map(item => ({ value: item.version, label: item.version })) }].filter(layer => layer.items.length)} />}</div>{loaderType !== "VANILLA" && !loaderLoading && !loaderVersion && <p className="settings-footnote">{loaderLabel(loaderType)} недоступен для этой версии</p>}{(createError || versionsError) && <div className="curseforge-error" role="alert">{createError || versionsError}</div>}{loaderType !== "VANILLA" && <ChoiceTile checked={boostOnCreate} disabled={createBusy} onToggle={() => setBoostOnCreate(value => !value)} title="Сразу включить FPS boost" />}{loaderType !== "VANILLA" && boostOnCreate && <details className="boost-settings"><summary>Ядро рендера и дополнительные моды</summary><BoostOptionsPanel loader={loaderType} options={boostOptions} disabled={createBusy} onChange={next => { setBoostOptions(next); saveBoostOptions(next); }} /></details>}<div className="modal-actions"><button type="button" className="secondary-button" disabled={createBusy} onClick={() => setCreating(false)}>Отмена</button><button type="submit" className="primary-button" disabled={createBusy || versionsLoading || !instanceVersion || !instanceName.trim() || (loaderType !== "VANILLA" && (loaderLoading || !loaderVersion))}><Icon name="plus" size={19} />{createBusy ? "Создаём…" : "Создать сборку"}</button></div></form></div></div>}
  </div>;
}

function NavButton({ icon, hotkey, active, disabled, offline, onClick, children }: { icon: IconName; hotkey: number; active: boolean; disabled?: boolean; offline?: boolean; onClick: () => void; children: string }) {
  return <button className={`nav-item ${active ? "active" : ""}`} aria-current={active ? "page" : undefined} aria-keyshortcuts={String(hotkey)} disabled={disabled} data-offline={offline || undefined} onClick={onClick}><span className="slot-key" aria-hidden="true">{hotkey}</span><Icon name={icon} size={21} /><span className="tip">{children}</span></button>;
}
/** Loader and version as small item chips instead of a line of text. */
function LoaderChips({ loader, version }: { loader: LoaderType; version: string }) {
  return <div className="chips"><span className="chip"><BlockIcon kind={loader} size={15} />{loaderLabel(loader)}</span><span className="chip mono">{version}</span></div>;
}
/** `downloaded` is false for a pack whose game files arrive on its first launch. */
function InstanceChips({ instance, downloaded = true }: { instance: Instance; downloaded?: boolean }) {
  const modded = instance.loader.loaderType !== "VANILLA";
  return <div className="chips">
    <span className="chip"><BlockIcon kind={instance.loader.loaderType} size={15} />{loaderLabel(instance.loader.loaderType)}</span>
    <span className="chip mono">{instance.minecraftVersion}</span>
    {instance.state !== "READY" && <span className={`chip ${instance.state === "INSTALLING" ? "busy" : "warn"}`}>{stateLabel(instance.state)}</span>}
    {instance.state === "READY" && !downloaded && <span className="chip pending" title="Скачается при первом запуске"><Icon name="download" size={13} /><span className="sr-only">Не скачана</span></span>}
    {modded && <span className="chip mono" title="Модов в сборке"><Icon name="puzzle" size={13} /><span className="sr-only">Модов: </span>{instance.managedMods.length}</span>}
    {instance.overrides?.performanceFlags && <span className="chip boost" title="FPS boost включён"><Icon name="bolt" size={13} fill /><span className="sr-only">FPS boost</span></span>}
  </div>;
}
/** A pack as a framed scene; clicking anywhere selects it, the play button appears on hover or selection. */
function CollectionCard({ name, image, chips, selected = false, starter = false, action, disabled, onSelect, onAction, onMods, onMenu }: {
  name: string; image: string; chips: ReactNode;
  selected?: boolean; starter?: boolean; action: string; disabled?: boolean; onSelect?: () => void; onAction: () => void; onMods?: () => void; onMenu?: (event: MouseEvent<HTMLElement>) => void;
}) {
  function act(event: MouseEvent<HTMLButtonElement>) { event.stopPropagation(); onAction(); }
  return <article className={`instance-card ${selected ? "selected" : ""} ${starter ? "starter-card" : ""}`} onContextMenu={onMenu}>
    <img className="card-art" src={image} alt="" loading="lazy" />
    {onMods && <button className="card-mods" disabled={disabled} onClick={onMods}><Icon name="puzzle" size={14} /><span className="tip">Добавить моды</span></button>}
    <div className="card-body">
      <div className="card-info">
        <h3 title={name}>{onSelect ? <button className="card-select" aria-pressed={selected} onClick={onSelect}>{name}</button> : name}</h3>
        {chips}
      </div>
      <button className="card-launch" disabled={disabled} onClick={act}><Icon name={starter ? "plus" : "play"} size={16} fill={!starter} /><span className="tip">{action}</span></button>
    </div>
  </article>;
}
function loaderLabel(loader: LoaderType) { return loaderName(loader); }
function stateLabel(state: Instance["state"]) { return state === "READY" ? "Готова" : state === "INSTALLING" ? "Установка" : "Требует проверки"; }
