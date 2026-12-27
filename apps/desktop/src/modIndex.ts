import type { ContentProject, InstalledMod, ModPreview } from "./api";

export type ModFilter = "all" | "active" | "disabled" | "libraries";
export type ModOrder = "newest" | "name" | "source";
export type LibraryMod = {
  key: string;
  name: string;
  filename: string;
  version: string;
  source: "Modrinth" | "CurseForge" | "Локальный";
  enabled: boolean;
  icon: string | null;
  record?: InstalledMod;
  preview?: ModPreview;
  dependencies: string[];
  dependants: string[];
  search: string;
};

/** Same suffix rules as the installer's planner::title_without_loaders. */
export function projectTitle(title: string) {
  let name = title.trim();
  for (;;) {
    const suffix = name.match(/(?:\(([^()]*)\)|\[([^\[\]]*)\])$/u);
    if (!suffix?.index) break;
    const words = (suffix[1] ?? suffix[2]).toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
    const loader = (s: string) => ["fabric", "forge", "neoforge", "quilt"].includes(s);
    if (!words.some(loader) || !words.every(s => loader(s) || s === "and" || s === "neo")) break;
    const rest = name.slice(0, suffix.index).trimEnd();
    if (!rest) break;
    name = rest;
  }
  return name;
}

const fold = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
export const projectNameKey = (name: string) => fold(projectTitle(name));

function fallbackName(filename: string) {
  return filename.replace(/\.jar(?:\.disabled)?$/i, "").replace(/[-_](?:mc)?\d+\.\d+.*$/i, "").replace(/[_-]+/g, " ") || filename;
}

/** The list also includes recognizable JARs dropped into the folder manually.
 * Only manifest-owned files may be changed by the launcher.
 */
export function libraryMods(records: InstalledMod[], previews: ModPreview[]): LibraryMod[] {
  const local = new Map<string, ModPreview>();
  for (const preview of previews) {
    const file = preview.filename.toLowerCase();
    if (!local.has(file) || preview.enabled) local.set(file, preview);
  }
  const rows: LibraryMod[] = [];
  function add(filename: string, preview?: ModPreview, record?: InstalledMod) {
    const name = projectTitle(record?.projectName || preview?.name || record?.displayName || fallbackName(filename));
    const version = preview?.version || record?.version || "";
    const source = record?.modrinthProjectId ? "Modrinth" : record?.projectId != null ? "CurseForge" : "Локальный";
    rows.push({
      key: record?.id || "file:" + filename, filename, name, source,
      enabled: record?.enabled ?? preview?.enabled ?? true,
      version, icon: preview?.iconUrl ?? null, record, preview,
      dependencies: [], dependants: [],
      search: [name, record?.displayName, preview?.name, filename, version, source, ...(preview?.modIds ?? [])]
        .filter(Boolean).map(s => fold(s!)).join(" "),
    });
  }
  for (const record of records) {
    const filename = record.filename.toLowerCase();
    add(record.filename, local.get(filename), record);
    local.delete(filename);
  }
  for (const preview of local.values()) add(preview.filename, preview);
  const owners = new Map<string, string>();
  const byKey = new Map(rows.map(row => [row.key, row]));
  for (const row of rows) {
    for (const id of row.preview?.provides ?? []) if (!owners.has(id) || row.enabled) owners.set(id, row.key);
  }
  for (const row of rows) {
    for (const id of row.preview?.modIds ?? []) if (!owners.has(id) || row.enabled) owners.set(id, row.key);
  }
  for (const row of rows) {
    const links = new Set(row.record?.requiredDependencies ?? []);
    for (const need of row.preview?.requires ?? []) {
      const match = owners.get(need);
      if (match) links.add(match);
    }
    for (const key of links) {
      const other = byKey.get(key);
      if (!other || key === row.key) continue;
      row.dependencies.push(key);
      other.dependants.push(row.key);
    }
  }
  return rows;
}

/** Provider ids take precedence. Cross-site matches also use the project title
 * and the exact declared mod id, never a partial match on a filename.
 */
export function installedIndex(rows: LibraryMod[]) {
  const keys = new Map<string, LibraryMod>();
  const put = (prefix: string, key: string, row: LibraryMod) => {
    if (key && (!keys.has(prefix + key) || row.enabled)) keys.set(prefix + key, row);
  };
  for (const row of rows) {
    const mod = row.record;
    if (mod?.projectId != null) put("curseforge:", String(mod.projectId), row);
    if (mod?.modrinthProjectId) put("modrinth:", mod.modrinthProjectId, row);
    if (mod?.projectName) put("name:", projectNameKey(mod.projectName), row);
    if (row.preview?.name) put("name:", projectNameKey(row.preview.name), row);
    if (!mod?.projectName && mod?.displayName) put("name:", projectNameKey(mod.displayName), row);
    for (const id of row.preview?.modIds ?? []) put("id:", fold(id), row);
  }
  return (item: Pick<ContentProject, "provider" | "projectId" | "name" | "projectUrl">) => {
    const project = keys.get(item.provider + ":" + item.projectId);
    if (project) return project;
    const name = projectNameKey(item.name);
    const slug = item.projectUrl?.split(/[?#]/)[0].match(/\/(?:mc-mods|mod)\/([\w-]+)\/?$/i)?.[1];
    return keys.get("name:" + name) ?? keys.get("id:" + name) ?? (slug ? keys.get("id:" + fold(slug)) : undefined);
  };
}

export function isLibrary(mod: LibraryMod) {
  return mod.dependants.length > 0;
}

const collate = new Intl.Collator("ru", { numeric: true, sensitivity: "base" });
export function filterLibrary(rows: LibraryMod[], text: string, filter: ModFilter, order: ModOrder) {
  const terms = text.trim().split(/\s+/).map(fold).filter(Boolean);
  const results = rows.filter(row =>
    (filter === "all" || (filter === "active" && row.enabled) || (filter === "disabled" && !row.enabled)
      || (filter === "libraries" && isLibrary(row))) && terms.every(term => row.search.includes(term)));
  if (order === "newest") return results.reverse();
  return results.sort((a, b) => (order === "source" ? collate.compare(a.source, b.source) : 0) || collate.compare(a.name, b.name));
}
