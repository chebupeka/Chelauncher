import { type CSSProperties, lazy, Suspense, useEffect, useState } from "react";
import { inTauri, launcherApi, loaderName, type BoostOptions, type ContentKind, type Instance } from "./api";
import { NoticeToast, useNotifications } from "./Notifications";
import { NavigationRail, WindowControls, useAtmosphere, type Page } from "./LauncherChrome";
import { useGameLauncher } from "./useGameLauncher";
import { useLibraryState } from "./useLibraryState";
import { BoostDialog, boostCatalog, readBoostOptions } from "./FpsBoost";
import { useGameWindow } from "./useGameWindow";
import { useAppearance } from "./prism/appearance";
import { LaunchScene, PrismSky } from "./prism/LaunchScene";
import { useStartupUpdate } from "./Updates";
import { useCards } from "./Personalize";
import { pinnedOrder } from "./personalization";
import { useLaunchMeter, LaunchButton } from "./LaunchMeter";
import { CrashDialog } from "./LaunchFeedback";
import { SettingsPage, useLaunchSettings } from "./SettingsPage";
import { effectiveBoostOptions } from "./boostRules";
import { QuickPlay } from "./QuickPlay";
import { AccountPage, AccountSwitcher } from "./Account";
import { CreateInstance } from "./CreateInstance";
import { SeasonalScene } from "./SeasonalScene";
import { type MenuEntry } from "./ContextMenu";
import type { LabTarget } from "./PerformanceLab";
import { Cover, useCovers } from "./Cover";
import { useFriends } from "./together/useFriends";
import { FriendToast, Friends } from "./together/Friends";
import { Together, TogetherShortcut, useTogether } from "./Together";
import { PackExchange } from "./PackExchange";
import { DeleteDialog } from "./DeleteDialog";
import { useOnline } from "./connection";
import { Library, useLibraryFilters, sceneFor, seasonWorlds, type Starter } from "./Library";

// These screens have their own data and UI. Opening the library never needs them.
const CurseForgeCatalog = lazy(() => import("./CurseForge").then((m) => ({ default: m.CurseForgeCatalog })));
const ModpackGenerator = lazy(() => import("./ModpackGenerator").then((m) => ({ default: m.ModpackGenerator })));
const PerformanceLab = lazy(() => import("./PerformanceLab").then((m) => ({ default: m.PerformanceLab })));

