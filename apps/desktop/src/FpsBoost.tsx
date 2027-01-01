import { useEffect, useState, type CSSProperties } from "react";
import { launcherApi, loaderName, readError, type BoostCatalog, type BoostOptions, type Instance, type LoaderType } from "./api";
import { Icon } from "./Icon";
import { RequestCache } from "./requestCache";
import { blockedReason, effectiveBoostOptions, installedEngine, type Support } from "./boostRules";

const storageKey = "chelauncher.fpsBoost";
const catalogCache = new RequestCache<BoostCatalog>(5, Infinity);
const supportCache = new RequestCache<Support>(1, 15 * 60_000);

export function boostCatalog(loader: LoaderType) {
  return catalogCache.get(loader, () => launcherApi.fpsBoostMods(loader));
}

export function readBoostOptions(): BoostOptions {
  try {
    const stored = JSON.parse(localStorage.getItem(storageKey) ?? "null") as Partial<BoostOptions> | null;
    return { engine: stored?.engine === "VULKAN" ? "VULKAN" : "AUTO", extras: Array.isArray(stored?.extras) ? stored.extras.filter(item => typeof item === "string") : [] };
  } catch { return { engine: "AUTO", extras: [] }; }
}

export function saveBoostOptions(options: BoostOptions) {
  try { localStorage.setItem(storageKey, JSON.stringify(options)); }
  catch { /* The choice still applies to this install without storage. */ }
}

const art: Record<string, [string, string]> = {
  AUTO: ["#6edbba", "M2 5h4v6H2zM8 3h4v10H8zM14 1h4v14h-4z"],
  VULKAN: ["#ff896f", "M1 2h5l4 9 4-9h5l-7 14H8z"],
  c2me: ["#6cbaff", "M1 1h8v6H1zM11 1h8v6h-8zM1 9h8v6H1zM11 9h8v6h-8z"],
  "dynamic-fps": ["#af9bff", "M6 1h6v2H8v6h2v2h7V9h2v4h-3v2H6v-2H3v-3H1V5h2V3h3z"],
  scalablelux: ["#ffd16a", "M9 0h2v3H9zM9 13h2v3H9zM2 7h3v2H2zM15 7h3v2h-3zM6 5h8v6H6zM4 2h2v2H4zM14 2h2v2h-2zM4 12h2v2H4zM14 12h2v2h-2z"],
  "cull-leaves": ["#99dc75", "M9 1h9v8h-2v3h-3v2H7v-2h3v-2h2V8h2V6h-3v2H9v2H7v2H5v3H2v-3h2V6h2V3h3z"],
  badoptimizations: ["#ffad62", "M10 0h6l-5 6h6L7 16h-2l3-7H3z"],
  memoryleakfix: ["#53d4d7", "M1 3h18v9H1zM3 5v5h3V5zM8 5v5h3V5zM13 5v5h3V5zM3 13h3v2H3zM8 13h3v2H8zM13 13h3v2h-3z"],
  lmd: ["#ffaa94", "M2 2h16v12H2zM4 5v4h4V5zM12 5v4h4V5zM8 10v2h4v-2z"],
  exordium: ["#dc94fa", "M1 1h18v13H1zM3 4v8h14V4zM5 6h7v2H5zM5 9h4v2H5z"],
  voxy: ["#6fd8c6", "M0 14l6-9 4 5 4-9 6 13z"],
  "engine-extra": ["#91adff", "M1 3h4V1h3v2h11v2H8v2H5V5H1zM1 11h11V9h3v2h4v2h-4v2h-3v-2H1z"],
};

function BoostTile({ id, title, note, checked, radio, disabled, onToggle }: {
  id: string; title: string; note: string; checked: boolean; radio?: boolean; disabled?: boolean; onToggle: () => void;
}) {
  const [tone, path] = art[id] ?? art.AUTO;
  return <button type="button" className="boost-tile" role={radio ? "radio" : "switch"} style={{ "--tone": tone } as CSSProperties}
    title={note} aria-checked={checked} disabled={disabled} onClick={onToggle}>
    <span className="boost-glyph"><svg width="20" height="16" viewBox="0 0 20 16" aria-hidden="true" fill="currentColor" fillRule="evenodd"><path d={path} /></svg></span>
    <span className="boost-copy"><strong>{title}</strong>{(radio || disabled) && note && <small>{note}</small>}</span>
    <span className="boost-check" aria-hidden="true">{checked && <Icon name="check" size={13} />}</span>
  </button>;
}

type PanelProps = {
  loader: LoaderType; version: string; options: BoostOptions; disabled?: boolean;
  onChange: (options: BoostOptions) => void; onReady?: (options: BoostOptions | null) => void;
};

