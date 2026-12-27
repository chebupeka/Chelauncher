import type { BoostCatalog, BoostMod, BoostOptions, Instance, InstalledMod, LoaderType, ProjectSupport, RenderEngine } from "./api";

export type Support = Map<string, ProjectSupport>;

const engines: Record<string, RenderEngine> = {
  AANobbMI: "AUTO", sk9rgfiA: "AUTO", "4ZqxOvjD": "AUTO",
  JYQhtZtO: "VULKAN", KUUY100B: "VULKAN", "4e6muK07": "VULKAN",
};

export function usesVulkanMod(mod: InstalledMod): boolean {
  if (!mod.enabled) return false;
  const name = mod.projectName?.toLowerCase().replace(/[^a-z]/g, "");
  return (!!mod.modrinthProjectId && engines[mod.modrinthProjectId] === "VULKAN") ||
    (!!name && ["vulkanmod", "vulkanmodneoforge", "vulkanmodreforged"].includes(name)) ||
    /^vulkanmod(?:[-_ ]?(?:reforged|neoforge))?(?:[-_ +.0-9]|$)/i.test(mod.filename);
}

export function installedEngine(instance?: Instance): RenderEngine | undefined {
  for (const mod of instance?.managedMods ?? []) {
    if (!mod.enabled) continue;
    const known = mod.modrinthProjectId && engines[mod.modrinthProjectId];
    if (known) return known;
    const name = mod.projectName?.toLowerCase().replace(/[^a-z]/g, "");
    if (name && ["sodium", "embeddium", "rubidium"].includes(name)) return "AUTO";
    if (usesVulkanMod(mod)) return "VULKAN";
  }
}

export function extraSlugs(engine: RenderEngine, loader: LoaderType) {
  if (engine === "VULKAN") return ["vulkanmod-extra"];
  if (loader === "FORGE") return ["rubidium-extra"];
  return loader === "NEO_FORGE" ? ["sodium-extra", "rubidium-extra"] : ["sodium-extra"];
}

export function blockedReason(item: BoostMod, engine: RenderEngine, loader: LoaderType, version: string, support?: Support) {
  if (engine === "VULKAN" && (item.vulkanIncompatible || item.coreBuild || (loader === "NEO_FORGE" && item.id === "asyncparticles")))
    return "Несовместим с VulkanMod";
  if ((item.id === "voxy" || item.id === "c2me") && loader !== "FABRIC" && loader !== "QUILT")
    return "В этом наборе доступен для Fabric и Quilt";
  const slugs = item.id === "engine-extra" ? extraSlugs(engine, loader) : item.slugs;
  if (!support || !version || !slugs?.length) return "";
  const allowedLoaders = loader === "QUILT" ? ["quilt", "fabric"] : [loader.replace("_", "").toLowerCase()];
  // Missing tags or a failed lookup are inconclusive. The installer will check the exact files.
  const possible = slugs.some(slug => {
    const project = support.get(slug);
    return !project || ((!project.game_versions.length || project.game_versions.includes(version))
      && (!project.loaders.length || project.loaders.some(value => allowedLoaders.includes(value))));
  });
  return possible ? "" : "Нет версии для " + version + " · " + (loader === "NEO_FORGE" ? "NeoForge" : loader[0] + loader.slice(1).toLowerCase());
}

export function effectiveBoostOptions(options: BoostOptions, catalog: BoostCatalog, loader: LoaderType, version: string, support?: Support): BoostOptions {
  const engine = catalog.engines.some(item => item.id === options.engine) ? options.engine : "AUTO";
  const extras = catalog.extras.filter(item => options.extras.includes(item.id)
    && !blockedReason(item, engine, loader, version, support)).map(item => item.id);
  return { engine, extras };
}