export function App() {
  const [page, setPage] = useState<Page>("play");
  const { prism } = useAppearance();
  const [libraryOpen, setLibraryOpen] = useState(false);
  const online = useOnline();
  const notices = useNotifications();
  const { notify, fail } = notices;
  const launchSettings = useLaunchSettings(notify, fail);
  const { vanillaMode, settingsBusy, saveVanilla } = launchSettings;
  const {
    booting,
    activeProfile,
    profiles,
    setProfiles,
    switcherOpen,
    setSwitcherOpen,
    signIn,
    instances,
    setInstances,
    mergeInstance,
    selected,
    setSelectedId,
    installed,
    downloadedIds,
    shownInstances,
    refreshInstalled,
    versions,
    versionsLoading,
    versionsError,
    loadVersions,
    loaderGames,
    curseforgeConfigured,
    aiConfigured,
  } = useLibraryState(online, launchSettings, fail);
  const { launchingId, runningId, launchTitle, crash, setCrash, launch, launchVersion, repair, openFolder } =
    useGameLauncher(activeProfile, () => setSwitcherOpen(true), refreshInstalled, launchSettings, notices);
  useStartupUpdate(!booting && online, notify);
  const { season, atmosphereEnabled, toggleAtmosphere } = useAtmosphere();
  const resting = useGameWindow(!!runningId && launchingId !== "repair");
  const covers = useCovers(instances, resting);
  const together = useTogether();
  const [cover, setCover] = useState<Instance>();
  const [catalogTargetId, setCatalogTargetId] = useState<string | null>(null);
  const [catalogQuery, setCatalogQuery] = useState<string | null>(null);
  const [catalogKind, setCatalogKind] = useState<ContentKind | null>(null);
  const [lab, setLab] = useState<LabTarget>();
  const [exchange, setExchange] = useState<{ pack?: Instance }>();
  const [createRequest, setCreateRequest] = useState<{ starter?: Starter }>();
  const openCreate = (starter?: Starter) => setCreateRequest({ starter });
  const [boostOptions, setBoostOptions] = useState<BoostOptions>(readBoostOptions);
  const [boostDialog, setBoostDialog] = useState<Instance | null>(null);
  const [deleting, setDeleting] = useState<Instance | null>(null);
  const [generatorVisited, setGeneratorVisited] = useState(false);
  const [pendingMods, setPendingMods] = useState<string[]>([]);
  const libraryFilters = useLibraryFilters();
  const cards = useCards(activeProfile?.profileId);
  const sorted = pinnedOrder(shownInstances, cards.pins);
  const meter = useLaunchMeter(launchingId, launchTitle, cards.playedNow, (text) => notify(text, "error"));
  const flight = prism && meter.inFlight;
  const switching = switcherOpen || (!booting && inTauri() && !profiles.length);
  const signin = switching && !profiles.length;
  const showLibrary = page === "play" && (!prism || libraryOpen);
  const friends = useFriends(
    activeProfile?.profileId,
    together.server,
    meter.running ? runningId : null,
    together.owner,
  );
  const openFriends = () => {
    if (activeProfile) friends.show(true);
    else setSwitcherOpen(true);
  };
  // A disconnected catalog retains access to the local mod library.
  useEffect(() => {
    if (!online && page === "generator") setPage("play");
  }, [online, page]);
  const targetId = selected?.id ?? "quick";
  const writing = (id: string) => runningId === id || pendingMods.some((key) => key.startsWith(id + ":"));
  const targetBusy = writing(targetId);
  const worldImage =
    page === "play" && selected ? covers.values[selected.id] || sceneFor(selected.id)
      : seasonWorlds[atmosphereEnabled ? season : "summer"];
  function pendingChange(key: string, active: boolean) {
    setPendingMods((current) =>
      active ? (current.includes(key) ? current : [...current, key]) : current.filter((item) => item !== key),
    );
  }

  // Delete in the library asks to remove the selected pack, as in a file manager.
  useEffect(() => {
    if (!showLibrary || !selected || targetBusy) return;
    const target = selected;
    function deleteOnKey(event: KeyboardEvent) {
      if (event.key !== "Delete" || event.defaultPrevented) return;
      if (
        (event.target as HTMLElement).closest?.("input, textarea, [contenteditable='true']") ||
        document.querySelector("[aria-modal='true']")
      )
        return;
      setDeleting(target);
    }
    window.addEventListener("keydown", deleteOnKey);
    return () => window.removeEventListener("keydown", deleteOnKey);
  }, [showLibrary, selected, targetBusy]);

  useEffect(() => {
    if (!prism || !libraryOpen || page !== "play") return;
    function close(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented &&
        !document.querySelector("dialog[open], [aria-modal=true], [role=menu], [aria-expanded=true]")) {
        setLibraryOpen(false);
      }
    }
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [page, prism, libraryOpen]);

  function goTo(next: Page) {
    setLibraryOpen(false);
    if (next !== page) notices.setNotice((current) => (current?.kind === "success" ? null : current));
    if (next === "generator") setGeneratorVisited(true);
    if (next === "catalog") {
      setCatalogTargetId(null);
      setCatalogQuery(null);
      setCatalogKind(null);
    }
    setPage(next);
  }
  function openMods(instance: Instance) {
    setCatalogQuery(null);
    setCatalogKind(null);
    setSelectedId(instance.id);
    setCatalogTargetId(instance.id);
    setPage("catalog");
  }
  /** The same actions are available from the pack context menu. */
  function instanceMenu(instance: Instance): MenuEntry[] {
    const busy = writing(instance.id);
    const ready = instance.state === "READY";
    const modTools: MenuEntry[] =
      instance.loader.loaderType === "VANILLA"
        ? []
        : [
            { label: "Моды", icon: "puzzle", disabled: !ready, onSelect: () => openMods(instance) },
            {
              label: "FPS boost",
              icon: "bolt",
              disabled: busy || !ready || !online,
              onSelect: () => setBoostDialog(instance),
            },
          ];
    return [
      {
        label: launchingId === instance.id ? "Запуск…" : "Играть",
        icon: "play",
        disabled: launchingId !== null || busy || !ready,
        onSelect: () => void launch(instance),
      },
      { label: "Играть с друзьями", icon: "user", disabled: !ready, onSelect: () => together.open(instance) },
      "separator",
      ...modTools,
      {
        label: "Производительность",
        icon: "monitor",
        disabled: busy || !ready,
        onSelect: () =>
          setLab({ id: instance.id, version: instance.minecraftVersion, loader: instance.loader.loaderType }),
      },
      "separator",
      {
        label: cards.pins.includes(instance.id) ? "Открепить" : "Закрепить",
        icon: "pin",
        onSelect: () => cards.pin(instance.id),
      },
      { label: "Обложка сборки", icon: "palette", disabled: busy, onSelect: () => setCover(instance) },
      {
        label: "Экспорт .mrpack",
        icon: "download",
        disabled: busy || !ready,
        onSelect: () => setExchange({ pack: instance }),
      },
      {
        label: "Папка сборки",
        icon: "folder",
        onSelect: () => void openFolder(() => launcherApi.openInstanceFolder(instance.id)),
      },
      {
        label: "Проверить файлы",
        icon: "wrench",
        disabled: launchingId !== null || busy || !ready || !online,
        onSelect: () => void repair({ instanceId: instance.id }, instance.displayName),
      },
      "separator",
      {
        label: "Удалить",
        icon: "trash",
        hint: "Del",
        danger: true,
        disabled: busy,
        onSelect: () => setDeleting(instance),
      },
    ];
  }
  function forgetInstance(instance: Instance) {
    setDeleting(null);
    setInstances((current) => current.filter((item) => item.id !== instance.id));
    setSelectedId((current) => (current === instance.id ? null : current));
    setCatalogTargetId((current) => (current === instance.id ? null : current));
    notify(`Сборка «${instance.displayName}» удалена`);
  }
  function openAccount() {
    if (activeProfile) setPage("account");
    else setSwitcherOpen(true);
  }
  async function fpsBoost(instance: Instance, options: BoostOptions) {
    const key = `${instance.id}:fps-boost`;
    if (writing(instance.id)) return;
    pendingChange(key, true);
    notify("Устанавливаем FPS boost…", "info");
    try {
      // The saved choice may name a core this loader lacks; the install gets what the tiles show.
      const catalog = await boostCatalog(instance.loader.loaderType);
      const report = await launcherApi.installFpsBoost(
        instance.id,
        effectiveBoostOptions(options, catalog, instance.loader.loaderType, instance.minecraftVersion),
      );
      mergeInstance(report.instance);
      const skipped = report.skipped.length + report.unavailable.length;
      const failed = !report.engine || report.failed.length > 0;
      const details = [
        instance.displayName,
        report.engine || "Основной мод не установлен",
        report.installed.length ? `Установлены · ${report.installed.join(", ")}` : "",
        report.alreadyPresent.length ? `Уже в сборке · ${report.alreadyPresent.join(", ")}` : "",
        report.unavailable.length ? `Нет для этой версии · ${report.unavailable.join(", ")}` : "",
        report.skipped.length ? `Пропущены · ${report.skipped.join(", ")}` : "",
        report.failed.length ? `Ошибки · ${report.failed.join("\n")}` : "",
      ].filter(Boolean);
      notify(
        failed
          ? "Не все моды для FPS boost установились"
          : `FPS boost · установлено ${report.installed.length}${skipped ? ", пропущено " + skipped : ""}`,
        failed ? "error" : skipped ? "info" : "success",
        details.join("\n"),
      );
    } catch (error) {
      fail(error);
    } finally {
      pendingChange(key, false);
    }
  }
  return (
    <div
      className="app-frame"
      data-page={page}
      data-library={showLibrary || undefined}
      data-flight={flight || undefined}
      data-switching={switching || undefined}
      inert={prism && switching}
      data-resting={resting || undefined}
      style={{ "--world": resting || prism ? "none" : `url(${worldImage})` } as CSSProperties}
    >
      {prism
        ? (!resting || flight) && (
            <PrismSky flight={flight} meter={meter} signin={signin}
              idle={signin || (page === "play" && !libraryOpen && !switching)} />
          )
        : <SeasonalScene season={season} enabled={atmosphereEnabled} releaseWhileHidden />}
      {flight && <LaunchScene meter={meter} />}
      <NavigationRail
        page={page}
        generatorEnabled={aiConfigured && curseforgeConfigured}
        online={online}
        goTo={goTo}
        openAccount={openAccount}
        openFriends={openFriends}
        libraryOpen={showLibrary}
        toggleLibrary={() => {
          setPage("play");
          setLibraryOpen(!showLibrary);
        }}
        invited={!!friends.pending}
        activeProfile={activeProfile}
      />
      <div className="workspace">
        <TogetherShortcut control={together} instances={instances} />
        <WindowControls online={online} />
        {page === "play" && !resting && (
          <div className="quick-page">
            {showLibrary && <Library
              online={online}
              shownInstances={sorted}
              cards={cards}
              versions={versions}
              selected={selected}
              downloadedIds={downloadedIds}
              filters={libraryFilters}
              covers={covers.values}
              openImport={() => setExchange({})}
              openCreate={openCreate}
              openMods={openMods}
              setSelectedId={setSelectedId}
              writing={writing}
              launchingId={launchingId}
              settingsBusy={settingsBusy}
              launch={launch}
              instanceMenu={instanceMenu}
            />}
            <QuickPlay
              versions={versions}
              loaderVersions={loaderGames}
              installed={installed.versions}
              offline={!online}
              loading={versionsLoading}
              error={versionsError}
              profile={activeProfile}
              meter={meter}
              vanillaMode={vanillaMode}
              onVanillaMode={(mode) => void saveVanilla(mode)}
              disabled={settingsBusy || launchingId !== null || targetBusy}
              pack={selected}
              packs={sorted}
              packBusy={targetBusy}
              boostActive={pendingMods.includes(targetId + ":fps-boost")}
              onChoosePack={setSelectedId}
              onRetry={() => void loadVersions()}
              onProfile={openAccount}
              onLaunch={(version, loader) => (selected ? void launch(selected) : void launchVersion(version, loader))}
              onOpenFolder={(version, loader) =>
                void openFolder(() =>
                  selected
                    ? launcherApi.openInstanceFolder(selected.id)
                    : launcherApi.openVersionFolder(version, loader),
                )
              }
              onRepair={(version, loader) =>
                selected
                  ? void repair({ instanceId: selected.id }, selected.displayName)
                  : void repair({ minecraftVersion: version, loaderType: loader }, loaderName(loader) + " " + version)
              }
              onPerformance={(version, loader) => setLab({ id: selected?.id, version, loader })}
              onMods={() => selected && openMods(selected)}
              onBoost={() => selected && setBoostDialog(selected)}
            />
          </div>
        )}
        <Suspense fallback={null}>
          {page === "catalog" && (
            <CurseForgeCatalog
              key={`${catalogTargetId ?? "browse"}:${catalogQuery ?? ""}:${catalogKind ?? ""}`}
              configured={curseforgeConfigured}
              offline={!online}
              instances={instances}
              versions={versions}
              targetId={catalogTargetId}
              initialQuery={catalogQuery}
              initialKind={catalogKind}
              runningId={runningId}
              pendingMods={pendingMods}
              onPendingChange={pendingChange}
              onCreate={() => openCreate()}
              onBack={() => setPage("play")}
              onChanged={(instance, text) => {
                mergeInstance(instance);
                notify(text);
              }}
              onMessage={notify}
              onInstalled={(instance, modName) => {
                mergeInstance(instance);
                if (!modName) {
                  setSelectedId((current) => current ?? instance.id);
                  notify(`Сборка «${instance.displayName}» установлена`);
                }
              }}
            />
          )}
          {generatorVisited && (
            <div className="generator-host" hidden={page !== "generator"}>
              <ModpackGenerator
                configured={aiConfigured}
                catalogConfigured={curseforgeConfigured}
                versions={versions}
                instances={instances}
                pendingMods={pendingMods}
                runningId={runningId}
                onPendingChange={pendingChange}
                onOpen={(id) => {
                  setSelectedId(id);
                  setPage("play");
                }}
                onInstalled={mergeInstance}
                onMessage={notify}
              />
            </div>
          )}
        </Suspense>
        {page === "account" && activeProfile && (
          <AccountPage
            key={activeProfile.profileId}
            profile={activeProfile}
            onSwitch={() => setSwitcherOpen(true)}
            onProfile={(profile) =>
              setProfiles((current) => current.map((item) => (item.profileId === profile.profileId ? profile : item)))
            }
          />
        )}
        {page === "settings" && (
          <SettingsPage
            packs={instances}
            selected={selected?.id}
            values={launchSettings}
            atmosphereEnabled={atmosphereEnabled}
            toggleAtmosphere={toggleAtmosphere}
          />
        )}
        {page !== "play" && launchingId && !meter.running && (
          <div className="floating-launch">
            <LaunchButton meter={meter} />
          </div>
        )}
        <NoticeToast {...notices} />
        {!resting && <FriendToast connections={friends} />}
      </div>
      {boostDialog && (
        <BoostDialog
          instance={boostDialog}
          onClose={() => setBoostDialog(null)}
          onConfirm={(options) => {
            const target = boostDialog;
            setBoostDialog(null);
            setBoostOptions(options);
            void fpsBoost(target, options);
          }}
        />
      )}
      {switching && (
        <AccountSwitcher
          online={online}
          profiles={profiles}
          activeId={activeProfile?.profileId}
          onPick={signIn}
          onCreated={signIn}
          onClose={activeProfile ? () => setSwitcherOpen(false) : undefined}
        />
      )}
      {together.dialog && (
        <Together
          control={together}
          key={together.revision}
          friends={openFriends}
          invited={!!friends.pending}
          pack={together.dialog}
          onInstalled={mergeInstance}
          profile={activeProfile}
          launching={launchingId !== null}
          play={(pack, sessionId) => {
            together.close();
            void launch(pack, sessionId);
          }}
          pickProfile={() => {
            together.close();
            setSwitcherOpen(true);
          }}
        />
      )}
      {friends.open && activeProfile && (
        <Friends
          profile={activeProfile}
          connections={friends}
          packs={instances}
          room={together.server}
          enter={together.open}
          create={() => {
            together.close();
            openCreate();
          }}
        />
      )}
      {cover && (
        <Cover
          pack={cover}
          current={covers.values[cover.id]}
          close={() => setCover(undefined)}
          saved={(data) => covers.update(cover.id, data)}
        />
      )}
      {lab && (
        <Suspense fallback={null}>
          <PerformanceLab
            game={lab}
            pack={instances.find((i) => i.id === lab.id)}
            changed={mergeInstance}
            mode={vanillaMode}
            profile={activeProfile}
            close={() => setLab(undefined)}
          />
        </Suspense>
      )}
      {exchange && (
        <PackExchange
          pack={exchange.pack}
          offline={!online}
          close={() => setExchange(undefined)}
          installed={(instance) => {
            mergeInstance(instance);
            setSelectedId(instance.id);
            libraryFilters.setInstanceQuery("");
            notify("Импортирована сборка «" + instance.displayName + "»");
          }}
        />
      )}
      {crash && (
        <CrashDialog
          title={crash.title}
          exit={crash.exit}
          retry={crash.retry}
          onClose={() => setCrash(null)}
          pack={instances.find((i) => i.id === crash.id && i.loader.loaderType !== "VANILLA")}
          openMods={(instance, query) => {
            setCrash(null);
            openMods(instance);
            if (query && online) setCatalogQuery(query);
          }}
          onDisabled={(instance) => {
            mergeInstance(instance);
            setCrash(null);
            notify("Мод отключён. Проверьте запуск до открытия сохранённых миров.", "info");
          }}
        />
      )}
      {deleting && <DeleteDialog instance={deleting} onClose={() => setDeleting(null)} onDeleted={forgetInstance} />}
      <CreateInstance
        request={createRequest}
        versions={versions}
        versionsLoading={versionsLoading}
        versionsError={versionsError}
        boostOptions={boostOptions}
        setBoostOptions={setBoostOptions}
        close={() => setCreateRequest(undefined)}
        created={(pack, boost) => {
          mergeInstance(pack);
          setSelectedId(pack.id);
          setCreateRequest(undefined);
          setPage("play");
          notify("Сборка «" + pack.displayName + "» создана");
          if (boost) void fpsBoost(pack, boost);
        }}
      />
    </div>
  );
}
