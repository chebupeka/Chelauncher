import type { ContentFile, Instance, LoaderType } from "./api";
import type { VaultLayer } from "./Pickers";

/** Mirrors the core: only CurseForge leaves files untagged, a Modrinth file without a mod loader is a plugin or datapack. */
export function fitsInstance(file: ContentFile, target: Instance) {
  const loader = target.loader.loaderType;
  return (
    file.minecraftVersions.includes(target.minecraftVersion) &&
    ((file.provider === "curseforge" && !file.loaders.length) ||
      file.loaders.includes(loader) ||
      (loader === "QUILT" && file.loaders.includes("FABRIC")))
  );
}

export function fileLayers(files: ContentFile[]): VaultLayer[] {
  const channels: [ContentFile["channel"], string][] = [
    ["RELEASE", "Релизы"],
    ["BETA", "Беты"],
    ["ALPHA", "Альфы"],
  ];
  return channels
    .map(([channel, label], index) => ({
      key: channel,
      label,
      deep: index > 0,
      items: files
        .filter((file) => file.channel === channel)
        .map((file) => ({
          value: file.fileId,
          label: file.displayName,
          hint: file.minecraftVersions.slice(0, 3).join(", "),
        })),
    }))
    .filter((layer) => layer.items.length);
}

export function sortedFiles(files: ContentFile[]) {
  const rank = { RELEASE: 0, BETA: 1, ALPHA: 2 };
  // CurseForge ids grow over time; Modrinth already lists newest first, so keep its order.
  return files
    .map((file, index) => ({ file, index }))
    .sort(
      (a, b) =>
        rank[a.file.channel] - rank[b.file.channel] ||
        (Number(b.file.fileId) || 0) - (Number(a.file.fileId) || 0) ||
        a.index - b.index,
    )
    .map((item) => item.file);
}

/** Mirrors the core: on Quilt the Quilt build of a release goes before its Fabric build. */
export function nativeFirst(files: ContentFile[], loader: LoaderType) {
  if (loader !== "QUILT") return files;
  const words = (name: string) =>
    name
      .toLocaleLowerCase()
      .split(/[^\p{L}\p{N}]+/u)
      .filter((word) => word && !["fabric", "quilt", "forge", "neoforge"].includes(word))
      .join(" ");
  const release = (file: ContentFile) => `${words(file.filename)}|${words(file.displayName)}`;
  const result: ContentFile[] = [];
  for (const file of files) {
    if (result.includes(file)) continue;
    const key = release(file);
    // Names without a version number tell nothing about the release.
    const twin =
      !file.loaders.includes("QUILT") && /\d/.test(key)
        ? files.find(
            (other) =>
              !result.includes(other) &&
              other.loaders.includes("QUILT") &&
              other.channel === file.channel &&
              release(other) === key,
          )
        : undefined;
    if (twin) result.push(twin);
    result.push(file);
  }
  return result;
}

/** Release versions without duplicates, newest first. */
export function newestFirst(versions: string[]) {
  const parts = (value: string) => value.split(".").map(Number);
  return [...new Set(versions.filter((value) => /^\d+(\.\d+){1,2}$/.test(value)))].sort((a, b) => {
    const [left, right] = [parts(a), parts(b)];
    for (let index = 0; index < 3; index++) {
      const delta = (right[index] ?? 0) - (left[index] ?? 0);
      if (delta) return delta;
    }
    return 0;
  });
}
