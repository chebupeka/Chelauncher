import { type MouseEvent, type ReactNode, useState } from "react";
import { type Instance, type LoaderType, loaderName, type MinecraftVersion } from "./api";
import { Icon } from "./Icon";
import { BlockIcon } from "./Pickers";
import { type MenuEntry, useContextMenu } from "./ContextMenu";
import type { Season } from "./SeasonalScene";
import { timePlayed } from "./personalization";
import { BodyArt } from "./prism/BodyArt";
import { useAppearance } from "./prism/appearance";
import type { useCards } from "./Personalize";
import heroImage from "./assets/scenes/hero.png";
import vanillaImage from "./assets/scenes/vanilla.png";
import netherImage from "./assets/scenes/nether.png";
import winterImage from "./assets/scenes/winter.png";
import springImage from "./assets/scenes/spring.webp";
import oceanImage from "./assets/scenes/ocean.webp";
import cavesImage from "./assets/scenes/caves.webp";
import endImage from "./assets/scenes/end.webp";
import desertImage from "./assets/scenes/desert.webp";
const scenes = [heroImage, vanillaImage, netherImage, winterImage, oceanImage, cavesImage, endImage, desertImage];
/** A pack keeps its scene for life: it is picked from the id, not from the pack's place in the list. */
export function sceneFor(id: string) {
  let hash = 0;
  for (const char of id) hash = (hash * 31 + char.charCodeAt(0)) | 0;
  return scenes[Math.abs(hash) % scenes.length];
}
export const seasonWorlds: Record<Season, string> = {
  autumn: heroImage,
  winter: winterImage,
  spring: springImage,
  summer: vanillaImage,
};
const starters: { name: string; directory: string; loader: LoaderType; image: string }[] = [
  { name: "Моё приключение", directory: "MyAdventure", loader: "VANILLA", image: heroImage },
  { name: "Лесной мир", directory: "ForestWorld", loader: "FABRIC", image: vanillaImage },
  { name: "Огненный мир", directory: "FireWorld", loader: "VANILLA", image: netherImage },
  { name: "Зимняя долина", directory: "WinterValley", loader: "VANILLA", image: winterImage },
];
export type Starter = (typeof starters)[number];

export function useLibraryFilters() {
  const [instanceQuery, setInstanceQuery] = useState("");
  const [view, setView] = useState<"grid" | "list">("grid");
  return { instanceQuery, setInstanceQuery, view, setView };
}