export function BoostOptionsPanel({ loader, version, options, disabled, onChange, onReady }: PanelProps) {
  const [result, setResult] = useState<{ loader: LoaderType; data?: BoostCatalog; error?: string }>();
  const [support, setSupport] = useState<Support | null>();
  useEffect(() => {
    let active = true;
    boostCatalog(loader).then(data => { if (active) setResult({ loader, data }); },
      error => { if (active) setResult({ loader, error: readError(error) }); });
    return () => { active = false; };
  }, [loader]);
  useEffect(() => {
    let active = true;
    supportCache.get("projects", async () => new Map((await launcherApi.fpsBoostSupport()).map(project => [project.slug, project])))
      .then(data => { if (active) setSupport(data); }, () => { if (active) setSupport(null); });
    return () => { active = false; };
  }, []);
  const catalog = result?.loader === loader ? result.data : undefined;
  const effective = catalog && effectiveBoostOptions(options, catalog, loader, version, support ?? undefined);
  useEffect(() => { onReady?.(effective ?? null); }, [catalog, options, loader, version, support, onReady]);
  if (result?.loader === loader && result.error) return <p className="boost-warning" role="alert">{result.error}</p>;
  if (!catalog || !effective) return <p className="settings-footnote" role="status">Загружаем список модов…</p>;
  const vulkan = effective.engine === "VULKAN";
  const core = catalog.core.filter(item => !(item.id === "starlight" && effective.extras.includes("scalablelux"))
    && !blockedReason(item, effective.engine, loader, version, support ?? undefined));
  const toggle = (id: string) => onChange({ ...options, extras: options.extras.includes(id) ? options.extras.filter(item => item !== id) : [...options.extras, id] });
  return <div className="boost-panel">
    <div className="boost-engines" role="radiogroup" aria-label="Графика">
      <h3>Графика</h3>
      {catalog.engines.map(item => <BoostTile key={item.id} id={item.id} radio checked={effective.engine === item.id} disabled={disabled}
        onToggle={() => onChange({ ...options, engine: item.id })} title={item.name} note={item.note} />)}
    </div>
    {vulkan && <p className="boost-warning">Сначала отключите Iris и другие моды отрисовки. Если VulkanMod недоступен, попробуем {catalog.engines[0].name}.</p>}
    <div className="boost-core">
      <h3>Основные моды</h3>
      <div className="boost-chips">{core.map(item => <span key={item.id} title={item.note}>{item.name}</span>)}</div>
      {!support && <small>{support === undefined ? "Проверяем версии модов…" : "Проверим версии при установке."}</small>}
    </div>
    <details className="fold">
      <summary>Дополнительные моды{effective.extras.length ? " · " + effective.extras.length : ""}</summary>
      <div className="boost-extras">
      {catalog.extras.map(item => {
        const name = item.id !== "engine-extra" ? item.name : vulkan ? "VulkanMod Extra" : loader === "FORGE" ? "Rubidium Extra" : loader === "NEO_FORGE" ? "Sodium / Rubidium Extra" : "Sodium Extra";
        const reason = blockedReason(item, effective.engine, loader, version, support ?? undefined);
        return <BoostTile key={item.id} id={item.id} checked={effective.extras.includes(item.id)} disabled={disabled || !!reason}
          onToggle={() => toggle(item.id)} title={name} note={reason || item.note} />;
      })}
      </div>
    </details>
  </div>;
}

export function BoostDialog({ instance, onClose, onConfirm }: { instance: Instance; onClose: () => void; onConfirm: (options: BoostOptions) => void }) {
  const [options, setOptions] = useState(() => {
    const saved = readBoostOptions();
    return { ...saved, engine: installedEngine(instance) ?? saved.engine };
  });
  const [ready, setReady] = useState<BoostOptions | null>(null);
  useEffect(() => {
    function closeOnEscape(event: KeyboardEvent) { if (event.key === "Escape") onClose(); }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);
  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="create-modal boost-dialog" role="dialog" aria-modal="true" aria-labelledby="boost-title">
      <div className="modal-head"><div><span className="modal-kicker">{instance.displayName} · {loaderName(instance.loader.loaderType)} {instance.minecraftVersion}</span><h2 id="boost-title">FPS boost</h2></div>
        <button className="icon-button" aria-label="Закрыть" onClick={onClose} autoFocus><Icon name="close" size={20} /></button>
      </div>
      <BoostOptionsPanel loader={instance.loader.loaderType} version={instance.minecraftVersion} options={options} onChange={setOptions} onReady={setReady} />
      <div className="modal-actions"><button className="secondary-button" onClick={onClose}>Отмена</button>
        <button className="primary-button" disabled={!ready} onClick={() => { if (ready) { saveBoostOptions(options); onConfirm(ready); } }}>Установить</button>
      </div>
    </div>
  </div>;
}
