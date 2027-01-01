import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useAppearance } from "./prism/appearance";
import { Icon } from "./Icon";
import type { LoaderType, MinecraftVersion } from "./api";

/* Every choice in the launcher is one of three things: a hotbar for a few options,
   the vault (layers of ground to dig through) for long lists, and the RAM bar for memory. */

export type Slot<T extends string> = { value: T; label: ReactNode; hint?: string; art?: ReactNode; disabled?: boolean };

/** A Minecraft-style hotbar: arrows move the selector, 1–9 jump straight to a slot. */
export function Hotbar<T extends string>({ slots, value, onChange, label, disabled = false, className = "" }: { slots: Slot<T>[]; value: T; onChange: (value: T) => void; label: string; disabled?: boolean; className?: string }) {
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const selectedIndex = slots.findIndex(slot => slot.value === value);

  function pick(index: number) {
    const slot = slots[index];
    if (!slot || slot.disabled || disabled) return;
    onChange(slot.value);
    buttons.current[index]?.focus();
  }
  function key(event: KeyboardEvent<HTMLDivElement>) {
    const from = selectedIndex < 0 ? 0 : selectedIndex;
    const move = (delta: number) => {
      for (let step = 1; step <= slots.length; step++) {
        const index = (from + delta * step + slots.length) % slots.length;
        if (!slots[index].disabled) return pick(index);
      }
    };
    if (event.key === "ArrowRight" || event.key === "ArrowDown") { event.preventDefault(); move(1); }
    else if (event.key === "ArrowLeft" || event.key === "ArrowUp") { event.preventDefault(); move(-1); }
    else if (/^[1-9]$/.test(event.key)) { event.preventDefault(); pick(Number(event.key) - 1); }
  }

  return <div className={`hotbar ${className}`} role="radiogroup" aria-label={label} aria-disabled={disabled} onKeyDown={key}>
    {slots.map((slot, index) => <button key={slot.value} ref={element => { buttons.current[index] = element; }} type="button" role="radio" className="hotbar-slot" aria-checked={index === selectedIndex} tabIndex={index === (selectedIndex < 0 ? 0 : selectedIndex) ? 0 : -1} disabled={disabled || slot.disabled} title={slot.hint} onClick={() => pick(index)}>
      {index < 9 && <span className="hotbar-key" aria-hidden="true">{index + 1}</span>}
      {slot.art}
      <span className="hotbar-label">{slot.label}</span>
    </button>)}
  </div>;
}

const blockColors: Record<string, [string, string]> = {
  VANILLA: ["#6fae4a", "#86603f"],
  FABRIC: ["#e3d7b8", "#b9ab88"],
  FORGE: ["#59606e", "#3c414c"],
  NEO_FORGE: ["#f09a45", "#c06a26"],
  QUILT: ["#a77bdf", "#7a52b4"],
  ALL: ["#c9cfdb", "#8e95a3"],
  MODPACK: ["#c0894a", "#8c5c2a"],
  MOD: ["#6aa7e8", "#3f74b5"],
  RESOURCE_PACK: ["#e27aa8", "#b04f7d"],
  SHADER_PACK: ["#f2d36b", "#c49b2e"],
  WORLD: ["#5fc3a0", "#2f8b6c"],
  // Genres: each block borrows the material of its theme.
  TECH: ["#d58a4e", "#8f5a33"],
  MAGIC: ["#b07cf0", "#6d3fb3"],
  ADVENTURE: ["#e05b4b", "#9a2f24"],
  EXPLORATION: ["#6fbf5a", "#3d7f30"],
  SCI_FI: ["#5fd6e8", "#2d8fa3"],
  QUESTS: ["#f2c94c", "#b08b1d"],
  SKYBLOCK: ["#9fd8ff", "#5b9fd0"],
  HARDCORE: ["#b83232", "#6a1717"],
  EXPERT: ["#4b3a78", "#251b45"],
  HORROR: ["#3d3f4a", "#17181d"],
  COMBAT: ["#c7ccd6", "#7c8494"],
  MULTIPLAYER: ["#5b8def", "#3359a8"],
  VANILLA_PLUS: ["#6fae4a", "#86603f"],
  LIGHTWEIGHT: ["#f4f1e6", "#bdb7a4"],
  KITCHEN_SINK: ["#a0703d", "#6b4823"],
  MINI_GAME: ["#ff8fc8", "#c2508c"],
  WORLD_GEN: ["#7cc35a", "#5a7f3a"],
  MOBS: ["#8fd16b", "#4d8a33"],
  EQUIPMENT: ["#5ee3d6", "#2a9e94"],
  STORAGE: ["#c58c4a", "#8a5a28"],
  FOOD: ["#f0a04b", "#b8652a"],
  UTILITY: ["#b8bcc6", "#7a7f8b"],
  OPTIMIZATION: ["#a6f05a", "#5aa22a"],
  DECORATION: ["#e9a6c8", "#b06b8e"],
  MAPS: ["#e6dcb5", "#a99c6e"],
  TRANSPORT: ["#9e8a6a", "#5f513c"],
  REDSTONE: ["#e53b2c", "#9a1a10"],
  CREATE: ["#e0b24a", "#9d7623"],
  LIBRARY: ["#8a6a43", "#5a4329"],
};

