export const themes = [
  ["season", "По сезону", ""],
  ["ice", "Голубая", "#86d3ff"],
  ["emerald", "Изумрудная", "#63dea3"],
  ["amethyst", "Аметистовая", "#c5a1ff"],
  ["red", "Красная", "#ff8277"],
  ["gold", "Золотая", "#ffcf58"],
] as const;
export type Accent = { id: string; custom: string };
export function palette(hex: string) {
  const values = /^#[\da-f]{6}$/i.test(hex) ? hex : "#86d3ff";
  const rgb = [1, 3, 5].map((i) => Number.parseInt(values.slice(i, i + 2), 16));
  const mix = (v: number[], n: number, k: number) => v.map((c) => Math.round(c + (n - c) * k));
  const encode = (v: number[]) => "#" + v.map((c) => c.toString(16).padStart(2, "0")).join("");
  const brightness = (v: number[]) =>
    v.reduce(
      (sum, c, i) => sum + [0.2126, 0.7152, 0.0722][i] * (c <= 10 ? c / 3294.6 : ((c / 255 + 0.055) / 1.055) ** 2.4),
      0,
    );
  // A single colour is used for both dark-panel text and light button faces.
  let accent = rgb;
  for (let i = 1; i <= 20 && brightness(accent) < 0.39; i++) accent = mix(rgb, 255, i / 20);
  return {
    "--accent": encode(accent),
    "--accent-hi": encode(mix(accent, 255, 0.52)),
    "--accent-mid": encode(mix(accent, 0, 0.15)),
    "--accent-lo": encode(mix(accent, 0, 0.52)),
    "--accent-ink": "#09131d",
  };
}
export function timePlayed(at: number, now = Date.now()) {
  if (!Number.isFinite(at) || at <= 0 || at > now + 60_000) return "";
  const d = new Date(at),
    today = new Date(now);
  const hh = d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === today.toDateString()) return "Сегодня · " + hh;
  today.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Вчера · " + hh;
  return d.toLocaleDateString("ru-RU", {
    day: "numeric",
    month: "short",
    ...(d.getFullYear() !== new Date(now).getFullYear() ? { year: "numeric" } : {}),
  });
}
type Cards = { pins: string[]; played: Record<string, number> };
export function readCards(raw: string | null): Cards {
  try {
    const saved = JSON.parse(raw || "{}");
    return {
      pins: Array.isArray(saved.pins) ? saved.pins.filter((s: unknown) => typeof s === "string") : [],
      played: saved.played && typeof saved.played === "object" ? saved.played : {},
    };
  } catch {
    return { pins: [], played: {} };
  }
}
export function toggleCard(cards: Cards, id: string): Cards {
  return { ...cards, pins: cards.pins.includes(id) ? cards.pins.filter((x) => x !== id) : [id, ...cards.pins] };
}
export function pinnedOrder<T extends { id: string }>(items: T[], pins: string[]) {
  const rank = new Map(pins.map((id, i) => [id, i]));
  return [...items].sort((a, b) => (rank.get(a.id) ?? pins.length) - (rank.get(b.id) ?? pins.length));
}
