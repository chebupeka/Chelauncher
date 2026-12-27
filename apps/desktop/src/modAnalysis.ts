import type { LibraryMod } from "./modIndex";

export function bytesLabel(n?: number | null) {
  if (n == null) return "—";
  const exponent = n < 1024 ? 0 : Math.min(Math.floor(Math.log(n) / Math.log(1024)), 3);
  return (
    (n / 1024 ** exponent).toLocaleString("ru-RU", { maximumFractionDigits: 1 }) +
    " " +
    ["Б", "КБ", "МБ", "ГБ"][exponent]
  );
}

export function sameIds(rows: LibraryMod[]) {
  const groups = new Map<string, Set<string>>();
  for (const row of rows)
    for (const id of row.preview?.modIds ?? []) {
      const files = groups.get(id) ?? new Set<string>();
      files.add(row.filename + (row.enabled ? "" : ".disabled"));
      groups.set(id, files);
    }
  return [...groups].filter(([, files]) => files.size > 1);
}

export type Difference = { item: LibraryMod; other?: LibraryMod; change: "left" | "right" | "changed" };
export function compareMods(left: LibraryMod[], right: LibraryMod[]): Difference[] {
  const keys = (m: LibraryMod) => [
    ...(m.preview?.modIds ?? []).map((id) => "id:" + id),
    ...(m.record?.modrinthProjectId ? ["mr:" + m.record.modrinthProjectId] : []),
    ...(m.record?.projectId != null ? ["cf:" + m.record.projectId] : []),
    "file:" + m.filename.toLowerCase(),
  ];
  const byKey = new Map<string, LibraryMod[]>();
  for (const row of right) for (const key of keys(row)) byKey.set(key, [...(byKey.get(key) ?? []), row]);
  const used = new Set<LibraryMod>();
  const result: Difference[] = [];
  for (const row of left) {
    const match = keys(row)
      .map((k) => byKey.get(k)?.find((m) => !used.has(m)))
      .find(Boolean);
    if (!match) result.push({ item: row, change: "left" });
    else {
      used.add(match);
      if (row.version !== match.version || row.enabled !== match.enabled || row.filename !== match.filename)
        result.push({ item: row, other: match, change: "changed" });
    }
  }
  for (const row of right) if (!used.has(row)) result.push({ item: row, change: "right" });
  return result;
}
