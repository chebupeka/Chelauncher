import { useEffect, useState, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  inTauri,
  launcherApi,
  readError,
  type InstalledGames,
  type LoaderType,
  type MinecraftVersion,
  type Profile,
  type Instance,
} from "./api";
import type { useLaunchSettings } from "./SettingsPage";
import type { LoaderVersionLists } from "./QuickPlay";
import { markVisit } from "./activity";
import { checkingStartup } from "./connection";
const accountKey = "chelauncher.account";
const modLoaders: LoaderType[] = ["FABRIC", "FORGE", "NEO_FORGE", "QUILT"];
// Rust stores UTC timestamps at sub-millisecond precision. Date.parse alone drops that part.
function olderManifest(incoming: string, current: string) {
  const delta = Date.parse(incoming) - Date.parse(current);
  const fraction = (value: string) => (value.match(/\.(\d+)/)?.[1] ?? "").padEnd(9, "0");
  return delta < 0 || (delta === 0 && fraction(incoming) < fraction(current));
}

export function useLibraryState(
  online: boolean,
  { applySettings, setSystemMemory }: ReturnType<typeof useLaunchSettings>,
  fail: (reason: unknown) => void,
) {
  const [booting, setBooting] = useState(() => inTauri());
  const startupOk = useRef(false);
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [profileId, setProfileId] = useState<string | null>(null);
  const [switcherOpen, setSwitcherOpen] = useState(false);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [loaderGames, setLoaderGames] = useState<LoaderVersionLists>({});
  const [versionsLoading, setVersionsLoading] = useState(true);
  const [versionsError, setVersionsError] = useState("");
  const [curseforgeConfigured, setCurseforgeConfigured] = useState(false);
  const [aiConfigured, setAiConfigured] = useState(false);
  const wasOnline = useRef(online);
  const started = useRef(false);
  const versionsRun = useRef(0);
  const installedRun = useRef(0);
  const [installed, setInstalled] = useState<InstalledGames>({ versions: [], instanceIds: [] });
  useEffect(() => {
    if (wasOnline.current === online) return;
    wasOnline.current = online;
    if (!inTauri()) return;
    void refreshInstalled();
    if (!online) return;
    // Lists that failed while the internet was gone load again as soon as it is back.
    if (versionsError) void loadVersions();
    if (modLoaders.some((loader) => !loaderGames[loader]?.length)) void loadLoaderGames();
  }, [online]);
  useEffect(() => {
    if (booting || !inTauri()) return;
    // Hidden WebView windows can pause animation frames; reveal after React commits.
    void invoke("finish_startup", { success: startupOk.current }).catch(fail);
  }, [booting]);

  useEffect(() => {
    if (!inTauri() || started.current) return;
    started.current = true;
    // The local library is usable before any provider answers.
    if (!checkingStartup()) {
      void loadVersions();
      void loadLoaderGames();
    }
    Promise.allSettled([launcherApi.profiles(), launcherApi.instances(), launcherApi.settings()]).then(([p, i, s]) => {
      if (p.status === "fulfilled") {
        setProfiles(p.value);
        let remembered: string | null = null;
        try {
          remembered = localStorage.getItem(accountKey);
        } catch {
          /* Falls back to the first account. */
        }
        setProfileId(
          p.value.find((profile) => profile.profileId === remembered)?.profileId ?? p.value[0]?.profileId ?? null,
        );
      }
      if (i.status === "fulfilled") {
        setInstances(i.value);
        try {
          setSelectedId(localStorage.getItem("chelauncher.selectedPack"));
        } catch {
          /* Quick play */
        }
      }
      if (s.status === "fulfilled") applySettings(s.value);
      const failed = [p, i, s].find((x) => x.status === "rejected");
      startupOk.current = !failed;
      if (failed?.status === "rejected") fail(failed.reason);
      setBooting(false);
    });
    // RAM is detected in the background right after start; ask again shortly if it is not ready.
    const readMemory = (attempt: number) =>
      launcherApi
        .systemMemory()
        .then((memory) => {
          setSystemMemory(memory);
          if (memory.totalMib === null && attempt < 10) window.setTimeout(() => void readMemory(attempt + 1), 1500);
        })
        .catch(() => undefined);
    void readMemory(0);
    void refreshInstalled();
    launcherApi.curseforgeConfigured().then(setCurseforgeConfigured).catch(fail);
    launcherApi.aiConfigured().then(setAiConfigured).catch(fail);
  }, []);

  const activeProfile = profiles.find((x) => x.profileId === profileId) ?? profiles[0];
  const downloadedIds = new Set(installed.instanceIds);
  // Offline only packs whose game is already downloaded can start, so the library shows just them.
  const shownInstances = online ? instances : instances.filter((x) => downloadedIds.has(x.id));
  const selected = shownInstances.find((x) => x.id === selectedId);
  // Opening the launcher with an account counts the day for its streak, also past midnight.
  useEffect(() => {
    const id = activeProfile?.profileId;
    if (!id) return;
    markVisit(id);
    const timer = window.setInterval(() => markVisit(id), 10 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [activeProfile?.profileId]);
  useEffect(() => {
    if (booting || !inTauri()) return;
    try {
      if (selectedId) localStorage.setItem("chelauncher.selectedPack", selectedId);
      else localStorage.removeItem("chelauncher.selectedPack");
    } catch {
      /* The current session still keeps the selection. */
    }
  }, [selectedId, booting]);
  async function loadVersions() {
    const run = ++versionsRun.current;
    setVersionsLoading(true);
    setVersionsError("");
    try {
      const available = await launcherApi.versions();
      if (run !== versionsRun.current) return;
      setVersions(available);
      if (!available.length) setVersionsError("Каталог версий пуст. Попробуйте обновить его.");
    } catch (error) {
      if (run === versionsRun.current) setVersionsError(readError(error));
    } finally {
      if (run === versionsRun.current) setVersionsLoading(false);
    }
  }
  function refreshInstalled() {
    const run = ++installedRun.current;
    return launcherApi
      .installedGames()
      .then((value) => {
        if (run === installedRun.current) setInstalled(value);
      })
      .catch(() => undefined);
  }
  /** Each loader list arrives on its own; a slow or failing one never holds back the others. */
  function loadLoaderGames() {
    return Promise.allSettled(
      modLoaders.map((loader) =>
        launcherApi
          .loaderGameVersions(loader)
          .then((games) => setLoaderGames((current) => ({ ...current, [loader]: games })))
          .catch(() => setLoaderGames((current) => (current[loader] ? current : { ...current, [loader]: [] }))),
      ),
    );
  }

  function signIn(profile: Profile) {
    setProfiles((current) =>
      current.some((x) => x.profileId === profile.profileId) ? current : [...current, profile],
    );
    setProfileId(profile.profileId);
    setSwitcherOpen(false);
    try {
      localStorage.setItem(accountKey, profile.profileId);
    } catch {
      /* The choice lasts until restart. */
    }
  }
  function mergeInstance(instance: Instance) {
    // Parallel installs can answer out of order; keep the newest manifest in its original slot.
    setInstances((current) =>
      current.some((item) => item.id === instance.id)
        ? current.map((item) =>
            item.id === instance.id && !olderManifest(instance.updatedAt, item.updatedAt) ? instance : item,
          )
        : [...current, instance],
    );
  }
  return {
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
    selectedId,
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
  };
}
