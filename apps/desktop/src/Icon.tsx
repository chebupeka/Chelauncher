import type { ReactNode } from "react";

export type IconName = "home" | "grid" | "settings" | "play" | "plus" | "download" | "search" | "more" | "chevron" | "cube" | "layers" | "list" | "close" | "minimize" | "maximize" | "check" | "user" | "puzzle" | "monitor" | "palette" | "arrow" | "sparkles" | "folder" | "wrench" | "bolt" | "clock" | "trash" | "copy" | "clipboard" | "scissors" | "select" | "offline" | "globe" | "lan";

const paths: Record<IconName, ReactNode> = {
  home: <path d="m3 10 9-7 9 7v10a1 1 0 0 1-1 1h-5v-7H9v7H4a1 1 0 0 1-1-1z"/>,
  grid: <><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><rect x="14" y="14" width="7" height="7" rx="1"/></>,
  settings: <><path d="M10 2h4l.7 2.5 2 .8 2.3-1.2 2.8 2.8-1.2 2.3.8 2L24 12l-2.6.8-.8 2 1.2 2.3-2.8 2.8-2.3-1.2-2 .8L14 22h-4l-.7-2.5-2-.8-2.3 1.2-2.8-2.8 1.2-2.3-.8-2L0 12l2.6-.8.8-2-1.2-2.3L5 4.1l2.3 1.2 2-.8z" transform="translate(1.5 1.5) scale(.875)"/><circle cx="12" cy="12" r="3"/></>,
  play: <path d="m7 4 13 8-13 8z"/>, plus: <path d="M12 4v16M4 12h16"/>,
  download: <path d="M12 3v12m-4-4 4 4 4-4M4 17v3h16v-3"/>,
  search: <><circle cx="10.8" cy="10.8" r="6.8"/><path d="m16 16 5 5"/></>,
  more: <><circle cx="5" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="19" cy="12" r="1" fill="currentColor"/></>,
  chevron: <path d="m6 9 6 6 6-6"/>, cube: <><path d="m12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5M12 12v10"/></>,
  layers: <><path d="m12 3 9 5-9 5-9-5zM3 12l9 5 9-5M3 16l9 5 9-5"/></>,
  list: <path d="M8 5h13M8 12h13M8 19h13M3 5h1M3 12h1M3 19h1"/>,
  close: <path d="M5 5 19 19M19 5 5 19"/>, minimize: <path d="M4 12h16"/>, maximize: <rect x="4" y="4" width="16" height="16" rx="1"/>,
  check: <path d="m4 12 5 5L20 6"/>, user: <><circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 3.6-6 8-6s8 2 8 6"/></>,
  puzzle: <path d="M9 3h3v3a2 2 0 1 0 4 0V3h5v6h-3a2 2 0 1 0 0 4h3v8h-6v-3a2 2 0 1 0-4 0v3H3v-7h3a2 2 0 1 0 0-4H3V3z"/>,
  monitor: <><rect x="2" y="3" width="20" height="15" rx="2"/><path d="M8 22h8M12 18v4"/></>,
  palette: <><path d="M12 2a10 10 0 1 0 0 20h2a2 2 0 0 0 1-3.7 2 2 0 0 1 1-3.8h2a4 4 0 0 0 4-4C22 5.8 17.5 2 12 2z"/><circle cx="6.5" cy="11" r="1"/><circle cx="9" cy="6" r="1"/><circle cx="15" cy="6" r="1"/></>,
  arrow: <path d="M4 12h16m-6-6 6 6-6 6"/>,
  sparkles: <path d="m12 2 1.8 6.2L20 10l-6.2 1.8L12 18l-1.8-6.2L4 10l6.2-1.8zM19 18l.6 1.4L21 20l-1.4.6L19 22l-.6-1.4L17 20l1.4-.6z"/>,
  folder: <path d="M3 6a1 1 0 0 1 1-1h5l2 2.5h9a1 1 0 0 1 1 1V19a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1z"/>,
  wrench: <path d="M14.5 3.5a5 5 0 0 0-5.6 6.7L3 16.1V21h4.9l5.9-5.9a5 5 0 0 0 6.7-5.6l-3.2 3.2-3.2-.8-.8-3.2z"/>,
  bolt: <path d="M13 2 4 14h7l-1 8 9-12h-7z"/>,
  clock: <><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></>,
  trash: <path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>,
  copy: <><rect x="8" y="8" width="12" height="12" rx="1"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/></>,
  clipboard: <><path d="M9 4H6a1 1 0 0 0-1 1v15a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V5a1 1 0 0 0-1-1h-3"/><rect x="9" y="2" width="6" height="4" rx="1"/></>,
  scissors: <><circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M8.5 7.5 20 19M8.5 16.5 20 5"/></>,
  select: <path d="M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4M10 4h4M10 20h4M4 10v4M20 10v4"/>,
  globe: <><circle cx="12" cy="12" r="10"/><ellipse cx="12" cy="12" rx="4" ry="10"/><path d="M2 12h20"/></>,
  lan: <><rect x="8" y="2" width="8" height="6" rx="1"/><path d="M12 8v5M5 16v-3h14v3"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="16" y="16" width="6" height="6" rx="1"/></>,
  offline: <><path d="M2 8.8a15 15 0 0 1 20 0M5.2 12.3a10.5 10.5 0 0 1 13.6 0M8.6 15.8a5.5 5.5 0 0 1 6.8 0M3 3l18 18"/><circle cx="12" cy="19.5" r="1" fill="currentColor"/></>,
};

export function Icon({ name, size = 20, fill = false }: { name: IconName; size?: number; fill?: boolean }) {
  return <svg width={size} height={size} viewBox="0 0 24 24" fill={fill ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{paths[name]}</svg>;
}
