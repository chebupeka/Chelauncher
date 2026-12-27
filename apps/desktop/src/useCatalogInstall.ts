import { useState } from "react";
import { launcherApi, readError, type ContentProject, type InstalledMod, type Instance, type LoaderType } from "./api";
import { projectNameKey } from "./modIndex";
import { sortedFiles } from "./catalogFiles";
import { isAsset, type AssetTarget } from "./catalogLabels";
export interface CatalogActions {
  offline: boolean;
  runningId: string | null;
  pendingMods: string[];
  onPendingChange: (key: string, active: boolean) => void;
  onInstalled: (instance: Instance, modName?: string) => void;
  onChanged: (instance: Instance, message: string) => void;
  onMessage: (message: string, kind?: "error" | "success" | "info") => void;
}
export function useCatalogInstall(
  { offline, runningId, pendingMods, onPendingChange, onInstalled, onChanged, onMessage }: CatalogActions,
  targets: Instance[],
  targetId: string,
  assetTargets: AssetTarget[],
  version: string,
  loader: LoaderType | "",
  setProject: (project: ContentProject | null) => void,
) {
  const target = targets.find((instance) => instance.id === targetId);
  const [assetsInstalled, setAssetsInstalled] = useState<string[]>([]);
  // Keep work in the parent when the user leaves this page or changes targets.
  const keyOf = (item: ContentProject, id: string) => modKey(item.kind === "MODPACK" ? "pack" : id, item);
  const [confirmed, setConfirmed] = useState<Record<string, string>>({});
  const pendingName = (item: ContentProject, id: string) => id + ":name:" + projectNameKey(item.name);
  const pendingFor = (item: ContentProject, id: string) =>
    pendingMods.includes(keyOf(item, id)) || (item.kind === "MOD" && pendingMods.includes(pendingName(item, id)));
  const addedTo = (item: ContentProject, instance?: Instance) =>
    !!instance &&
    (pendingFor(item, instance.id) ||
      (!!instance.updatedAt && confirmed[keyOf(item, instance.id)] === instance.updatedAt));
  const locked = (id: string) =>
    runningId === id ||
    pendingMods.some((key) => key === id + ":fps-boost" || key === id + ":generate" || key.startsWith(id + ":manage:"));
  const targetPending = target ? pendingMods.filter((key) => key.startsWith(target.id + ":")).length : 0;
  const modBusy = target
    ? (pendingMods.find((key) => key.startsWith(target.id + ":manage:"))?.split(":")[2] ?? null)
    : null;
  async function install(item: ContentProject, id: string, fileId?: string) {
    const key = keyOf(item, id);
    if (offline || pendingFor(item, id) || (item.kind !== "MODPACK" && locked(id))) return;
    const destination = targets.find((instance) => instance.id === id);
    const asset = assetTargets.find((entry) => entry.id === id);
    onPendingChange(key, true);
    if (item.kind === "MOD") onPendingChange(pendingName(item, id), true);
    setProject(null);
    try {
      if (item.kind === "MODPACK") {
        const file =
          fileId ??
          sortedFiles(
            await launcherApi.contentFiles(item.provider, item.projectId, version || null, loader || null),
          ).find(
            (value) =>
              (!version || value.minecraftVersions.includes(version)) &&
              (!loader || !value.loaders.length || value.loaders.includes(loader)),
          )?.fileId;
        if (!file) throw new Error("Нет сборки для выбранной версии и загрузчика.");
        onInstalled(
          item.provider === "modrinth"
            ? await launcherApi.installModrinthPack(item.projectId, file)
            : await launcherApi.installCurseforgeModpack(
                item.projectId,
                file,
                item.name,
                `CurseForge-${item.projectId}-${crypto.randomUUID()}`,
              ),
        );
      } else if (item.kind === "MOD" && destination) {
        const installed = await launcherApi.installContentMod(id, item.provider, item.projectId, fileId);
        // A provider can redirect to a differently named project on the other site.
        setConfirmed((current) => ({ ...current, [key]: installed.updatedAt }));
        onInstalled(installed, item.name);
      } else if (isAsset(item.kind) && asset) {
        const name = await launcherApi.installContentAsset(asset.target, item.provider, item.projectId, fileId);
        setAssetsInstalled((current) => [...current, key]);
        onMessage(`«${name}» установлен в «${asset.label}»`);
      }
    } catch (reason) {
      const label = item.kind === "MOD" ? destination?.displayName : isAsset(item.kind) ? asset?.label : null;
      onMessage([label, item.name, readError(reason)].filter(Boolean).join(" · "), "error");
    } finally {
      onPendingChange(key, false);
      if (item.kind === "MOD") onPendingChange(pendingName(item, id), false);
    }
  }

  async function changeMod(mod: InstalledMod, action: "toggle" | "remove", showError?: (message: string) => void) {
    if (!target || modsLocked) return;
    const name = mod.projectName || mod.displayName || mod.filename;
    const key = target.id + ":manage:" + mod.id;
    onPendingChange(key, true);
    try {
      if (action === "toggle")
        onChanged(
          await launcherApi.setModEnabled(target.id, mod.id, !mod.enabled),
          `«${name}» ${mod.enabled ? "выключен" : "включён"}`,
        );
      else onChanged(await launcherApi.removeMod(target.id, mod.id), `«${name}» удалён из сборки`);
    } catch (reason) {
      if (showError) showError(readError(reason));
      else onMessage(target.displayName + " · " + readError(reason), "error");
    } finally {
      onPendingChange(key, false);
    }
  }

  const modsLocked = locked(targetId) || targetPending > 0;
  return { keyOf, addedTo, pendingFor, locked, modsLocked, modBusy, install, changeMod, assetsInstalled };
}
function modKey(instanceId: string, item: ContentProject) {
  return `${instanceId}:${item.provider}:${item.projectId}`;
}
