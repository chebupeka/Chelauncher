import { createContext, memo, useContext, useLayoutEffect, useState, type ReactNode } from "react";
import { useTray } from "../useTray";
import { centres, loadArt, preview } from "./art";
import { diskData } from "./orbitData";
import { defaultTheme, readTheme, themeIds, themes, type Theme } from "./theme";
import forest from "../assets/scenes/vanilla.png";

type Appearance = { prism: boolean; game: boolean; theme: Theme };
const defaults: Appearance = { prism: true, game: true, theme: defaultTheme };
const key = "chelauncher.prism.v1";
function readAppearance(): Appearance {
  try {
    const saved = JSON.parse(localStorage.getItem(key) || "null");
    return { prism: saved?.prism !== false, game: saved?.game !== false, theme: readTheme(saved?.theme) };
  } catch {
    return defaults;
  }
}
const AppearanceContext = createContext({ ...defaults, change: (_next: Partial<Appearance>) => {} });
export const useAppearance = () => useContext(AppearanceContext);

export function AppearanceProvider({ children }: { children: ReactNode }) {
  const [values, set] = useState(readAppearance);
  useLayoutEffect(() => {
    document.documentElement.dataset.appearance = values.prism ? "prism" : "legacy";
    document.documentElement.dataset.prismTheme = values.theme;
  }, [values.prism, values.theme]);
  function change(update: Partial<Appearance>) {
    const next = { ...values, ...update };
    set(next);
    try {
      localStorage.setItem(key, JSON.stringify(next));
    } catch {
      // The session keeps the selected appearance even when storage is disabled.
    }
  }
  return <AppearanceContext.Provider value={{ ...values, change }}>{children}</AppearanceContext.Provider>;
}

// Small previews use the projected paths without allocating three more
// WebGL contexts. The actual plates are shared with the full-size view.
const Plate = memo(function Plate({ id }: { id: Theme }) {
  const { sky, radius } = themes[id];
  const [x,y] = centres[sky];
  const { tracks } = diskData(id);
  return (
    <i className="theme-plate" aria-hidden="true">
      <img src={preview(id)} alt="" draggable={false} />
      <svg viewBox="0 0 1672 941" fill="none">
        {[2,6].map((index,i) => {
          const { track,rate } = tracks[index];
          let d = "";
          for (let n=0;n<track.length;n+=6) {
            d += (n ? "L" : "M") + Math.round(x+radius*track[n])+" "+Math.round(y+radius*track[n+1]);
          }
          return <path key={index} d={d+"Z"} pathLength="100" stroke={i ? themes[id].star : "#fff"}
            strokeWidth={i ? 7 : 12} style={{animationDuration:1/rate+"s", animationDelay:-i*2.7+"s"}} />;
        })}
      </svg>
    </i>
  );
});

function ThemeOptions({ close }: { close?: () => void }) {
  const { theme, change } = useAppearance();
  return (
    <div className="theme-options" role="group" aria-label="Тема галактики">
      {themeIds.map(id => (
        <button key={id} type="button" aria-pressed={id === theme} data-theme={id}
          onPointerEnter={() => void loadArt([themes[id].sky])}
          onFocus={() => void loadArt([themes[id].sky])}
          onClick={() => { change({ theme: id }); close?.(); }}>
          <Plate id={id} />
          <span><b>{id}</b> {themes[id].name}</span>
        </button>
      ))}
    </div>
  );
}

export function ThemePicker() {
  const menu = useTray();
  const { theme } = useAppearance();
  return (
    <div className="theme-picker" ref={menu.ref}>
      <button type="button" className="nav-item theme-toggle" aria-label="Сменить тему"
        title={"Сменить тему · " + themes[theme].name} aria-expanded={menu.open} onClick={menu.toggle}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
          <circle cx="12" cy="12" r="7.5" />
          <path d="M5.2 11Q-.4 16.8 1.7 18Q4.7 20 15.2 13.8Q26 6.8 22 5.7Q20.2 5.1 16.7 6.4" />
        </svg>
      </button>
      {menu.open && <ThemeOptions close={() => {
        menu.close();
        menu.ref.current?.querySelector("button")?.focus({ preventScroll: true });
      }} />}
    </div>
  );
}

export function DesignPicker() {
  const { prism, theme, change } = useAppearance();
  const choices = [
    { id: "prism", name: "Призма", image: preview(theme), detail: "Галактика и полёт при запуске" },
    { id: "legacy", name: "Legacy", image: forest, detail: "Лес и боковое меню" },
  ];
  return (
    <section className="settings-card design-picker">
      <h2 id="design-title">Оформление лаунчера</h2>
      <div role="radiogroup" aria-labelledby="design-title">
        {choices.map(({ id, name, image, detail }) => (
          <label key={id} data-design={id}>
            <input type="radio" name="launcher-design" value={id} aria-label={name}
              checked={prism === (id === "prism")} onChange={() => change({ prism: id === "prism" })} />
            <img aria-hidden="true" alt="" src={image} draggable={false} />
            <span><b>{name}</b><small>{detail}</small></span>
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10l4 4 8-9" /></svg>
          </label>
        ))}
      </div>
    </section>
  );
}

export function PrismSettings() {
  const { prism, game, change } = useAppearance();
  if (!prism) return null;
  return (
    <>
      <section className="settings-card atmosphere-settings">
        <div className="settings-icon"><PrismMark /></div>
        <div>
          <h2>Галактика</h2>
          <p>Фон и цвета полёта в «Призме».</p>
        </div>
        <ThemeOptions />
      </section>
      <section className="settings-card atmosphere-settings">
        <div className="settings-icon"><Spark /></div>
        <div>
          <h2>Призма в меню Minecraft</h2>
          <p>Тёмная заставка, фон и кнопки в совместимых версиях. Лаунчер подключает мод или набор ресурсов при запуске. Твои темы сохраняют приоритет.</p>
        </div>
        <button type="button" className="toggle-switch" role="switch" aria-label="Призма в меню Minecraft"
          aria-checked={game} onClick={() => change({ game: !game })}><span /></button>
      </section>
    </>
  );
}

export function PrismMark({ size = 31 }: { size?: number }) {
  return (
    <svg className="prism-mark" width={size} height={size} viewBox="0 0 40 40" aria-hidden="true">
      <path fill="#f3f1e8" fillRule="evenodd" d="M20 0L38 33 2 35Z M20 10L30 29 10 30Z" />
      <g>
        <path fill="#ff6871" d="M0 21L18 19 40 13 40 16 19 22Z" />
        <path fill="#ffe790" d="M19 22L40 17V20L20 24Z" />
        <path fill="#58e3dd" d="M19 24L40 21V24L20 26Z" />
      </g>
    </svg>
  );
}

export function Spark() {
  return (
    <svg viewBox="0 0 28 28" width="25" height="25" aria-hidden="true">
      <path fill="currentColor" d="M14 0Q15 12 27 14 Q15 15 14 28 Q12 16 1 14 Q12 12 14 0" />
      <path fill="#ffe49a" d="M23 0L24 3 27 4 24 5 23 8 22 5 19 4 22 3Z" />
    </svg>
  );
}
