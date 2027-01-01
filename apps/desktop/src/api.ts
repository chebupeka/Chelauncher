import { invoke } from "@tauri-apps/api/core";

export type Profile = {
  profileId: string;
  nickname: string;
  skinId: string | null;
  skinModel: SkinModel;
  createdAt: string;
};

export type MinecraftVersion = {
  id: string;
  releaseType: "release" | "snapshot" | "old_beta" | "old_alpha" | "unknown";
  releasedAt: string;
};

/** A version already on disk; it starts without downloading the game again. */
export type InstalledVersion = {
  minecraftVersion: string;
  loaderType: LoaderType;
  releaseType: MinecraftVersion["releaseType"];
  releasedAt: string | null;
  lastPlayedAt: string | null;
};

export type InstalledGames = { versions: InstalledVersion[]; instanceIds: string[] };

export type Instance = {
  id: string;
  displayName: string;
  minecraftVersion: string;
  loader: { loaderType: LoaderType; version: string | null };
  state: "READY" | "INSTALLING" | "BROKEN";
  updatedAt: string;
  managedMods: InstalledMod[];
  overrides?: { performanceFlags?: boolean; pinnedMods?: string[]; memoryMib?: number | null; javaExecutable?: string | null; extraJvmArgs?: string[] };
};

export type InstalledMod = {
  id: string;
  projectId: number | null;
  fileId: number | null;
  displayName: string;
  filename: string;
  enabled: boolean;
  version?: string | null;
  manuallyInstalled?: boolean;
  requiredDependencies?: string[];
  modrinthProjectId?: string;
  modrinthVersionId?: string;
  projectName?: string;
};

export type ModPreview = {
  sizeBytes?: number | null;
  filename: string;
  enabled: boolean;
  name: string | null;
  version: string | null;
  modIds: string[];
  provides: string[];
  requires: string[];
  iconUrl: string | null;
};

export type LoaderType = "VANILLA" | "FABRIC" | "FORGE" | "NEO_FORGE" | "QUILT";

export type LoaderVersion = {
  version: string;
  stable: boolean;
};

export type ContentKind = "MOD" | "MODPACK" | "RESOURCE_PACK" | "SHADER_PACK" | "WORLD";

export type ContentProvider = "curseforge" | "modrinth";

/** Where a pack or map goes: an instance or a quick-launch version folder. */
export type GameTarget = { instanceId: string } | { minecraftVersion: string; loaderType: LoaderType };

export type RepairReport = { checkedMods: number; downloadedBytes: number };

export type BoostReport = { instance: Instance; engine: string | null; installed: string[]; alreadyPresent: string[]; unavailable: string[]; skipped: string[]; failed: string[] };

export type RenderEngine = "AUTO" | "VULKAN";

export type BoostOptions = { engine: RenderEngine; extras: string[] };

export type BoostCatalog = { engines: { id: RenderEngine; name: string; note: string }[]; core: BoostMod[]; extras: BoostMod[] };

/** `coreBuild`: the only render core it works with; `vulkanIncompatible`: left out under VulkanMod. */
export type ProjectSupport = { slug: string; game_versions: string[]; loaders: string[] };
export type BoostMod = { slugs: string[]; id: string; name: string; note: string; coreBuild: string | null; vulkanIncompatible: boolean };

export type ContentProject = {
  provider: ContentProvider;
  projectId: string;
  kind: ContentKind;
  name: string;
  summary: string;
  iconUrl: string | null;
  projectUrl: string | null;
  downloadCount: number;
  distributionAllowed: boolean | null;
};

export type ContentCategory =
  | "TECH" | "MAGIC" | "ADVENTURE" | "EXPLORATION" | "SCI_FI" | "QUESTS" | "SKYBLOCK" | "HARDCORE" | "EXPERT" | "HORROR"
  | "COMBAT" | "MULTIPLAYER" | "VANILLA_PLUS" | "LIGHTWEIGHT" | "KITCHEN_SINK" | "MINI_GAME" | "WORLD_GEN" | "MOBS"
  | "EQUIPMENT" | "STORAGE" | "FOOD" | "UTILITY" | "OPTIMIZATION" | "DECORATION" | "MAPS" | "TRANSPORT" | "REDSTONE"
  | "CREATE" | "LIBRARY";

export type GalleryImage = { url: string; thumbnailUrl: string | null; title: string };

