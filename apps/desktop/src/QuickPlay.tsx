import { useEffect, useState } from "react";
import { loaderName, type InstalledVersion, type LoaderType, type MinecraftVersion, type Profile } from "./api";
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
  return prefixes[prefix] && version ? { version, loader: prefixes[prefix] } : { version: value, loader: "VANILLA" };
}

export function choiceValue(version: string, loader: LoaderType) {
  if (loader === "VANILLA") return version;
  const prefix = Object.keys(prefixes).find(key => prefixes[key] === loader) ?? "fabric";
  return `${prefix}:${version}`;
}

/** Official versions a loader supports, newest first, as the official list orders them. */
export function loaderReleases(versions: MinecraftVersion[], lists: LoaderVersionLists, loader: LoaderType) {
  const supported = lists[loader];
  return versions.filter(item => item.releaseType === "release" && (supported ? supported.includes(item.id) : loader === "FABRIC" && item.releasedAt >= fabricSince));
}

/** Versions of one loader already on disk, in the shape of the official list, newest first. */
function installedOf(installed: InstalledVersion[], loader: LoaderType): MinecraftVersion[] {
  return installed
    .filter(item => item.loaderType === loader)
    .map(item => ({ id: item.minecraftVersion, releaseType: item.releaseType, releasedAt: item.releasedAt ?? "" }))
    .sort((left, right) => left.releasedAt < right.releasedAt ? 1 : left.releasedAt > right.releasedAt ? -1 : 0);
}

export function QuickPlay({ versions, loaderVersions, installed, offline, loading, error, profile, launching, disabled, onRetry, onProfile, onLaunch, onOpenFolder, onRepair, onCreate }: {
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
  onCreate: () => void;
}) {
  const [choice, setChoice] = useState(() => {
    try { return localStorage.getItem(preferenceKey) ?? ""; }
    catch { return ""; }
  });
  /** Installed versions always start, even when the official list could not load. */
  function optionsFor(loader: LoaderType): MinecraftVersion[] {
    const local = installedOf(installed, loader);
    if (offline) return local;
    const official = loader === "VANILLA" ? versions : loaderReleases(versions, loaderVersions, loader);
    return [...official, ...local.filter(item => !official.some(version => version.id === item.id))];
  }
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
    if (!versions.length) return;
    // A loader list may still be loading; keep a remembered loader choice until it arrives.
    if (parseChoice(choice).loader !== "VANILLA" && !loaderVersions[parseChoice(choice).loader]) return;
    setChoice(versions.find(item => item.releaseType === "release")?.id ?? versions[0].id);
  }, [versions, loaderVersions, installed, offline, choice]);

  function select(value: string) {
    setChoice(value);
    try { localStorage.setItem(preferenceKey, value); }
    catch { /* Selection still works without local storage. */ }
  }

  const { version, loader } = parseChoice(choice);
  const ready = available(choice);
  const pool = optionsFor(loader);
  const listed = offline ? installed.length > 0 : (!loading && versions.length > 0) || installed.length > 0;
  const installedHere = installedOf(installed, loader);
  const mined = new Set(installedHere.map(item => item.id));
  // Online the installed versions get a chest of their own above the ground and glow in it;
  // offline they are the whole world, so nothing stays buried.
  const layers: VaultLayer[] = offline
    ? versionLayers(installedHere).map(layer => ({ ...layer, deep: false }))
    : [
      ...(installedHere.length ? [{ key: "installed", label: "Установлено", chest: true, items: installedHere.map(item => ({ value: item.id, label: item.id })) }] : []),
      ...versionLayers(pool).map(layer => ({ ...layer, items: layer.items.map(item => mined.has(item.value) ? { ...item, marked: true } : item) })),
    ];
  /** Switching loader keeps the version when it is supported, otherwise takes the newest one. */
  function switchLoader(next: LoaderType) {
    const options = optionsFor(next);
    const keep = options.find(item => item.id === version) ?? options.find(item => item.releaseType === "release") ?? options[0];
    if (keep) select(choiceValue(keep.id, next));
  }
  // The world fills the window; the controls sit at the bottom like the in-game HUD.
  return <div className="quick-page">
    <section className="hud" aria-label="Быстрый запуск Minecraft">
      <Hotbar label="Загрузчик" className="quick-loaders" value={loader} disabled={disabled || !listed} onChange={switchLoader} slots={loaderSlots(["VANILLA", ...loaderGroups], loaderName).map(slot => ({ ...slot, disabled: !optionsFor(slot.value).length }))} />
      <div className="quick-controls">
        <button className="quick-profile-button" onClick={onProfile}><Icon name="user" size={18} /><strong>{profile?.nickname ?? "Войти"}</strong></button>
        <VaultPicker label="Версия" title={loader === "VANILLA" ? "Minecraft" : `Minecraft · ${loaderName(loader)}`} layers={layers} value={version} disabled={disabled || !listed} placeholder={offline ? "Нет установленных" : loading ? "Загружаем…" : "Выбрать"} onChange={next => select(choiceValue(next, loader))} />
        <div className="quick-tools">
          <button className="tool-slot" disabled={!ready} onClick={() => onOpenFolder(version, loader)}><Icon name="folder" size={19} /><span className="tip">Папка игры</span></button>
          <button className="tool-slot" disabled={!ready || disabled || offline} onClick={() => onRepair(version, loader)}><Icon name="wrench" size={18} /><span className="tip">Проверить и починить файлы</span></button>
          <button className="tool-slot" disabled={disabled || offline} onClick={onCreate}><Icon name="plus" size={19} /><span className="tip">Новая сборка с модами</span></button>
        </div>
        <button className="play-button" disabled={disabled || !ready} onClick={() => onLaunch(version, loader)}><svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="m7 4 13 8-13 8z" /></svg>{launching ? "Запуск…" : "Играть"}</button>
      </div>
      {error && !offline && <div className="curseforge-error" role="alert">{error}<button className="catalog-link" onClick={onRetry}>Повторить</button></div>}
    </section>
  </div>;
}
