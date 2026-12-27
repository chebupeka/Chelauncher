import { useEffect, useMemo, useState } from "react";
import { loaderName, type Instance, type InstalledVersion, type LoaderType, type MinecraftVersion, type Profile, type VanillaMode } from "./api";
import { VanillaChoice } from "./VanillaSettings";
import { Hotbar, VaultPicker, loaderSlots, versionLayers, type VaultLayer } from "./Pickers";
import { Icon } from "./Icon";

const preferenceKey = "chelauncher.minecraftVersion";
// Fabric supports every release starting with 1.14 (April 2019); used until its own list arrives.
const fabricSince = "2019-04-23";
const loaderGroups: LoaderType[] = ["FABRIC", "FORGE", "NEO_FORGE", "QUILT"];
const prefixes: Record<string, LoaderType> = { fabric: "FABRIC", forge: "FORGE", neoforge: "NEO_FORGE", quilt: "QUILT" };

export type LoaderVersionLists = Partial<Record<LoaderType, string[]>>;

/** A select value is a plain version id or `<loader>:<version>`, such as `forge:1.20.1`. */
export function parseChoice(value: string): { version: string; loader: LoaderType } {
  const [prefix, version] = value.split(/:(.*)/s);
  return Object.hasOwn(prefixes, prefix) && version ? { version, loader: prefixes[prefix] } : { version: value, loader: "VANILLA" };
}

export function choiceValue(version: string, loader: LoaderType) {
  if (loader === "VANILLA") return version;
  const prefix = Object.keys(prefixes).find(key => prefixes[key] === loader) ?? "fabric";
  return `${prefix}:${version}`;
}

/** Official versions a loader supports, newest first, as the official list orders them. */
export function loaderReleases(versions: MinecraftVersion[], lists: LoaderVersionLists, loader: LoaderType) {
  const supported = lists[loader] && new Set(lists[loader]);
  return versions.filter(item => item.releaseType === "release" && (supported ? supported.has(item.id) : loader === "FABRIC" && item.releasedAt >= fabricSince));
}

/** Versions of one loader already on disk, in the shape of the official list, newest first. */
function installedOf(installed: InstalledVersion[], loader: LoaderType): MinecraftVersion[] {
  return installed
    .filter(item => item.loaderType === loader)
    .map(item => ({ id: item.minecraftVersion, releaseType: item.releaseType, releasedAt: item.releasedAt ?? "" }))
    .sort((left, right) => left.releasedAt < right.releasedAt ? 1 : left.releasedAt > right.releasedAt ? -1 : 0);
}

