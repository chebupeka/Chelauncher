import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import {
  launcherApi,
  loaderName,
  type Profile,
  type GameTarget,
  type Instance,
  type LoaderType,
  type ProcessExit,
} from "./api";
import type { useLaunchSettings } from "./SettingsPage";
import type { Notifications } from "./Notifications";
import { recordSession } from "./activity";
import { canRetryVanilla, performanceSummary, recordSample, saveSamples } from "./vanillaPerformance";
import { rememberPlay } from "./tuning";
import { useAppearance } from "./prism/appearance";
type GameLaunch = {
  id: string;
  title: string;
  profileId: string;
  version: string;
  loader: LoaderType;
  start: (safe: boolean) => Promise<ProcessExit>;
};
export function useGameLauncher(
  activeProfile: Profile | undefined,
  requestProfile: () => void,
  refreshInstalled: () => Promise<void>,
  { vanillaMode, samples, setSamples }: ReturnType<typeof useLaunchSettings>,
  { fail, notify, setNotice }: Notifications,
) {
  const [launchingId, setLaunchingId] = useState<string | null>(null);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [launchTitle, setLaunchTitle] = useState("");
  const { prism, game: inGameTheme, theme } = useAppearance();
  const [crash, setCrash] = useState<{ title: string; exit: ProcessExit; id: string; retry?: () => void } | null>(null);
  async function runGame(game: GameLaunch, safe = false) {
    const { id, title, profileId, version, loader, start } = game;
    setLaunchingId(id);
    setRunningId(id);
    setLaunchTitle(title);
    setNotice((current) => (current?.kind === "error" ? current : null));
    setCrash(null);
    try {
      const startedAt = Date.now();
      const exit = await start(safe);
      recordSession(profileId, title, Date.now() - startedAt);
      rememberPlay(exit, id, title, version, loader);
      if (exit.success) {
        if (exit.frameStats) {
          const updated = recordSample(samples, version, exit);
          setSamples(updated);
          saveSamples(updated);
        }
        const report = performanceSummary(exit);
        if (report) notify(report, "info");
      } else {
        const retry =
          !safe && canRetryVanilla(exit)
            ? () => {
                setNotice(null);
                void runGame(game, true);
              }
            : undefined;
        setCrash({ title, exit, id, retry });
      }
    } catch (error) {
      fail(error);
    } finally {
      setLaunchingId(null);
      setRunningId(null);
      void refreshInstalled();
      void invoke<string | null>("world_copy_warning")
        .then((warning) => {
          if (warning) notify("Не удалось сохранить копию мира", "error", warning);
        })
        .catch(() => {});
    }
  }
  async function launch(instance: Instance, togetherSession?: string) {
    if (!activeProfile) {
      requestProfile();
      return;
    }
    const profile = activeProfile.profileId;
    await runGame({
      id: instance.id,
      title: instance.displayName,
      profileId: profile,
      version: instance.minecraftVersion,
      loader: instance.loader.loaderType,
      start: (safe) => launcherApi.launchInstance(instance.id, profile, safe, togetherSession, prism && inGameTheme, theme),
    });
  }
  async function launchVersion(version: string, loader: LoaderType) {
    if (!activeProfile) {
      requestProfile();
      return;
    }
    const profile = activeProfile.profileId;
    await runGame({
      id: "quick",
      title: `${loader === "VANILLA" ? "Minecraft" : loaderName(loader)} ${version}`,
      profileId: profile,
      version,
      loader,
      start: (safe) => launcherApi.launchVersion(version, loader, profile, safe, prism && inGameTheme, theme),
    });
  }
  async function repair(target: GameTarget, title: string) {
    if (!activeProfile) {
      requestProfile();
      return;
    }
    setLaunchingId("repair");
    setRunningId("instanceId" in target ? target.instanceId : "quick");
    setLaunchTitle(`Проверка: ${title}`);
    setNotice((current) => (current?.kind === "error" ? current : null));
    try {
      const report = await launcherApi.repairGame(target, activeProfile.profileId);
      const downloaded = report.downloadedBytes / (1024 * 1024);
      notify(
        `${title}: ${downloaded >= 0.05 ? `скачано заново ${downloaded.toLocaleString("ru-RU", { maximumFractionDigits: 1 })} МБ` : "всё в порядке"}`,
      );
    } catch (error) {
      fail(error);
    } finally {
      setLaunchingId(null);
      setRunningId(null);
      void refreshInstalled();
    }
  }
  async function openFolder(open: () => Promise<void>) {
    try {
      await open();
    } catch (error) {
      fail(error);
    }
  }
  return {
    launchingId,
    runningId,
    launchTitle,
    crash,
    setCrash,
    launch,
    launchVersion,
    repair,
    openFolder,
  };
}