/** A tiny isometric block in the colours of a loader or content kind. */
export function BlockIcon({ kind, size = 22 }: { kind: LoaderType | string; size?: number }) {
  const [top, side] = blockColors[kind] ?? blockColors.ALL;
  return <svg className="block-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
    <path d="M12 2 22 7.5 12 13 2 7.5z" fill={top} />
    <path d="M2 7.5 12 13v9.5L2 17z" fill={side} />
    <path d="M22 7.5 12 13v9.5L22 17z" fill={side} opacity=".72" />
    <path d="M12 2 22 7.5 12 13 2 7.5z" fill="#fff" opacity=".12" />
  </svg>;
}

const grassPalette: Record<string, string> = { g: "#6fae4a", h: "#5e9a3d", l: "#82c25a", d: "#86603f", e: "#6c4b30", f: "#a07752" };
/** An 8×8 pixel texture as a CSS url; each letter of a row is one pixel from the grass palette. */
function pixelTexture(rows: string[]) {
  const pixels = rows.flatMap((row, y) => [...row].map((code, x) => `<rect x='${x}' y='${y}' width='1' height='1' fill='${grassPalette[code]}'/>`)).join("");
  return `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8' shape-rendering='crispEdges'>${pixels}</svg>`)}")`;
}
const grassTop = pixelTexture(["glghgglg", "hggglghg", "gglhgggl", "lgggghgg", "ghglgglh", "ggghlggg", "hlgggghg", "gghglggl"]);
const grassSide = pixelTexture(["glghgglg", "gghgglgh", "hdgdhgdg", "ddhddfhd", "dfddeddd", "eddfddfd", "ddeddedd", "fdddfdde"]);
const grassBottom = pixelTexture(["dfddedfd", "eddfddde", "ddeddfdd", "fdddeddf", "ddfdddde", "deddfedd", "fdddddfd", "ddedfdde"]);

/** A grass block that spins and bobs like a dropped item, shaded per face the way Minecraft does. */
function GrassBlock({ size = 16 }: { size?: number }) {
  const half = size / 2;
  const faces = [
    { name: "top", texture: grassTop, transform: `rotateX(90deg) translateZ(${half}px)` },
    { name: "bottom", texture: grassBottom, transform: `rotateX(-90deg) translateZ(${half}px)` },
    { name: "north", texture: grassSide, transform: `translateZ(${half}px)` },
    { name: "south", texture: grassSide, transform: `rotateY(180deg) translateZ(${half}px)` },
    { name: "east", texture: grassSide, transform: `rotateY(90deg) translateZ(${half}px)` },
    { name: "west", texture: grassSide, transform: `rotateY(-90deg) translateZ(${half}px)` },
  ];
  return <span className="grass-block" style={{ width: size * 1.6, height: size * 1.8, perspective: size * 8 }} aria-hidden="true">
    <span className="grass-block-cube" style={{ width: size, height: size, marginBottom: size * .3 }}>
      {faces.map(face => <span key={face.name} className={`grass-block-face ${face.name}`} style={{ backgroundImage: face.texture, transform: face.transform }} />)}
    </span>
  </span>;
}

