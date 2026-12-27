import { useEffect, useMemo, useState } from "react";
import {
  loaderName,
  type ContentCategory,
  type ContentKind,
  type ContentProject,
  type Instance,
  type LoaderType,
  type MinecraftVersion,
} from "./api";
import { BlockIcon, Hotbar, VaultPicker, loaderSlots, versionLayers } from "./Pickers";
import { parseChoice } from "./QuickPlay";
import { Icon } from "./Icon";
import { ModWorkspace, useModLibrary } from "./ModLibrary";
import { installedEngine } from "./boostRules";
import { ProjectDialog } from "./ProjectDialog";
import { assetSlot, genreNames, isAsset, type AssetTarget } from "./catalogLabels";
import { useCatalogSearch } from "./useCatalogSearch";
import { useCatalogInstall, type CatalogActions } from "./useCatalogInstall";
import { CatalogResults } from "./CatalogResults";
type CatalogProps = CatalogActions & {
  configured: boolean;
  instances: Instance[];
  versions: MinecraftVersion[];
  targetId: string | null;
  initialQuery?: string | null;
  initialKind?: ContentKind | null;
  onCreate: () => void;
  onBack: () => void;
};

const tabs: { kind: ContentKind; label: string }[] = [
  { kind: "MODPACK", label: "Сборки" },
  { kind: "MOD", label: "Моды" },
  { kind: "RESOURCE_PACK", label: "Ресурспаки" },
  { kind: "SHADER_PACK", label: "Шейдеры" },
  { kind: "WORLD", label: "Карты" },
];
function quickTarget(): AssetTarget | null {
  try {
    const stored = localStorage.getItem("chelauncher.minecraftVersion");
    if (!stored) return null;
    const { version, loader } = parseChoice(stored);
    return {
      id: "quick",
      label: `Быстрый запуск · ${loader === "VANILLA" ? "Minecraft" : loaderName(loader)} ${version}`,
      target: { minecraftVersion: version, loaderType: loader },
      minecraftVersion: version,
      loader,
    };
  } catch {
    return null;
  }
}

