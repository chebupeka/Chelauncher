import type { IconName } from "../Icon";

// One ink weight on a 24-unit grid for the chrome, library and dialogs.
const strokes: Record<IconName, string> = {
  home: "M2 11 12 2l10 9M5 9v12h5v-6h4v6h5V9",
  grid: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  settings: "M9 3.7 10 2h4l1 2.1 2.2 1.3 2.2-.2 2 3.5-1.5 2.2v2.3l1.5 2.2-2 3.5-2.4-.2-2 1.2-1 2h-4l-1-2-2-1.2-2.4.2-2-3.5 1.5-2.2v-2.3L2.6 8.7l2-3.5 2.2.2Z M15.2 12a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 1 1 6.4 0Z",
  play: "M5 3 21 12 5 21Z",
  plus: "M3 12h18M12 3v18",
  download: "M3 16v5h18v-5M12 2v13m-5-5 5 5 5-5",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6",
  more: "M2 12h4m4 0h4m4 0h4",
  chevron: "m5 9 7 7 7-7",
  cube: "m12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10",
  layers: "m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5",
  list: "M2 5h3m3 0h14M2 12h3m3 0h14M2 19h3m3 0h14",
  close: "m5 5 14 14m0-14L5 19",
  minimize: "M4 12h16",
  maximize: "M4 4h16v16H4z",
  check: "m3 12 6 6L21 5",
  user: "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21a8 7 0 0 1 16 0",
  puzzle: "M3 7h5V5a3 3 0 0 1 6 0v2h5v5h-2a2 2 0 0 0 0 4h2v5h-6v-2a2 2 0 0 0-4 0v2H3v-6h2a2 2 0 0 0 0-4H3Z",
  monitor: "M2 4h20v13H2zM12 17v4m-5 0h10",
  palette: "M13 22a10 10 0 1 1 9-12c.5 3-1 5-5 5h-2q-3 .2-1 3t-1 4Z M5 12h2 M8 7h2 M14 7h2 M17 11h2",
  arrow: "M3 12h17m-7-7 7 7-7 7",
  sparkles: "M10 3Q10 10 18 11Q10 12 10 20Q9 12 2 11Q9 10 10 3Z M19 2v5m-2.5-2.5h5M19 16v6m-3-3h6",
  folder: "M2 5h8l2 2h10v13H2zM2 10h20",
  wrench: "M21 7a6 6 0 0 1-7.5 7.5L7 21a3 3 0 0 1-4-4l6.5-6.5A6 6 0 0 1 17 3l-4 4 4 4Z",
  bolt: "M14 2 4 14h7l-1 8 10-12h-7Z",
  clock: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 6v6l4 2",
  trash: "M3 6h18M9 6V3h6v3m-9 0 1 15h10l1-15m-8 4v7m4-7v7",
  copy: "M8 8h13v13H8zM4 15H3V3h12v2",
  clipboard: "M9 5H5v16h14V5h-4M9 3h6v4H9Z",
  scissors: "M9 6a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 8l13 13M8 16 21 3",
  select: "M3 8V3h5m8 0h5v5m0 8v5h-5m-8 0H3v-5M8 8h8v8H8z",
  offline: "M2 2l20 20M2 9l2-1M7 6q8-2 15 3M5 13l4-2m4 0 6 2M8 17q4-3 8 0M11 21h2",
  globe: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2a4 10 0 1 1 0 20 4 10 0 1 1 0-20",
  lan: "M8 3h8v6H8zM12 9v4M5 16v-3h14v3M2 16h6v5H2zm14 0h6v5h-6z",
  pin: "m9 3 12 12M11 5l-6 6-3 1 10 10 1-3 6-6M7 17l-5 5",
  friends: "M12.5 8a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0M2 20v-1a5 5 0 0 1 5-5h4a5 5 0 0 1 5 5v1m-1-16a4 4 0 0 1 0 7.7m2 2.3c3 0 5 2.5 5 5v1",
};

export function InkIcon({ name, size, fill }: { name: IconName; size: number; fill: boolean }) {
  const solid = fill && ["play", "bolt", "pin"].includes(name);
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill={solid ? "currentColor" : "none"}
      stroke="currentColor" strokeWidth={name === "more" ? 3 : 1.65} aria-hidden="true">
      <path d={strokes[name]} />
    </svg>
  );
}
