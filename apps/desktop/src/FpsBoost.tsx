import { useEffect, useState } from "react";
import { launcherApi, loaderName, type BoostCatalog, type BoostMod, type BoostOptions, type Instance, type LoaderType, type RenderEngine } from "./api";
import { ChoiceTile } from "./Pickers";

const storageKey = "chelauncher.fpsBoost";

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

/** VulkanMod rules out the mods marked against it and the ones tied to another core. */
function fitsEngine(item: BoostMod, engine: RenderEngine) {
  return engine !== "VULKAN" || !(item.vulkanIncompatible || item.coreBuild);
}

/** The choice as this loader takes it, so the install gets what the tiles show: a core saved for
 *  another loader (VulkanMod on Forge) means the usual one, and extras the core rules out stay out. */
export function effectiveBoostOptions(options: BoostOptions, catalog: BoostCatalog): BoostOptions {
  const engine = catalog.engines.some(item => item.id === options.engine) ? options.engine : "AUTO";
  const allowed = catalog.extras.filter(extra => fitsEngine(extra, engine)).map(extra => extra.id);
  return { engine, extras: options.extras.filter(id => allowed.includes(id)) };
}

/** Render core choice and the author's optional mods, ticked one by one. */
export function BoostOptionsPanel({ loader, options, disabled, onChange }: { loader: LoaderType; options: BoostOptions; disabled?: boolean; onChange: (options: BoostOptions) => void }) {
  const [catalog, setCatalog] = useState<BoostCatalog | null>(null);
  useEffect(() => {
    let active = true;
    launcherApi.fpsBoostMods(loader).then(result => { if (active) setCatalog(result); }).catch(() => undefined);
    return () => { active = false; };
  }, [loader]);
  if (!catalog) return <p className="settings-footnote">Загружаем список модов…</p>;
  // The saved choice stays as it is; the tiles show what this loader gets from it.
  const chosen = effectiveBoostOptions(options, catalog).engine;
  const vulkan = chosen === "VULKAN";
  const ruledOut = ["Sodium", ...[...catalog.core, ...catalog.extras].filter(item => item.vulkanIncompatible).map(item => item.name)];
  const toggle = (id: string) => onChange({ ...options, extras: options.extras.includes(id) ? options.extras.filter(item => item !== id) : [...options.extras, id] });
  return <div className="boost-panel">
    <div className="boost-engines" role="radiogroup" aria-label="Ядро рендера">
      <h3>Ядро рендера</h3>
      {catalog.engines.map(engine => <ChoiceTile key={engine.id} radio checked={chosen === engine.id} disabled={disabled} onToggle={() => onChange({ ...options, engine: engine.id })} title={engine.id === "AUTO" ? `${engine.name} · рекомендуется` : engine.name} note={engine.note} />)}
    </div>
    {vulkan && <p className="boost-warning">С VulkanMod не работают шейдеры и моды для Sodium. Уже стоящие {ruledOut.join(", ")} нужно удалить.</p>}
    <p className="boost-core"><strong>Всегда:</strong> {catalog.core.filter(item => fitsEngine(item, chosen)).map(item => item.name).join(", ")}{options.extras.includes("scalablelux") ? " (Starlight заменит ScalableLux)" : ""}</p>
    <div className="boost-extras">
      <h3>Дополнительно</h3>
      {catalog.extras.map(extra => {
        const name = extra.id === "engine-extra" ? (vulkan ? "VulkanMod Extra" : loader === "FORGE" ? "Rubidium Extra" : "Sodium Extra") : extra.name;
        const fits = fitsEngine(extra, chosen);
        return <ChoiceTile key={extra.id} checked={fits && options.extras.includes(extra.id)} disabled={disabled || !fits} onToggle={() => toggle(extra.id)} title={name} note={fits ? extra.note : extra.coreBuild ? `Только с ${extra.coreBuild}` : "Несовместим с VulkanMod"} />;
      })}
    </div>
  </div>;
}

/** Choices before installing FPS boost into an existing instance. */
export function BoostDialog({ instance, onClose, onConfirm }: { instance: Instance; onClose: () => void; onConfirm: (options: BoostOptions) => void }) {
  const [options, setOptions] = useState(readBoostOptions);
  useEffect(() => {
    function closeOnEscape(event: KeyboardEvent) { if (event.key === "Escape") onClose(); }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);
  function change(next: BoostOptions) { setOptions(next); saveBoostOptions(next); }
  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="create-modal boost-dialog" data-glass role="dialog" aria-modal="true" aria-labelledby="boost-title">
      <div className="modal-head"><div><span className="modal-kicker">{instance.displayName.toLocaleUpperCase("ru-RU")} · {loaderName(instance.loader.loaderType).toLocaleUpperCase("ru-RU")} {instance.minecraftVersion}</span><h2 id="boost-title">FPS boost</h2></div><button className="icon-button" aria-label="Закрыть" onClick={onClose}>✕</button></div>
      <BoostOptionsPanel loader={instance.loader.loaderType} options={options} onChange={change} />
      <div className="modal-actions"><button className="secondary-button" onClick={onClose}>Отмена</button><button className="primary-button" onClick={() => onConfirm(options)} autoFocus>Установить</button></div>
    </div>
  </div>;
}