export function QuickPlay({ versions, loaderVersions, installed, offline, loading, error, profile, launching, disabled, onRetry, onProfile, onLaunch, onOpenFolder, onRepair, pack, packs, onChoosePack, onMods, onBoost, onPerformance, onDelete, packBusy, boostActive, vanillaMode, onVanillaMode }: {
  versions: MinecraftVersion[];
  loaderVersions: LoaderVersionLists;
  /** Most recently played first. */
  installed: InstalledVersion[];
  /** Without the internet only installed versions can start, so only they are offered. */
  offline: boolean;
  loading: boolean;
  error: string;
  profile?: Profile;
  launching: boolean;
  disabled: boolean;
  onRetry: () => void;
  onProfile: () => void;
  onLaunch: (version: string, loader: LoaderType) => void;
  onOpenFolder: (version: string, loader: LoaderType) => void;
  onRepair: (version: string, loader: LoaderType) => void;
  pack?: Instance;
  packs: Instance[];
  onChoosePack: (id: string | null) => void;
  onMods: () => void;
  onBoost: () => void;
  onPerformance: (version:string,loader:LoaderType) => void;
  onDelete: () => void;
  packBusy: boolean;
  boostActive: boolean;
  vanillaMode: VanillaMode;
  onVanillaMode: (mode: VanillaMode) => void;
}) {
  const [choice, setChoice] = useState(() => {
    try { return localStorage.getItem(preferenceKey) ?? ""; }
    catch { return ""; }
  });
  /** Installed versions always start, even when the official list could not load. */
  const pools = useMemo(() => {
    const result = new Map<LoaderType, MinecraftVersion[]>();
    const types: LoaderType[] = ["VANILLA", ...loaderGroups];
    for (const type of types) {
      const local = installedOf(installed, type);
      const official = offline ? [] : type === "VANILLA" ? versions : loaderReleases(versions, loaderVersions, type);
      const ids = new Set(official.map(item => item.id));
      result.set(type, [...official, ...local.filter(item => !ids.has(item.id))]);
    }
    return result;
  }, [versions, installed, loaderVersions, offline]);
  const optionsFor = (loader: LoaderType) => pools.get(loader)!;
  const available = (value: string) => {
    const { version, loader } = parseChoice(value);
    return optionsFor(loader).some(item => item.id === version);
  };
  useEffect(() => {
    if (available(choice)) return;
    if (offline) {
      const recent = installed[0];
      if (recent) setChoice(choiceValue(recent.minecraftVersion, recent.loaderType));
      return;
    }
    if (!versions.length) {
      if (!loading && installed.length) setChoice(choiceValue(installed[0].minecraftVersion, installed[0].loaderType));
      return;
    }
    // A loader list may still be loading; keep a remembered loader choice until it arrives.
    if (parseChoice(choice).loader !== "VANILLA" && !loaderVersions[parseChoice(choice).loader]) return;
    setChoice(versions.find(item => item.releaseType === "release")?.id ?? versions[0].id);
  }, [versions, loaderVersions, installed, offline, choice, loading]);

  useEffect(() => {
    if (!choice || offline || !available(choice)) return;
    try { localStorage.setItem(preferenceKey, choice); } catch { /* The session remains usable. */ }
  }, [choice, pools, offline]);

  function select(value: string) {
    onChoosePack(null);
    setChoice(value);
  }

  const version = pack?.minecraftVersion ?? parseChoice(choice).version;
  const loader = pack?.loader.loaderType ?? parseChoice(choice).loader;
  const ready = pack ? pack.state === "READY" : available(choice);
  const pool = optionsFor(loader);
  const listed = offline ? installed.length > 0 : (!loading && versions.length > 0) || installed.length > 0;
  const installedHere = useMemo(() => installedOf(installed, loader), [installed, loader]);
  const mined = useMemo(() => new Set(installedHere.map(item => item.id)), [installedHere]);
  // Online the installed versions get a chest of their own above the ground and glow in it;
  // offline they are the whole world, so nothing stays buried.
  const layers: VaultLayer[] = useMemo(() => offline
    ? versionLayers(installedHere).map(layer => ({ ...layer, deep: false }))
    : [
      ...(installedHere.length ? [{ key: "installed", label: "Установлено", chest: true, items: installedHere.map(item => ({ value: item.id, label: item.id })) }] : []),
      ...versionLayers(pool).map(layer => ({ ...layer, items: layer.items.map(item => mined.has(item.value) ? { ...item, marked: true } : item) })),
    ], [pool, installedHere, mined, offline]);
  /** Switching loader keeps the version when it is supported, otherwise takes the newest one. */
  function switchLoader(next: LoaderType) {
    const options = optionsFor(next);
    const keep = options.find(item => item.id === version) ?? options.find(item => item.releaseType === "release") ?? options[0];
    if (keep) select(choiceValue(keep.id, next));
  }
  const packLayers: VaultLayer[] = packs.length ? [{ key: "packs", label: "Мои сборки", chest: true, items: packs.map(item => ({
    value: "pack:" + item.id, label: item.displayName, hint: loaderName(item.loader.loaderType) + " · " + item.minecraftVersion,
  })) }] : [];
  const modded = pack && loader !== "VANILLA";
  return <section className="hud" aria-label="Запуск Minecraft">
    <div className="quick-launch-type">
      <Hotbar label="Быстрый запуск по загрузчику" className="quick-loaders" value={loader} disabled={!listed} onChange={switchLoader}
        slots={loaderSlots(["VANILLA", ...loaderGroups], loaderName).map(slot => ({ ...slot, hint: "Быстрый запуск · " + loaderName(slot.value), disabled: !optionsFor(slot.value).length }))} />
      {loader === "VANILLA" && <VanillaChoice version={version} mode={vanillaMode} setMode={onVanillaMode} busy={disabled} />}
    </div>
    <div className="quick-controls">
      <button className="quick-profile-button" onClick={onProfile}><Icon name="user" size={18} /><strong>{profile?.nickname ?? "Войти"}</strong></button>
      <VaultPicker label={pack ? loaderName(loader) + " · " + version : "Быстрый запуск"} title={"Сборки и версии · " + loaderName(loader)}
        layers={[...packLayers, ...layers]} value={pack ? "pack:" + pack.id : version} display={pack?.displayName}
        disabled={!listed && !packs.length} placeholder={offline ? "Нет установленных" : loading ? "Загружаем…" : "Выбрать"}
        onChange={next => next.startsWith("pack:") ? onChoosePack(next.slice(5)) : select(choiceValue(next, loader))} />
      <div className="quick-tools">
        <button className="tool-slot" aria-label="Производительность" disabled={!ready||disabled} onClick={()=>onPerformance(version,loader)}><Icon name="monitor" size={19}/><span className="tip">Оптимизатор и бенчмарк</span></button>
        {modded && <button className="tool-slot" disabled={!ready} onClick={onMods}><Icon name="puzzle" size={19} /><span className="tip">Моды</span></button>}
        {modded && <button className="tool-slot boost-tool" data-enabled={!!pack.overrides?.performanceFlags} disabled={!ready || offline || packBusy} onClick={onBoost}><Icon name="bolt" size={19} fill={!!pack.overrides?.performanceFlags} /><span className="tip">FPS boost</span></button>}
        <button className="tool-slot" disabled={!pack && !ready} onClick={() => onOpenFolder(version, loader)}><Icon name="folder" size={19} /><span className="tip">{pack ? "Папка сборки" : "Папка игры"}</span></button>
        <button className="tool-slot" disabled={!ready || disabled || offline} onClick={() => onRepair(version, loader)}><Icon name="wrench" size={18} /><span className="tip">Проверить и починить файлы</span></button>
        {pack && <button className="tool-slot danger-slot" disabled={packBusy} onClick={onDelete}><Icon name="trash" size={18} /><span className="tip">Удалить сборку</span></button>}
      </div>
      <button className="play-button" disabled={disabled || !ready} onClick={() => onLaunch(version, loader)}>
        <Icon name="play" size={18} fill />{launching ? "Запуск…" : boostActive ? "FPS boost…" : packBusy ? "Загрузка…" : "Играть"}
      </button>
    </div>
      {error && !offline && <div className="curseforge-error" role="alert">{error}<button className="catalog-link" onClick={onRetry}>Повторить</button></div>}
  </section>;
}