/** What a project's page shows beyond its catalog card. */
export type ContentDetails = {
  project: ContentProject;
  descriptionHtml: string;
  authors: string[];
  categories: ContentCategory[];
  gallery: GalleryImage[];
  minecraftVersions: string[];
  loaders: LoaderType[];
  updatedAt: string | null;
};

export type ContentPage<T> = {
  items: T[];
  page: number;
  pageSize: number;
  totalCount: number;
};

export type ContentFile = {
  provider: string;
  projectId: string;
  fileId: string;
  displayName: string;
  filename: string;
  channel: "RELEASE" | "BETA" | "ALPHA";
  minecraftVersions: string[];
  loaders: LoaderType[];
  downloadUrl: string | null;
};

export type ModUpdate = { modId: string; current: string; file: ContentFile };
export type UpdateChoice = { modId: string; current: string; fileId: string };
export type AiModel = { id: string; name: string; contextLength: number };

export type GeneratedMod = { suggestion: string; reason: string; project: ContentProject; file: ContentFile };

export type GeneratedModpack = {
  name: string;
  description: string;
  minecraftVersion: string;
  modelId: string;
  mods: GeneratedMod[];
  unresolved: { name: string; problem: string }[];
};

export type ModpackRequest = { prompt: string; minecraftVersion: string; modelId: string | null };

export function readError(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (typeof error === "object" && error !== null && "technicalDetails" in error) {
    if ("code" in error && error.code === "AuthenticationRequired") return String(error.technicalDetails).includes("OpenRouter") ? "Не удалось подключиться к генератору. Попробуйте позже." : "CurseForge сейчас недоступен. Попробуйте Modrinth.";
    return String(error.technicalDetails).replace(/^(invalid [^:]+|incompatible selection|conflict|manual action is required|external service is unavailable): /, "");
  }
  return "Неизвестная ошибка";
}

export type VanillaMode = "LEGACY" | "CJAVA";

export type FrameStats = {
  frameCount: number;
  durationMs: number;
  averageFps: number;
  p95Ms: number;
  p99Ms: number;
  over50Ms: number;
  over100Ms: number;
};

export type ProcessExit = {
  frameStats?: FrameStats | null;
  vanilla?: {
    mode: VanillaMode | null;
    renderAgent: boolean;
    lwjglFix: boolean;
    measurement: "DISABLED" | "UNAVAILABLE" | "ACTIVE";
  };
  code: number | null;
  success: boolean;
  logFile?: string | null;
  crashHint?: string | null;
  diagnosis?: { modId: string; relatedId: string | null; evidence: string; recommendation: string; canDisable: boolean } | null;
  logTail?: string[];
};

export type GameWindow = { width: number | null; height: number | null; fullscreen: boolean };

export type GlobalSettings = {
  instancesDirectory: string;
  memoryMib: number;
  memoryAuto?: boolean;
  vanillaMode?: VanillaMode;
  measureVanilla?: boolean;
  java: { mode: "AUTO" } | { mode: "CUSTOM"; executable: string };
  concurrentDownloads: number;
  checkUpdatesOnStartup: boolean;
  gameWindow?: GameWindow;
  extraJvmArgs?: string[];
};

export type LaunchOptions = { memoryAuto: boolean; memoryMib: number; gameWindow: GameWindow; extraJvmArgs: string[] };

export type LaunchStage = "MINECRAFT" | "RESOURCES" | "JAVA" | "LOADER" | "STARTING";

export type LaunchProgress = {
  running: boolean;
  opening?: boolean;
  windowVisible?: boolean;
  boot?: "java" | "loader" | "mods" | "client" | "graphics" | null;
  scene?: "intro" | "menu" | "panorama";
  stage: LaunchStage | null;
  filesPlanned: number;
  filesDone: number;
  bytesReceived: number;
};

export type SystemMemory = { totalMib: number | null; recommendedMib: number | null; vanillaMib?: [number, number, number] | null };

export type SkinModel = "CLASSIC" | "SLIM";