/** Pixel pickaxe; drawn as SVG because the emoji is missing from many system fonts. */
function Pickaxe() {
  return <svg className="pickaxe" width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" shapeRendering="crispEdges">
    <path fill="#8a6a43" d="M3 12h2v2H3zM5 10h2v2H5zM7 8h2v2H7z" />
    <path fill="#c9d3dd" d="M4 2h6v2h2v2h2v4h-2V7h-1V6H9V5H6V4H4z" />
    <path fill="#eef3f7" d="M5 2h4v1H5zM12 6h1v3h-1z" />
  </svg>;
}

/** Pixel chest that labels the layer of things already in the player's storage. */
function Chest() {
  return <svg className="chest-icon" width="30" height="30" viewBox="0 0 16 16" aria-hidden="true" shapeRendering="crispEdges">
    <path fill="#2a1808" d="M1 3h14v12H1z" />
    <path fill="#a0682c" d="M2 4h12v4H2zM2 9h12v5H2z" />
    <path fill="#c58a45" d="M2 4h12v1H2zM2 9h12v1H2z" />
    <path fill="#6b4218" d="M2 8h12v1H2z" />
    <path fill="#dfe5ec" d="M7 6h2v4H7z" />
    <path fill="#8a96a3" d="M7 9h2v1H7z" />
  </svg>;
}

export const loaderSlots =(loaders: LoaderType[], names: (loader: LoaderType) => string): Slot<LoaderType>[] =>
  loaders.map(loader => ({ value: loader, label: loader === "VANILLA" ? "Vanilla" : names(loader), art: <BlockIcon kind={loader} /> }));

/** `marked` items glow like ore already mined: for versions that are on disk. */
export type VaultItem = { value: string; label: string; hint?: string; marked?: boolean };
/** `deep` layers stay buried until the player digs into them or searches; a `chest` sits above the ground. */
export type VaultLayer = { key: string; label: string; items: VaultItem[]; deep?: boolean; chest?: boolean };

/** Release versions grouped by major version, newest on the surface; snapshots and old builds lie deeper. */
export function versionLayers(versions: MinecraftVersion[]): VaultLayer[] {
  const layers: VaultLayer[] = [];
  for (const version of versions.filter(item => item.releaseType === "release")) {
    const major = version.id.split(".").slice(0, 2).join(".");
    const layer = layers.find(item => item.key === major);
    if (layer) layer.items.push({ value: version.id, label: version.id });
    else layers.push({ key: major, label: major, items: [{ value: version.id, label: version.id }] });
  }
  const deep: [MinecraftVersion["releaseType"], string][] = [["snapshot", "Снапшоты"], ["old_beta", "Бета"], ["old_alpha", "Альфа"], ["unknown", "Другие"]];
  for (const [type, label] of deep) {
    const items = versions.filter(item => item.releaseType === type).map(item => ({ value: item.id, label: item.id }));
    if (items.length) layers.push({ key: type, label, items, deep: true });
  }
  return layers;
}

const materials = ["grass", "dirt", "stone", "deepslate"] as const;
function material(index: number, count: number, deep?: boolean) {
  if (deep) return "bedrock";
  if (index === 0) return "grass";
  return materials[Math.min(3, 1 + Math.floor(index / Math.max(1, count) * 3))];
}

