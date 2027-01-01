import { useEffect, useState } from "react";
import { type Accent, themes, palette, readCards, toggleCard } from "./personalization";
import { Icon } from "./Icon";
import { useAppearance } from "./prism/appearance";
function read(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function write(key: string, data: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(data));
  } catch {
    /* In-memory settings remain useful. */
  }
}
const colorKey = "chelauncher.accent.v1";
export function savedTheme(): Accent {
  try {
    const next = JSON.parse(read(colorKey) || "null");
    if (next && (next.id === "custom" || themes.some(([id]) => id === next.id)) && /^#[\da-f]{6}$/i.test(next.custom))
      return next;
  } catch {
    /* Reset invalid entries. */
  }
  return { id: "season", custom: "#73dbc4" };
}
export function applyTheme(theme: Accent) {
  const color = theme.id === "custom" ? theme.custom : themes.find(([id]) => id === theme.id)?.[2];
  const el = document.documentElement;
  for (const [key, value] of Object.entries(palette(color || ""))) {
    if (color) el.style.setProperty(key, value);
    else el.style.removeProperty(key);
  }
  el.dataset.theme = theme.id;
}
export function Colors() {
  const [theme, set] = useState(savedTheme);
  const { prism } = useAppearance();
  const choices = themes.map(([id, label, color]) =>
    id === "season" && prism ? [id, "Лунный белый", "#fffcf0"] : [id, label, color],
  );
  function choose(id: string, custom = theme.custom) {
    const next = { id, custom };
    set(next);
    applyTheme(next);
    write(colorKey, next);
  }
  return (
    <section className="settings-card color-card">
      <div>
        <h2>Цвет лаунчера</h2>
        <span>{choices.find(([id]) => theme.id === id)?.[1] ?? "Свой цвет"}</span>
      </div>
      <div role="group" aria-label="Цвет лаунчера" className="dye-row">
        {choices.map(([id, label, color]) => (
          <button
            type="button"
            className="dye"
            key={id}
            title={label}
            aria-label={label}
            aria-pressed={theme.id === id}
            onClick={() => choose(id)}
          >
            <span style={{ backgroundColor: color || undefined }}>
              {theme.id === id && <Icon name="check" size={18} />}
            </span>
          </button>
        ))}
        <label className="dye custom" title="Свой цвет" data-active={theme.id === "custom"}>
          <span style={{ backgroundColor: theme.custom }}>
            <Icon name="palette" size={18} />
          </span>
          <input
            type="color"
            aria-label="Свой цвет"
            value={theme.custom}
            onClick={() => choose("custom")}
            onChange={(e) => choose("custom", e.target.value)}
          />
        </label>
      </div>
    </section>
  );
}
export function useCards(profileId?: string) {
  const key = "chelauncher.packCards.v1." + (profileId || "default");
  const [cache, setCache] = useState(() => ({ key, value: readCards(read(key)) }));
  const value = cache.key === key ? cache.value : readCards(read(key));
  useEffect(() => {
    setCache({ key, value: readCards(read(key)) });
  }, [key]);
  function update(cards: typeof value) {
    write(key, cards);
    setCache({ key, value: cards });
  }
  return {
    ...value,
    pin: (id: string) => update(toggleCard(value, id)),
    playedNow: (id: string) => {
      if (id === "quick" || id === "repair") return;
      const now = readCards(read(key));
      const next = { ...now, played: { ...now.played, [id]: Date.now() } };
      write(key, next);
      setCache((prev) => (prev.key === key ? { key, value: next } : prev));
    },
  };
}
