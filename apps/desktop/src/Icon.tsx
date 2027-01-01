import { InkIcon } from "./prism/Glyph";
import { useAppearance } from "./prism/appearance";

export type IconName =
  | "home"
  | "grid"
  | "settings"
  | "play"
  | "plus"
  | "download"
  | "search"
  | "more"
  | "chevron"
  | "cube"
  | "layers"
  | "list"
  | "close"
  | "minimize"
  | "maximize"
  | "check"
  | "user"
  | "puzzle"
  | "monitor"
  | "palette"
  | "arrow"
  | "sparkles"
  | "folder"
  | "wrench"
  | "bolt"
  | "clock"
  | "trash"
  | "copy"
  | "clipboard"
  | "scissors"
  | "select"
  | "offline"
  | "globe"
  | "lan"
  | "pin"
  | "friends";

// All edges sit on the same 16 × 16 grid, including the cutouts in outlined icons.
const paths: Record<IconName, string> = {
  play: "M3 1h2v1h2v1h2v1h2v1h2v1h2v4h-2v1h-2v1H9v1H7v1H5v1H3z",
  grid: "M1 1h6v6H1z M3 3h2v2H3z M9 1h6v6H9z M11 3h2v2h-2z M1 9h6v6H1z M3 11h2v2H3z M9 9h6v6H9z M11 11h2v2h-2z",
  settings: "M6 0h4v2h2V1h2v1h1v2h-1v2h2v4h-2v2h1v2h-1v1h-2v-1h-2v2H6v-2H4v1H2v-1H1v-2h1v-2H0V6h2V4H1V2h1V1h2v1h2z M6 4h4v1h1v1h1v4h-1v1h-1v1H6v-1H5v-1H4V6h1V5h1z M7 7h2v2H7z",
  sparkles: "M6 0h2v3h1v1h1v1h3v2h-3v1H9v1H8v3H6V9H5V8H4V7H1V5h3V4h1V3h1z M11 10h2v2h2v1h-2v2h-2v-2H9v-1h2z M13 0h2v2h-2z",
  friends: "M4 1h4v1h1v5H8v1H4V7H3V2h1z M10 2h3v1h1v4h-1v1h-3z M3 9h6v1h2v1h1v4H0v-4h1v-1h2z M11 9h3v1h1v1h1v4h-3v-5h-2z",
  user: "M5 1h6v1h1v5h-1v1H5V7H4V2h1z M6 3h4v3H6z M4 9h8v1h2v1h1v4H1v-4h1v-1h2z M5 11h6v1h2v1H3v-1h2z",
  download: "M7 1h2v6h2V6h2v2h-1v1h-1v1h-1v1H9v1H7v-1H6v-1H5V9H4V8H3V6h2v1h2z M1 11h2v2h10v-2h2v4H1z",
  plus: "M7 2h2v5h5v2H9v5H7V9H2V7h5z",
  close: "M2 2h2v1h1v1h1v1h1v1h2V5h1V4h1V3h1V2h2v2h-1v1h-1v1h-1v1h-1v2h1v1h1v1h1v1h1v2h-2v-1h-1v-1h-1v-1H9v-1H7v1H6v1H5v1H4v1H2v-2h1v-1h1v-1h1V9h1V7H5V6H4V5H3V4H2z",
  minimize: "M2 8h12v2H2z",
  maximize: "M1 2h14v12H1z M3 5h10v7H3z",
  search: "M4 1h5v1h2v2h1v5h-1v1h1v1h1v1h1v1h1v2h-2v-1h-1v-1h-1v-1h-1v-1H9v1H4v-1H2V9H1V4h1V2h2z M4 3h5v1h1v5H9v1H4V9H3V4h1z",
  more: "M1 6h3v3H1z M6 6h3v3H6z M11 6h3v3h-3z",
  list: "M1 2h3v3H1z M6 2h9v2H6z M1 7h3v3H1z M6 7h9v2H6z M1 12h3v3H1z M6 12h9v2H6z",
  chevron: "M2 5h2v1h1v1h1v1h1v1h2V8h1V7h1V6h1V5h2v2h-1v1h-1v1h-1v1h-1v1H9v1H7v-1H6v-1H5V9H4V8H3V7H2z",
  arrow: "M8 2h2v1h1v1h1v1h1v1h1v1h1v2h-1v1h-1v1h-1v1h-1v1h-1v1H8v-2h1v-1h1v-1h1V9H1V7h10V6h-1V5H9V4H8z",
  check: "M13 3h2v2h-1v1h-1v1h-1v1h-1v1h-1v1H9v1H8v1H7v1H5v-1H4v-1H3v-1H2V9H1V7h2v1h1v1h1v1h2V9h1V8h1V7h1V6h1V5h1V4h1z",
  pin: "M3 1h10v2h-1v5h1v1h1v2H9v4H7v-4H2V9h1V8h1V3H3z",
  home: "M7 1h2v1h1v1h1v1h1v1h1v1h1v1h1v2h-2v6H9v-5H7v5H3V9H1V7h1V6h1V5h1V4h1V3h1V2h1z",
  monitor: "M1 1h14v11H9v1h3v2H4v-2h3v-1H1z M3 3h10v7H3z",
  cube: "M7 0h2v1h2v1h2v1h2v10h-2v1h-2v1H9v1H7v-1H5v-1H3v-1H1V3h2V2h2V1h2z M7 2h2v1h2v1h1v1H9v1H7V5H4V4h1V3h2z M3 6h2v1h2v6H5v-1H3z M13 6h-2v1H9v6h2v-1h2z",
  layers: "M7 0h2v1h2v1h2v1h2v2h-2v1h-2v1H9v1H7V7H5V6H3V5H1V3h2V2h2V1h2z M1 7h2v1h2v1h2v1h2V9h2V8h2V7h2v2h-2v1h-2v1H9v1H7v-1H5v-1H3V9H1z M1 11h2v1h2v1h2v1h2v-1h2v-1h2v-1h2v2h-2v1h-2v1H9v1H7v-1H5v-1H3v-1H1z",
  puzzle: "M6 0h3v1h1v2h4v4h-2v1h-1v2h1v1h2v4H9v-2H8v-1H6v1H5v2H1v-5h2V9h1V7H3V6H1V3h4V1h1z",
  folder: "M1 2h6v1h1v1h7v10H1z M3 6h10v6H3z",
  wrench: "M9 1h4v1h-1v1h-1v1h-1v2h2V5h1V4h1V3h1v5h-1v1h-1v1H9v1H8v1H7v1H6v1H5v1H1v-4h1v-1h1V9h1V8h1V7h1V4h1V2h2z M3 12h2v1H3z",
  bolt: "M8 0h4v2h-1v2h-1v2h4v2h-1v1h-1v1h-1v1h-1v1H9v1H8v1H7v1H6v1H4v-3h1v-3H2V8h1V7h1V6h1V5h1V4h1V2h1z",
  clock: "M5 1h6v1h2v1h1v2h1v6h-1v2h-1v1h-2v1H5v-1H3v-1H2v-2H1V5h1V3h1V2h2z M5 3h6v1h1v1h1v6h-1v1h-1v1H5v-1H4v-1H3V5h1V4h1z M7 4h2v4h2v2H7z",
  trash: "M5 1h6v2h4v2H1V3h4z M3 6h10v9H3z M5 7h1v6H5z M10 7h1v6h-1z",
  copy: "M1 1h10v3H9V3H3v6h1v2H1z M5 5h10v10H5z M7 7h6v6H7z",
  clipboard: "M5 1h6v2h3v12H2V3h3z M4 5h1v1h6V5h1v8H4z",
  scissors: "M1 1h5v4h1v1h1v1h1V6h1V5h1V4h1V3h1V2h2v2h-1v1h-1v1h-1v1h-1v2h1v1h1v1h1v1h1v2h-2v-1h-1v-1h-1v-1h-1v-1H9V9H8v1H7v1H6v4H1v-5h4V9h1V7H5V6H1z M2 2h2v2H2z M2 12h2v2H2z",
  select: "M1 1h5v2H3v3H1z M10 1h5v5h-2V3h-3z M1 10h2v3h3v2H1z M13 10h2v5h-5v-2h3z M5 5h6v6H5z",
  palette: "M5 1h6v1h2v1h1v2h1v4h-1v1h-4v1H9v1h1v3H5v-1H3v-1H2v-2H1V5h1V3h1V2h2z M3 7h2v2H3z M6 3h2v2H6z M10 4h2v2h-2z M5 11h2v2H5z",
  lan: "M5 1h6v5H9v2h5v3h1v4H9v-4h3v-1H4v1h3v4H1v-4h1V8h5V6H5z M7 3h2v1H7z",
  globe: "M5 1h6v1h2v1h1v2h1v6h-1v2h-1v1h-2v1H5v-1H3v-1H2v-2H1V5h1V3h1V2h2z M5 3h1v1H5v3H3V5h1V4h1z M10 3h1v1h1v1h1v2h-2V4h-1z M7 3h2v4H7z M3 9h2v3h1v1H5v-1H4v-1H3z M11 9h2v2h-1v1h-1v1h-1v-1h1z M7 9h2v4H7z",
  offline: "M1 1h2v1h1v1h1v1h1v1h1v1h1v1h1v1h1v1h1v1h1v1h1v1h1v1h1v2h-2v-1h-1v-1h-1v-1h-1v-1H9v-1H8V9H7V8H6V7H5V6H4V5H3V4H2V3H1z M7 2h5v1h2v1h2v2h-2V5h-2V4H9z M0 4h2v2H0z M2 7h2v2H2z M4 10h2v2H4z M7 12h2v2H7z M11 6h2v2h-2z",
};

const cutouts: Partial<Record<IconName, string>> = {
  play: "M5 4v8h2v-1h2v-1h2V9h2V7h-2V6H9V5H7V4z",
  pin: "M6 3h4v5h1v1H5V8h1z",
};

export function Icon({ name, size = 20, fill = false }: { name: IconName; size?: number; fill?: boolean }) {
  const { prism } = useAppearance();
  if (prism) return <InkIcon name={name} size={size} fill={fill} />;
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      shapeRendering="crispEdges"
      fill="currentColor"
      fillRule="evenodd"
      aria-hidden="true"
    >
      <path d={fill || !cutouts[name] ? paths[name] : `${paths[name]} ${cutouts[name]}`} />
    </svg>
  );
}