/** Opens the vault: a cross-section of the world where each layer holds a group of options. */
export function VaultPicker({ layers, value, onChange, label, title, placeholder = "Выбрать", disabled = false,
  display, filters, onClose }: {
  layers: VaultLayer[]; value: string; onChange: (value: string) => void; label: string;
  title?: string; placeholder?: string; disabled?: boolean; display?: string;
  filters?: ReactNode; onClose?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const selected = layers.flatMap(layer => layer.items).find(item => item.value === value);
  const { prism } = useAppearance();
  function close() {
    setOpen(false);
    onClose?.();
  }
  return <>
    <button type="button" className="vault-trigger" disabled={disabled} aria-haspopup="dialog" aria-expanded={open} onClick={() => setOpen(true)}>
      {!prism && <GrassBlock />}
      <span className="vault-trigger-text"><small>{label}</small><strong>{display ?? selected?.label ?? placeholder}</strong></span>
      <span className="vault-trigger-pick">{prism ? <Icon name="chevron" size={14} /> : <Pickaxe />}</span>
    </button>
    {open && <Vault layers={layers} value={value} title={title ?? label} filters={filters}
      onClose={close} onPick={next => { onChange(next); close(); }} />}
  </>;
}

function Vault({ layers, value, title, filters, onClose, onPick }: {
  layers: VaultLayer[]; value: string; title: string; filters?: ReactNode;
  onClose: () => void; onPick: (value: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [dug, setDug] = useState<string[]>(() => layers.filter(layer => layer.deep && layer.items.some(item => item.value === value)).map(layer => layer.key));
  const { prism } = useAppearance();
  const search = useRef<HTMLInputElement>(null);
  const text = query.trim().toLocaleLowerCase("ru-RU");
  const visible = useMemo(() => {
    let depth = 0;
    return layers
      .map(layer => ({ ...layer, depth: layer.chest ? 0 : depth++, items: text ? layer.items.filter(item => `${item.label} ${item.hint ?? ""}`.toLocaleLowerCase("ru-RU").includes(text)) : layer.items }))
      .filter(layer => layer.items.length);
  }, [layers, text]);
  // A matched pack hint must not steal Enter from an exact version search.
  const exact = filters && text
    ? visible.flatMap(layer => layer.items).find(item => item.value.toLowerCase() === text)
    : undefined;
  const first = exact ?? visible[0]?.items[0];
  const solid = layers.filter(layer => !layer.deep && !layer.chest).length;

  useEffect(() => { search.current?.focus(); }, []);
  useEffect(() => {
    function closeOnEscape(event: globalThis.KeyboardEvent) { if (event.key === "Escape") { event.stopPropagation(); onClose(); } }
    window.addEventListener("keydown", closeOnEscape, true);
    return () => window.removeEventListener("keydown", closeOnEscape, true);
  }, [onClose]);
  useEffect(() => { document.querySelector(".vault-layers .ore-chip[aria-pressed='true']")?.scrollIntoView({ block: "center" }); }, []);

  function stratum(layer: typeof visible[number], index: number) {
    const buried = layer.deep && !text && !dug.includes(layer.key);
    return <section key={layer.key} className={`stratum ${layer.chest ? "chest" : material(layer.depth, solid, layer.deep)}`} style={{ animationDelay: `${Math.min(index, 12) * 45}ms` }}>
      <header>{layer.chest && !prism ? <><Chest /><span className="sr-only">{layer.label}</span></> : <span>{layer.label}</span>}<small>{layer.items.length}</small></header>
      {buried
        ? <button type="button" className="dig-button" onClick={() => setDug(current => [...current, layer.key])}>{prism ? <><Icon name="chevron" size={16} />Показать версии</> : <><Pickaxe />Копать глубже</>}</button>
        : <div className="ore-vein">{layer.items.map(item => <button type="button" key={item.value} className={`ore-chip ${item.marked ? "mined" : ""}`} aria-pressed={item.value === value} title={item.hint} onClick={() => onPick(item.value)}>{item.label}{item.hint && <small>{item.hint}</small>}</button>)}</div>}
    </section>;
  }
  // Chests stand on the surface: they stay in view while the player digs through the ground below.
  const chests = visible.filter(layer => layer.chest);
  const ground = visible.filter(layer => !layer.chest);

  return createPortal(<div className="vault-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="vault" role="dialog" aria-modal="true" aria-label={title}>
      <div className="vault-head">
        <h2>{title}</h2>
        <label className="vault-search"><Icon name="search" size={16} /><input ref={search} value={query} onChange={event => setQuery(event.target.value)} onKeyDown={event => { if (event.key === "Enter" && first) onPick(first.value); }} placeholder="Поиск" aria-label={`Поиск: ${title}`} /></label>
        <button type="button" className="icon-button" aria-label="Закрыть" onClick={onClose}><Icon name="close" size={18} /></button>
      </div>
      {filters}
      {chests.length > 0 && <div className="vault-surface">{chests.map(stratum)}</div>}
      <div className="vault-sky" aria-hidden="true" />
      <div className="vault-layers">
        {ground.map((layer, index) => stratum(layer, index + chests.length))}
        {!visible.length && <p className="vault-empty">Здесь ничего не нашлось</p>}
      </div>
    </div>
  </div>, document.body);
}

/** Memory as a row of glowing cells, one per gigabyte: click or drag along it. */
export function MemoryBar({ value, onChange, min = 2048, max = 16384, step = 1024, recommended, disabled = false }: { value: number; onChange?: (value: number) => void; min?: number; max?: number; step?: number; recommended?: number | null; disabled?: boolean }) {
  const cells = Array.from({ length: (max - min) / step + 1 }, (_, index) => min + index * step);
  const dragging = useRef(false);
  const readOnly = disabled || !onChange;
  function set(next: number) { if (!readOnly) onChange!(Math.min(max, Math.max(min, next))); }
  function fromPointer(event: PointerEvent<HTMLDivElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    const index = Math.floor((event.clientX - box.left) / box.width * cells.length);
    set(cells[Math.min(cells.length - 1, Math.max(0, index))]);
  }
  return <div className={`ram-bar ${readOnly ? "read-only" : ""}`} role="slider" tabIndex={readOnly ? -1 : 0} aria-label="Память для игры" aria-valuemin={min / 1024} aria-valuemax={max / 1024} aria-valuenow={value / 1024} aria-valuetext={`${value / 1024} ГБ`} aria-readonly={readOnly}
    onKeyDown={event => {
      if (event.key === "ArrowRight" || event.key === "ArrowUp") { event.preventDefault(); set(value + step); }
      if (event.key === "ArrowLeft" || event.key === "ArrowDown") { event.preventDefault(); set(value - step); }
      if (event.key === "Home") set(min);
      if (event.key === "End") set(max);
    }}
    onPointerDown={event => { if (readOnly) return; dragging.current = true; event.currentTarget.setPointerCapture(event.pointerId); fromPointer(event); }}
    onPointerMove={event => { if (dragging.current) fromPointer(event); }}
    onPointerUp={() => { dragging.current = false; }} onPointerCancel={() => { dragging.current = false; }}>
    {cells.map((cell, index) => <span key={cell} className={`ram-cell ${cell <= value ? "on" : ""} ${cell === recommended ? "recommended" : ""}`} style={{ animationDelay: `${index * 40}ms` }}><small>{cell / 1024}</small></span>)}
  </div>;
}

/** A large on/off tile, used where several independent options can be switched together. */
export function ChoiceTile({ checked, onToggle, title, note, radio = false, disabled = false }: { checked: boolean; onToggle: () => void; title: ReactNode; note?: ReactNode; radio?: boolean; disabled?: boolean }) {
  return <button type="button" className="choice-tile" role={radio ? "radio" : "switch"} aria-checked={checked} disabled={disabled} onClick={onToggle}>
    <span className="choice-rune" aria-hidden="true" />
    <span className="choice-text"><strong>{title}</strong>{note && <small>{note}</small>}</span>
  </button>;
}
