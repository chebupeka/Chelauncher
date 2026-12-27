import {
  loaderName,
  type Instance,
  type GameTarget,
  type ContentCategory,
  type ContentProject,
  type ContentKind,
  type LoaderType,
} from "./api";
import { BlockIcon, type Slot } from "./Pickers";

export type AssetTarget = {
  id: string;
  label: string;
  target: GameTarget;
  minecraftVersion: string;
  loader: LoaderType;
};

export const genreNames: Record<ContentCategory, string> = {
  TECH: "Индустрия",
  MAGIC: "Магия",
  ADVENTURE: "Приключения",
  EXPLORATION: "Исследование",
  SCI_FI: "Фантастика",
  QUESTS: "Квесты",
  SKYBLOCK: "Скайблок",
  HARDCORE: "Хардкор",
  EXPERT: "Экспертные",
  HORROR: "Хоррор",
  COMBAT: "PvP",
  MULTIPLAYER: "Мультиплеер",
  VANILLA_PLUS: "Ванилла+",
  LIGHTWEIGHT: "Лёгкие",
  KITCHEN_SINK: "Огромные",
  MINI_GAME: "Мини-игры",
  WORLD_GEN: "Мир и биомы",
  MOBS: "Мобы",
  EQUIPMENT: "Снаряжение",
  STORAGE: "Хранение",
  FOOD: "Еда и фермы",
  UTILITY: "Удобство",
  OPTIMIZATION: "Оптимизация",
  DECORATION: "Декор",
  MAPS: "Карты и HUD",
  TRANSPORT: "Транспорт",
  REDSTONE: "Редстоун",
  CREATE: "Create",
  LIBRARY: "Библиотеки",
};
export const providerLabel = (provider: ContentProject["provider"]) =>
  provider === "modrinth" ? "Modrinth" : "CurseForge";
export const isAsset = (kind: ContentKind) => kind === "RESOURCE_PACK" || kind === "SHADER_PACK" || kind === "WORLD";
export const formatDownloads = new Intl.NumberFormat("ru-RU", { notation: "compact" });
export const instanceSlot = (instance: Instance): Slot<string> => ({
  value: instance.id,
  label: (
    <>
      <b>{instance.displayName}</b>
      <small>
        {loaderName(instance.loader.loaderType)} {instance.minecraftVersion}
      </small>
    </>
  ),
  art: <BlockIcon kind={instance.loader.loaderType} />,
});
export const assetSlot = (item: AssetTarget): Slot<string> => ({
  value: item.id,
  label: (
    <>
      <b>{item.id === "quick" ? "Быстрый запуск" : item.label.split(" · ")[0]}</b>
      <small>
        {item.loader === "VANILLA" ? "Minecraft" : loaderName(item.loader)} {item.minecraftVersion}
      </small>
    </>
  ),
  art: <BlockIcon kind={item.loader} />,
});