export function CurseForgeCatalog(props: CatalogProps) {
  const {
    configured,
    offline,
    instances,
    versions,
    targetId: initialTargetId,
    initialQuery,
    initialKind,
    onCreate,
    onBack,
    onChanged,
    onPendingChange,
  } = props;
  const targets = instances.filter(
    (instance) => instance.state === "READY" && instance.loader.loaderType !== "VANILLA",
  );
  const [targetId, setTargetId] = useState(initialTargetId ?? targets[0]?.id ?? "");
  const target = targets.find((instance) => instance.id === targetId);
  const quick = useMemo(quickTarget, []);
  const assetTargets: AssetTarget[] = [
    ...instances
      .filter((instance) => instance.state === "READY")
      .map((instance) => ({
        id: instance.id,
        label: `${instance.displayName} · ${instance.minecraftVersion} · ${loaderName(instance.loader.loaderType)}`,
        target: { instanceId: instance.id },
        minecraftVersion: instance.minecraftVersion,
        loader: instance.loader.loaderType,
      })),
    ...(quick ? [quick] : []),
  ];
  const [assetTargetId, setAssetTargetId] = useState(initialTargetId ?? assetTargets[0]?.id ?? "");
  const assetTarget = assetTargets.find((item) => item.id === assetTargetId);
  const [pickedKind, setKind] = useState<ContentKind>(
    initialKind ?? (initialTargetId || initialQuery || !configured ? "MOD" : "MODPACK"),
  );
  const kind = offline ? "MOD" : pickedKind;
  const [localMods, setLocalMods] = useState(Boolean(initialTargetId && !initialQuery && target?.managedMods.length));
  const local = kind === "MOD" && (offline || localMods);
  const library = useModLibrary(kind === "MOD" ? target : undefined);
  useEffect(() => {
    if (!target && targets.length) setTargetId(targets[0].id);
    if (!assetTarget && assetTargets.length) setAssetTargetId(assetTargets[0].id);
  }, [instances, targetId, assetTargetId]);
  const [project, setProject] = useState<ContentProject | null>(null);
  const listing = useCatalogSearch(kind, local, initialQuery, target, assetTarget);
  const {
    text,
    setText,
    setQuery,
    version,
    setVersion,
    loader,
    setLoader,
    genre,
    setGenre,
    genres,
    chooseGenre,
    page,
    setPage,
    busy,
    search,
  } = listing;
  const actions = useCatalogInstall(props, targets, targetId, assetTargets, version, loader, setProject);
  const { addedTo, pendingFor, locked, install, modsLocked, modBusy, changeMod } = actions;
  function changeKind(next: ContentKind, nextQuery = "") {
    if (next === "MOD") setLocalMods(false);
    setKind(next);
    setPage(0);
    setGenre("");
    setProject(null);
    setText(nextQuery);
    setQuery(nextQuery);
  }
  const placeholder = {
    MODPACK: "Поиск по сборкам…",
    MOD: "Поиск по модам…",
    RESOURCE_PACK: "Поиск по ресурспакам…",
    SHADER_PACK: "Поиск по шейдерам…",
    WORLD: "Поиск по картам…",
  }[kind];
  const resultsView = (
    <CatalogResults
      kind={kind}
      target={target}
      assetTarget={assetTarget}
      setProject={setProject}
      listing={listing}
      actions={actions}
      library={library}
    />
  );
  const shortcuts: Array<ContentCategory | ""> = ["", "OPTIMIZATION", "UTILITY", "WORLD_GEN", "LIBRARY"];
  return (
    <div className={"page-scroll catalog-page" + (kind === "MOD" ? " mods-open" : "")}>
      <div className="catalog-content">
        <Hotbar
          label="Категории каталога"
          className="catalog-kinds"
          value={kind}
          onChange={(next) => changeKind(next)}
          slots={tabs.map((tab) => ({
            value: tab.kind,
            label: tab.label,
            disabled: offline && tab.kind !== "MOD",
            art: <BlockIcon kind={tab.kind} />,
          }))}
        />
        {kind === "MOD" ? (
          <ModWorkspace
            target={target}
            targets={targets}
            select={(id) => {
              setTargetId(id);
              setPage(0);
            }}
            back={initialTargetId ? onBack : undefined}
            create={onCreate}
            library={library}
            local={local}
            offline={offline}
            configured={configured}
            switchView={setLocalMods}
            browse={(query) => changeKind("MOD", query)}
            text={text}
            setText={setText}
            submit={() => search()}
            locked={modsLocked}
            busyId={modBusy}
            page={page}
            events={{ changed: onChanged, pending: onPendingChange }}
            change={changeMod}
            catalogFilters={
              <div className="mod-local-filters mod-genre-filters">
                <div className="mod-pills" role="group" aria-label="Популярные категории">
                  {shortcuts.map((id) => (
                    <button key={id} onClick={() => chooseGenre(id)} aria-pressed={id === genre}>
                      {id && <BlockIcon kind={id} size={16} />}
                      {id ? genreNames[id] : "Все"}
                    </button>
                  ))}
                </div>
                <label className="mod-sort">
                  {genre && !shortcuts.includes(genre) ? genreNames[genre] : "Все категории"}
                  <Icon name="chevron" size={14} />
                  <select
                    aria-label="Категория модов"
                    value={genre}
                    onChange={(e) => chooseGenre(e.target.value as ContentCategory | "")}
                  >
                    <option value="">Все категории</option>
                    {genres.map((id) => (
                      <option value={id} key={id}>
                        {genreNames[id]}
                      </option>
                    ))}
                  </select>
                </label>
              </div>
            }
          >
            {resultsView}
          </ModWorkspace>
        ) : (
          <>
            {isAsset(kind) && (
              <section className="mod-target" data-glass>
                {assetTargets.length > 0 && (
                  <Hotbar
                    label="Куда установить"
                    className="target-bar"
                    value={assetTargetId}
                    onChange={(next) => {
                      setAssetTargetId(next);
                      setPage(0);
                    }}
                    slots={assetTargets.map(assetSlot)}
                  />
                )}
                {!assetTargets.length && (
                  <div className="mod-target-empty">
                    <span>Нет сборок и версий.</span>
                    <button className="primary-button" onClick={onCreate}>
                      + Создать сборку
                    </button>
                  </div>
                )}
              </section>
            )}
            {kind === "SHADER_PACK" &&
              assetTarget &&
              (installedEngine(instances.find((entry) => entry.id === assetTarget.id)) === "VULKAN" ? (
                <p className="settings-footnote">В сборке включён VulkanMod. Шейдеры Iris с ним несовместимы.</p>
              ) : assetTarget.loader === "VANILLA" ? (
                <p className="settings-footnote">Шейдерам нужна сборка Fabric или Quilt с модом Iris.</p>
              ) : (
                <p className="settings-footnote">
                  Нужен мод {assetTarget.loader === "FORGE" ? "Oculus" : "Iris"}.{" "}
                  <button
                    className="skin-link"
                    onClick={() => {
                      if (assetTarget.id !== "quick") setTargetId(assetTarget.id);
                      changeKind("MOD", assetTarget.loader === "FORGE" ? "Oculus" : "Iris");
                    }}
                  >
                    Найти мод
                  </button>
                </p>
              ))}
            <form className="catalog-filters" onSubmit={search}>
              <label className="catalog-search" data-glass>
                <svg
                  width="17"
                  height="17"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.7"
                  strokeLinecap="round"
                  aria-hidden="true"
                >
                  <circle cx="10.5" cy="10.5" r="6.5" />
                  <path d="m16 16 5 5" />
                </svg>
                <input
                  aria-label="Поиск по каталогу"
                  value={text}
                  onChange={(event) => setText(event.target.value)}
                  placeholder={placeholder}
                />
              </label>
              <button className="primary-button" disabled={busy} type="submit">
                Найти
              </button>
            </form>
            {kind === "MODPACK" && (
              <div className="curseforge-filters">
                <VaultPicker
                  label="Версия Minecraft"
                  value={version}
                  display={version || "Все версии"}
                  onChange={(next) => {
                    setVersion(next);
                    setPage(0);
                  }}
                  layers={[
                    { key: "any", label: "Любая", items: [{ value: "", label: "Все версии" }] },
                    ...versionLayers(versions.filter((item) => item.releaseType === "release")),
                  ]}
                />
                <Hotbar<LoaderType | "">
                  label="Загрузчик"
                  value={loader}
                  onChange={(next) => {
                    setLoader(next);
                    setPage(0);
                  }}
                  slots={[
                    { value: "", label: "Все", art: <BlockIcon kind="ALL" /> },
                    ...loaderSlots(["FABRIC", "FORGE", "NEO_FORGE", "QUILT"], loaderName),
                  ]}
                />
              </div>
            )}
            {genres.length > 0 && (
              <Hotbar<ContentCategory | "">
                label="Жанр"
                className="genre-bar"
                value={genre}
                onChange={(next) => {
                  setGenre(next);
                  setPage(0);
                }}
                slots={[
                  { value: "", label: "Все жанры", art: <BlockIcon kind="ALL" size={18} /> },
                  ...genres.map((id) => ({ value: id, label: genreNames[id], art: <BlockIcon kind={id} size={18} /> })),
                ]}
              />
            )}
            {resultsView}
          </>
        )}
      </div>
      {project && !offline && (
        <ProjectDialog
          key={`${project.provider}:${project.projectId}`}
          project={project}
          instances={instances}
          assetTargets={assetTargets}
          preferredTargetId={isAsset(project.kind) ? assetTargetId : targetId}
          packVersion={version}
          packLoader={loader}
          isAdded={(instance) => addedTo(project, instance)}
          isLocked={(id) => (project.kind !== "MODPACK" && locked(id)) || pendingFor(project, id)}
          onClose={() => setProject(null)}
          onInstall={(id, file) => void install(project, id, file)}
        />
      )}
    </div>
  );
}