export function Library({
  online,
  shownInstances,
  versions,
  selected,
  downloadedIds,
  filters,
  covers,
  cards,
  openImport,
  openCreate,
  openMods,
  setSelectedId,
  writing,
  launchingId,
  settingsBusy,
  launch,
  instanceMenu,
}: {
  online: boolean;
  shownInstances: Instance[];
  versions: MinecraftVersion[];
  selected?: Instance;
  downloadedIds: Set<string>;
  filters: ReturnType<typeof useLibraryFilters>;
  cards: ReturnType<typeof useCards>;
  covers: Record<string, string | null>;
  openImport: () => void;
  openCreate: (starter?: Starter) => void;
  openMods: (i: Instance) => void;
  setSelectedId: (id: string) => void;
  writing: (id: string) => boolean;
  launchingId: string | null;
  settingsBusy: boolean;
  launch: (i: Instance) => void;
  instanceMenu: (i: Instance) => MenuEntry[];
}) {
  const { instanceQuery, setInstanceQuery, view, setView } = filters;
  const { prism } = useAppearance();
  const openMenu = useContextMenu();
  const filteredInstances = shownInstances.filter((x) =>
    x.displayName.toLocaleLowerCase("ru-RU").includes(instanceQuery.toLocaleLowerCase("ru-RU")),
  );
  const filteredStarters = starters.filter((card) =>
    card.name.toLocaleLowerCase("ru-RU").includes(instanceQuery.toLocaleLowerCase("ru-RU")),
  );
  return (
    <div className="library-scroll">
      <section className="library" id="my-instances">
        <div className="library-toolbar">
          <div className="library-heading">
            <h2>
              {online ? (shownInstances.length ? "Мои сборки" : "Шаблоны сборок") : "Установленные сборки"}
              <span className="collection-count">{shownInstances.length || (online ? starters.length : 0)}</span>
            </h2>
          </div>
          <div className="toolbar-actions">
            <label className="library-search">
              <Icon name="search" size={18} />
              <input
                value={instanceQuery}
                onChange={(event) => setInstanceQuery(event.target.value)}
                placeholder="Найти сборку…"
                aria-label="Поиск по сборкам"
              />
            </label>
            <div className="view-toggle" aria-label="Вид списка">
              <button
                className={view === "grid" ? "active" : ""}
                aria-label="Плитки"
                aria-pressed={view === "grid"}
                onClick={() => setView("grid")}
              >
                <Icon name="grid" size={18} />
              </button>
              <button
                className={view === "list" ? "active" : ""}
                aria-label="Список"
                aria-pressed={view === "list"}
                onClick={() => setView("list")}
              >
                <Icon name="list" size={19} />
              </button>
            </div>
            <button
              className="secondary-button import-pack"
              title="Импорт .mrpack"
              aria-label="Импорт .mrpack"
              onClick={() => openImport()}
            >
              <Icon name="download" size={17} />
              <span>Импорт</span>
            </button>
            <button className="primary-button" aria-label="Создать сборку" disabled={!online} onClick={() => openCreate()}>
              <Icon name="plus" size={18} />
              <span>Создать<span className="create-subject"> сборку</span></span>
            </button>
          </div>
        </div>
        <div className={`instance-grid ${view === "list" ? "list-view" : ""}`}>
          {shownInstances.length
            ? filteredInstances.map((instance) => (
                <CollectionCard
                  key={instance.id}
                  name={instance.displayName}
                  pinned={cards.pins.includes(instance.id)}
                  onPin={() => cards.pin(instance.id)}
                  played={timePlayed(cards.played[instance.id])}
                  image={covers[instance.id] || sceneFor(instance.id)}
                  orbit={prism && !covers[instance.id] ? instance.id : undefined}
                  chips={<InstanceChips instance={instance} downloaded={downloadedIds.has(instance.id)} />}
                  selected={selected?.id === instance.id}
                  onSelect={() => setSelectedId(instance.id)}
                  action={launchingId === instance.id ? "Запуск…" : "Играть"}
                  disabled={settingsBusy || launchingId !== null || writing(instance.id) || instance.state !== "READY"}
                  onAction={() => {
                    setSelectedId(instance.id);
                    void launch(instance);
                  }}
                  onMods={
                    instance.state === "READY" && instance.loader.loaderType !== "VANILLA"
                      ? () => openMods(instance)
                      : undefined
                  }
                  onMenu={(event) => {
                    setSelectedId(instance.id);
                    openMenu(event, instanceMenu(instance), instance.displayName);
                  }}
                />
              ))
            : online &&
              filteredStarters.map((card) => (
                <CollectionCard
                  key={card.name}
                  name={card.name}
                  image={card.image}
                  orbit={prism ? card.directory : undefined}
                  chips={
                    <LoaderChips
                      loader={card.loader}
                      version={versions.find((version) => version.releaseType === "release")?.id ?? "Minecraft"}
                    />
                  }
                  action="Создать"
                  starter
                  onAction={() => openCreate(card)}
                  onMenu={(event) =>
                    openMenu(event, [{ label: "Создать", icon: "plus", onSelect: () => openCreate(card) }], card.name)
                  }
                />
              ))}
        </div>
        {!shownInstances.length && !online ? (
          <div className="empty-results">
            <Icon name="offline" size={25} />
            <strong>Нет установленных сборок</strong>
          </div>
        ) : (
          (shownInstances.length ? filteredInstances.length === 0 : filteredStarters.length === 0) && (
            <div className="empty-results">
              <Icon name="search" size={25} />
              <strong>Сборки не найдены</strong>
            </div>
          )
        )}
      </section>
    </div>
  );
}
/** Loader and version as small item chips instead of a line of text. */
function LoaderChips({ loader, version }: { loader: LoaderType; version: string }) {
  return (
    <div className="chips">
      <span className="chip">
        <BlockIcon kind={loader} size={15} />
        {loaderName(loader)}
      </span>
      <span className="chip mono">{version}</span>
    </div>
  );
}
/** `downloaded` is false for a pack whose game files arrive on its first launch. */
function InstanceChips({ instance, downloaded = true }: { instance: Instance; downloaded?: boolean }) {
  const modded = instance.loader.loaderType !== "VANILLA";
  return (
    <div className="chips">
      <span className="chip">
        <BlockIcon kind={instance.loader.loaderType} size={15} />
        {loaderName(instance.loader.loaderType)}
      </span>
      <span className="chip mono">{instance.minecraftVersion}</span>
      {instance.state !== "READY" && (
        <span className={`chip ${instance.state === "INSTALLING" ? "busy" : "warn"}`}>
          {stateLabel(instance.state)}
        </span>
      )}
      {instance.state === "READY" && !downloaded && (
        <span className="chip pending" title="Скачается при первом запуске">
          <Icon name="download" size={13} />
          <span className="sr-only">Не скачана</span>
        </span>
      )}
      {modded && (
        <span className="chip mono" title="Модов в сборке">
          <Icon name="puzzle" size={13} />
          <span className="sr-only">Модов: </span>
          {instance.managedMods.length}
        </span>
      )}
      {instance.overrides?.performanceFlags && (
        <span className="chip boost" title="FPS boost включён">
          <Icon name="bolt" size={13} fill />
          <span className="sr-only">FPS boost</span>
        </span>
      )}
    </div>
  );
}
/** A pack as a framed scene; clicking anywhere selects it, the play button appears on hover or selection. */
function CollectionCard({
  name,
  image,
  orbit,
  chips,
  selected = false,
  starter = false,
  pinned,
  onPin,
  played,
  action,
  disabled,
  onSelect,
  onAction,
  onMods,
  onMenu,
}: {
  name: string;
  image: string;
  orbit?: string;
  chips: ReactNode;
  selected?: boolean;
  starter?: boolean;
  pinned?: boolean;
  onPin?: () => void;
  played?: string;
  action: string;
  disabled?: boolean;
  onSelect?: () => void;
  onAction: () => void;
  onMods?: () => void;
  onMenu?: (event: MouseEvent<HTMLElement>) => void;
}) {
  function act(event: MouseEvent<HTMLButtonElement>) {
    event.stopPropagation();
    onAction();
  }
  return (
    <article
      className={`instance-card ${selected ? "selected" : ""} ${starter ? "starter-card" : ""}`}
      onContextMenu={onMenu}
    >
      {orbit ? <BodyArt seed={orbit} /> : <img className="card-art" src={image} alt="" loading="lazy" />}
      {onPin && (
        <button
          className="card-pin"
          aria-label={(pinned ? "Открепить " : "Закрепить ") + name}
          title={pinned ? "Открепить" : "Закрепить"}
          onClick={onPin}
          aria-pressed={pinned}
        >
          <Icon name="pin" size={17} fill={pinned} />
        </button>
      )}
      {!starter && onMenu && (
        <button
          className="card-menu icon-button"
          aria-label={"Меню сборки " + name}
          aria-haspopup="menu"
          title="Меню сборки"
          onClick={onMenu}
        >
          <Icon name="more" size={18} />
        </button>
      )}
      {onMods && (
        <button className="card-mods" onClick={onMods}>
          <Icon name="puzzle" size={14} />
          <span className="tip">Моды сборки</span>
        </button>
      )}
      <div className="card-body">
        <div className="card-info">
          <h3 title={name}>
            {onSelect ? (
              <button className="card-select" aria-pressed={selected} onClick={onSelect}>
                {name}
              </button>
            ) : (
              name
            )}
          </h3>
          {chips}
          {played && (
            <small className="card-played" title={"Последняя игра · " + played}>
              <Icon name="clock" size={12} />
              {played}
            </small>
          )}
        </div>
        <button className="card-launch" disabled={disabled} onClick={act}>
          <Icon name={starter ? "plus" : "play"} size={16} fill={!starter} />
          <span className="tip">{action}</span>
        </button>
      </div>
    </article>
  );
}
function stateLabel(state: Instance["state"]) {
  return state === "READY" ? "Готова" : state === "INSTALLING" ? "Установка" : "Требует проверки";
}