export const inTauri = () => Boolean((window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__);

export const launcherApi = {
  profiles: () => invoke<Profile[]>("list_profiles"),
  createOfflineProfile: (nickname: string) =>
    invoke<Profile>("create_offline_profile", { nickname }),
  versions: () => invoke<MinecraftVersion[]>("list_minecraft_versions"),
  installedGames: () => invoke<InstalledGames>("list_installed_games"),
  checkConnection: () => invoke<boolean>("check_connection"),
  instances: () => invoke<Instance[]>("list_instances"),
  createVanillaInstance: (displayName: string, directoryName: string, minecraftVersion: string) =>
    invoke<Instance>("create_vanilla_instance", { displayName, directoryName, minecraftVersion }),
  createInstance: (
    displayName: string,
    directoryName: string,
    minecraftVersion: string,
    loaderType: LoaderType,
    loaderVersion: string | null,
  ) => invoke<Instance>("create_instance", {
    displayName,
    directoryName,
    minecraftVersion,
    loaderType,
    loaderVersion,
  }),
  deleteInstance: (instanceId: string) => invoke<void>("delete_instance", { instanceId }),
  loaderVersions: (minecraftVersion: string, loaderType: LoaderType) =>
    invoke<LoaderVersion[]>("list_loader_versions", { minecraftVersion, loaderType }),
  launchInstance: (instanceId: string, profileId: string, withoutOptimizations = false, togetherSession?: string,
    prism?: boolean, prismTheme?: import("./prism/theme").Theme) =>
    invoke<ProcessExit>("launch_instance", { instanceId, profileId, withoutOptimizations,
      ...(togetherSession ? { togetherSession } : {}), prism, prismTheme }),
  launchVersion: (minecraftVersion: string, loaderType: LoaderType, profileId: string, withoutOptimizations = false,
    prism?: boolean, prismTheme?: import("./prism/theme").Theme) =>
    invoke<ProcessExit>("launch_version", { minecraftVersion, loaderType, profileId, withoutOptimizations, prism, prismTheme }),
  keepLauncherVisible: () => invoke<void>("keep_launcher_visible"),
  cancelLaunch: () => invoke<void>("cancel_launch"),
  launchProgress: (animationPending = false) => invoke<LaunchProgress>("launch_progress", { animationPending }),
  openInstanceFolder: (instanceId: string) => invoke<void>("open_instance_folder", { instanceId }),
  openVersionFolder: (minecraftVersion: string, loaderType: LoaderType) =>
    invoke<void>("open_version_folder", { minecraftVersion, loaderType }),
  openLog: (path: string) => invoke<void>("open_log", { path }),
  systemMemory: () => invoke<SystemMemory>("system_memory"),
  setVanillaOptions: (mode: VanillaMode, measure: boolean) => invoke<void>("set_vanilla_options", { mode, measure }),
  setLaunchOptions: (options: LaunchOptions) => invoke<GlobalSettings>("set_launch_options", { options }),
  modInventory: (instanceId: string) => invoke<ModPreview[]>("mod_inventory", { instanceId }),
  setModEnabled: (instanceId: string, modId: string, enabled: boolean) =>
    invoke<Instance>("set_mod_enabled", { instanceId, modId, enabled }),
  removeMod: (instanceId: string, modId: string) => invoke<Instance>("remove_mod", { instanceId, modId }),
  previewUpdates: (instanceId: string) => invoke<ModUpdate[]>("preview_mod_updates", { instanceId }),
  updateSelected: (instanceId: string, choices: UpdateChoice[]) => invoke<{instance:Instance; updated:number; skipped:string[]}>("update_selected_mods", { instanceId, choices }),
  pinMod: (instanceId: string, modId: string, pinned: boolean) => invoke<Instance>("pin_mod", {instanceId,modId,pinned}),
  batchMods: (instanceId: string, ids: string[], remove: boolean) => invoke<Instance>("batch_mods", {instanceId, ids, remove}),
  installLocalJars: (instanceId: string, files: string[]) => invoke<Instance>("install_local_jars", {instanceId, files}),
  duplicateJars: (instanceId: string) => invoke<string[][]>("duplicate_jars", {instanceId}),
  updateMods: (instanceId: string) => invoke<{ instance: Instance; updated: number; skipped: string[] }>("update_mods", { instanceId }),
  setProfileSkin: (profileId: string, png: number[], model: SkinModel) =>
    invoke<Profile>("set_profile_skin", { profileId, png, model }),
  setProfileSkinModel: (profileId: string, model: SkinModel) => invoke<Profile>("set_profile_skin_model", { profileId, model }),
  clearProfileSkin: (profileId: string) => invoke<Profile>("clear_profile_skin", { profileId }),
  getProfileSkin: (profileId: string) => invoke<number[] | null>("get_profile_skin", { profileId }),
  searchContent: (kind: ContentKind, text: string, page = 0, minecraftVersion: string | null = null, loader: LoaderType | null = null, category: ContentCategory | null = null) =>
    invoke<ContentPage<ContentProject>>("search_content", {
      query: { kind, text, minecraftVersion, loader, category, page, pageSize: 20 },
    }),
  contentDetails: (provider: ContentProvider, projectId: string) =>
    invoke<ContentDetails>("content_details", { provider, projectId }),
  openLink: (url: string) => invoke<void>("open_link", { url }),
  contentFiles: (provider: ContentProvider, projectId: string, minecraftVersion: string | null, loader: LoaderType | null) =>
    invoke<ContentFile[]>("list_content_files", { provider, projectId, minecraftVersion, loader }),
  installContentMod: (instanceId: string, provider: ContentProvider, projectId: string, fileId: string | null = null) =>
    invoke<Instance>("install_content_mod", { instanceId, provider, projectId, fileId }),
  installContentAsset: (target: GameTarget, provider: ContentProvider, projectId: string, fileId: string | null = null) =>
    invoke<string>("install_content_asset", { ...targetArgs(target), provider, projectId, fileId }),
  loaderGameVersions: (loaderType: LoaderType) => invoke<string[]>("loader_game_versions", { loaderType }),
  installFpsBoost: (instanceId: string, options: BoostOptions) => invoke<BoostReport>("install_fps_boost", { instanceId, options }),
  fpsBoostSupport: () => invoke<ProjectSupport[]>("fps_boost_support"),
  fpsBoostMods: (loaderType: LoaderType) => invoke<BoostCatalog>("fps_boost_mods", { loaderType }),
  repairGame: (target: GameTarget, profileId: string) =>
    invoke<RepairReport>("repair_game", { ...targetArgs(target), profileId }),
  settings: () => invoke<GlobalSettings>("get_settings"),
  setGlobalMemory: (memoryMib: number) =>
    invoke<GlobalSettings>("set_global_memory", { memoryMib }),
  curseforgeConfigured: () => invoke<boolean>("curseforge_configured"),
  curseforgeFiles: (projectId: string, minecraftVersion: string | null = null, loader: LoaderType | null = null) =>
    invoke<ContentFile[]>("list_curseforge_files", { projectId, minecraftVersion, loader }),
  installCurseforgeMod: (instanceId: string, projectId: string, fileId: string) =>
    invoke<Instance>("install_curseforge_mod", { instanceId, projectId, fileId }),
  installModrinthPack: (projectId:string, fileId:string) => invoke<Instance>("install_modrinth_pack", {projectId,fileId}),
  installCurseforgeModpack: (projectId: string, fileId: string, displayName: string, directoryName: string) =>
    invoke<Instance>("install_curseforge_modpack", { projectId, fileId, displayName, directoryName }),
  aiConfigured: () => invoke<boolean>("ai_configured"),
  aiModels: () => invoke<AiModel[]>("list_ai_models"),
  generateModpack: (request: ModpackRequest) => invoke<GeneratedModpack>("generate_modpack", { request }),
  cancelModpackGeneration: () => invoke<void>("cancel_modpack_generation"),
  searchCurseforge: (kind: ContentKind, text: string, page = 0, minecraftVersion: string | null = null, loader: LoaderType | null = null) =>
    invoke<ContentPage<ContentProject>>("search_curseforge", {
      query: {
        kind,
        text,
        minecraftVersion,
        loader,
        page,
        pageSize: 20,
      },
    }),
};

function targetArgs(target: GameTarget) {
  return "instanceId" in target
    ? { instanceId: target.instanceId, minecraftVersion: null, loaderType: null }
    : { instanceId: null, minecraftVersion: target.minecraftVersion, loaderType: target.loaderType };
}

/** Lowercase letters and digits, matching how the core recognizes the same project on both sites. */
export function normalizedName(name: string) {
  return name.toLocaleLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
}

export function loaderName(loader: LoaderType) {
  return loader === "VANILLA" ? "Vanilla" : loader === "FABRIC" ? "Fabric" : loader === "QUILT" ? "Quilt" : loader === "NEO_FORGE" ? "NeoForge" : "Forge";
}
