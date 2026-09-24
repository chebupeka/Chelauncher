import { invoke } from "@tauri-apps/api/core";

export type Profile = {
  profileId: string;
  nickname: string;
  skinId: string | null;
  skinModel: "CLASSIC" | "SLIM";
  createdAt: string;
};

export type MinecraftVersion = {
  id: string;
  releaseType: "release" | "snapshot" | "old_beta" | "old_alpha" | "unknown";
  releasedAt: string;
};

export type Instance = {
  id: string;
  displayName: string;
  minecraftVersion: string;
  loader: { loaderType: "VANILLA" | "FABRIC" | "FORGE" | "NEO_FORGE"; version: string | null };
  state: "READY" | "INSTALLING" | "BROKEN";
};

export type ContentKind = "MOD" | "MODPACK";

export type ContentProject = {
  provider: "curseforge";
  projectId: string;
  kind: ContentKind;
  name: string;
  summary: string;
  iconUrl: string | null;
  projectUrl: string | null;
  downloadCount: number;
  distributionAllowed: boolean | null;
};

export type ContentPage<T> = {
  items: T[];
  page: number;
  pageSize: number;
  totalCount: number;
};

export const launcherApi = {
  profiles: () => invoke<Profile[]>("list_profiles"),
  createOfflineProfile: (nickname: string) =>
    invoke<Profile>("create_offline_profile", { nickname }),
  versions: () => invoke<MinecraftVersion[]>("list_minecraft_versions"),
  instances: () => invoke<Instance[]>("list_instances"),
  createVanillaInstance: (displayName: string, directoryName: string, minecraftVersion: string) =>
    invoke<Instance>("create_vanilla_instance", { displayName, directoryName, minecraftVersion }),
  curseforgeConfigured: () => invoke<boolean>("curseforge_configured"),
  searchCurseforge: (kind: ContentKind, text: string, page = 0) =>
    invoke<ContentPage<ContentProject>>("search_curseforge", {
      query: {
        kind,
        text,
        minecraftVersion: null,
        loader: null,
        page,
        pageSize: 20,
      },
    }),
};
