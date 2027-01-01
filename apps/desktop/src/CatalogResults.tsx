import { Icon } from "./Icon";
import { launcherApi, type ContentKind, type Instance, type ContentProject } from "./api";
import { useContextMenu, type MenuEntry } from "./ContextMenu";
import { ModResult, type useModLibrary } from "./ModLibrary";
import { formatDownloads, providerLabel, isAsset, type AssetTarget } from "./catalogLabels";
import type { useCatalogSearch } from "./useCatalogSearch";
import type { useCatalogInstall } from "./useCatalogInstall";
import packageIcon from "./assets/icons/package.png";
export function CatalogResults({
  kind,
  target,
  assetTarget,
  library,
  listing,
  actions,
  setProject,
}: {
  kind: ContentKind;
  target?: Instance;
  assetTarget?: AssetTarget;
  library: ReturnType<typeof useModLibrary>;
  listing: ReturnType<typeof useCatalogSearch>;
  actions: ReturnType<typeof useCatalogInstall>;
  setProject: (project: ContentProject) => void;
}) {
  const { query, busy, error, total, results, setRefresh, page, pages, setPage } = listing;
  const { keyOf, pendingFor, locked, addedTo, install, assetsInstalled } = actions;
  const targetId = target?.id ?? "",
    assetTargetId = assetTarget?.id ?? "";
  const openMenu = useContextMenu();
  function cardMenu(item: ContentProject): MenuEntry[] {
    return [
      { label: "Описание", icon: "list", onSelect: () => setProject(item) },
      ...(item.projectUrl
        ? [
            {
              label: `На ${providerLabel(item.provider)}`,
              icon: "arrow",
              onSelect: () => void launcherApi.openLink(item.projectUrl!),
            } satisfies MenuEntry,
          ]
        : []),
    ];
  }
  return (
    <>
      <div className="catalog-section-title">
        <h2>{query ? "Результаты поиска" : "Популярное"}</h2>
        {!busy && !error && <span>{total.toLocaleString("ru-RU")} проектов</span>}
      </div>
      {error && (
        <div className="curseforge-error" role="alert">
          {error}
          <button className="catalog-link" onClick={() => setRefresh((value) => value + 1)}>
            Повторить
          </button>
        </div>
      )}
      {busy && (
        <div className="empty-results" role="status">
          Загружаем каталог…
        </div>
      )}
      {!busy && !error && results.length === 0 && <div className="empty-results">Ничего не найдено</div>}
      <div className={kind === "MOD" ? "mod-market" : "catalog-grid"}>
        {results.map((item) => {
          const id = item.kind === "MOD" ? targetId : assetTargetId;
          const key = keyOf(item, id);
          const pending = pendingFor(item, id);
          const blocked = item.kind !== "MODPACK" && (locked(id) || !(item.kind === "MOD" ? target : assetTarget));
          if (item.kind === "MOD") {
            const match = library.find(item);
            return (
              <ModResult
                key={key}
                item={item}
                match={match}
                pending={pending}
                added={!!match || addedTo(item, target)}
                blocked={blocked}
                show={() => setProject(item)}
                add={() => void install(item, id)}
                menu={(e) => openMenu(e, cardMenu(item), item.name)}
              />
            );
          }
          const installed = isAsset(item.kind) && assetsInstalled.includes(key);
          const label = installed ? "Установлен" : pending ? "Установка…" : "Установить";
          // The whole card opens the project page; its own buttons and links keep their actions.
          return (
            <article
              className="catalog-card"
              key={`${item.provider}:${item.projectId}`}
              onClick={(event) => {
                if (!(event.target as Element).closest("button, a")) setProject(item);
              }}
              onContextMenu={(event) => openMenu(event, cardMenu(item), item.name)}
            >
              <div className="catalog-cover curseforge-cover">
                {item.iconUrl ? (
                  <img src={item.iconUrl} alt="" loading="lazy" />
                ) : (
                  <img className="cover-placeholder" src={packageIcon} alt="" />
                )}
              </div>
              <div className="catalog-card-body">
                <h3 title={item.name}>
                  <button type="button" className="card-title" onClick={() => setProject(item)}>
                    {item.name}
                  </button>
                </h3>
                <p>{item.summary}</p>
                <div className="card-badges">
                  <span className="badge"><Icon name="download" size={12} />{formatDownloads.format(item.downloadCount)}</span>
                  <span className={`badge provider-${item.provider}`}>{providerLabel(item.provider)}</span>
                </div>
                <button
                  type="button"
                  className={`catalog-link mod-add-button ${installed ? "mod-is-installed" : ""}`}
                  data-installing={pending || undefined}
                  disabled={blocked || pending || installed}
                  aria-label={label + " " + item.name}
                  onClick={() => void install(item, id)}
                >
                  <Icon name={installed ? "check" : "plus"} size={14} />
                  {label}
                </button>
                {item.kind !== "MODPACK" && (
                  <button className="mod-version-link" disabled={blocked || pending} onClick={() => setProject(item)}>
                    Выбрать другую версию
                  </button>
                )}
                {item.projectUrl && (
                  <a className="curseforge-website" href={item.projectUrl} target="_blank" rel="noreferrer">
                    На {providerLabel(item.provider)} ↗
                  </a>
                )}
              </div>
            </article>
          );
        })}
      </div>
      {!busy && !error && pages > 1 && (
        <div className="curseforge-pagination">
          <button className="secondary-button" disabled={page === 0} onClick={() => setPage((value) => value - 1)}>
            Назад
          </button>
          <span>
            Страница {page + 1} из {pages}
          </span>
          <button
            className="secondary-button"
            disabled={page + 1 >= pages}
            onClick={() => setPage((value) => value + 1)}
          >
            Далее
          </button>
        </div>
      )}
    </>
  );
}
