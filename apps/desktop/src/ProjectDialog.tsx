import { useModLibrary } from "./ModLibrary";
import { useState, useEffect, type FormEvent } from "react";
import {
  launcherApi,
  loaderName,
  readError,
  type ContentDetails,
  type ContentFile,
  type ContentProject,
  type Instance,
  type LoaderType,
} from "./api";
import { BlockIcon, Hotbar, VaultPicker } from "./Pickers";
import { fitsInstance, nativeFirst, sortedFiles, fileLayers, newestFirst } from "./catalogFiles";
import {
  assetSlot,
  instanceSlot,
  formatDownloads,
  genreNames,
  providerLabel,
  isAsset,
  type AssetTarget,
} from "./catalogLabels";
import { Icon } from "./Icon";
import { RichText } from "./RichText";
import packageIcon from "./assets/icons/package.png";

type ProjectDialogProps = {
  project: ContentProject;
  instances: Instance[];
  assetTargets: AssetTarget[];
  preferredTargetId: string;
  /** The catalog's version filter: a pack's files for it come first. */
  packVersion: string;
  packLoader: LoaderType | "";
  isLocked: (id: string) => boolean;
  isAdded: (instance?: Instance) => boolean;
  onClose: () => void;
  onInstall: (id: string, fileId: string) => void;
};

/** A project's page as in TLauncher: pictures and the author's description above the version to install. */
export function ProjectDialog({
  project,
  instances,
  assetTargets,
  preferredTargetId,
  packVersion,
  packLoader,
  isLocked,
  isAdded,
  onClose,
  onInstall,
}: ProjectDialogProps) {
  const mod = project.kind === "MOD";
  const asset = isAsset(project.kind);
  const pack = project.kind === "MODPACK";
  const targets = instances.filter(
    (instance) => instance.state === "READY" && instance.loader.loaderType !== "VANILLA",
  );
  const [targetId, setTargetId] = useState(preferredTargetId || (asset ? assetTargets[0]?.id : targets[0]?.id) || "");
  const target = targets.find((instance) => instance.id === targetId);
  const assetTarget = assetTargets.find((item) => item.id === targetId);
  const [details, setDetails] = useState<ContentDetails | null>(null);
  const [detailsFailed, setDetailsFailed] = useState(false);
  const [shot, setShot] = useState<number | null>(null);
  const [files, setFiles] = useState<ContentFile[]>([]);
  const [fileId, setFileId] = useState("");
  const [loading, setLoading] = useState(true);
  const locked = isLocked(targetId);
  const [error, setError] = useState("");
  const [retry, setRetry] = useState(0);
  const selected = files.find((file) => file.fileId === fileId);
  const library = useModLibrary(mod ? target : undefined);
  const installed = mod && (isAdded(target) || !!library.find(project));
  const gallery = details?.gallery ?? [];
  const versions = newestFirst(details?.minecraftVersions ?? []);
  const updated = details?.updatedAt ? new Date(details.updatedAt).toLocaleDateString("ru-RU") : null;
  const base = project.provider === "modrinth" ? "https://modrinth.com" : "https://www.curseforge.com";

  useEffect(() => {
    function keys(event: KeyboardEvent) {
      if (event.key === "Escape") {
        if (shot !== null) setShot(null);
        else onClose();
      } else if (shot !== null && gallery.length > 1 && (event.key === "ArrowRight" || event.key === "ArrowLeft"))
        setShot((shot + (event.key === "ArrowRight" ? 1 : gallery.length - 1)) % gallery.length);
    }
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [onClose, shot, gallery.length]);

  useEffect(() => {
    let active = true;
    launcherApi
      .contentDetails(project.provider, project.projectId)
      .then((result) => {
        if (active) setDetails(result);
      })
      .catch(() => {
        if (active) setDetailsFailed(true);
      });
    return () => {
      active = false;
    };
  }, [project.provider, project.projectId]);

  useEffect(() => {
    let active = true;
    setFiles([]);
    setFileId("");
    setError("");
    setLoading(true);
    if (installed || (mod && !target) || (asset && !assetTarget)) {
      setLoading(false);
      return;
    }
    const versionFilter = mod ? target!.minecraftVersion : pack ? packVersion || null : null;
    // The core widens Quilt to Fabric on each site; Modrinth without the filter also lists plugins.
    const loaderFilter = mod ? target!.loader.loaderType : pack ? packLoader || null : null;
    launcherApi
      .contentFiles(project.provider, project.projectId, versionFilter, loaderFilter)
      .then((available) => {
        if (!active) return;
        // Resource packs and maps keep working across versions, so files for the chosen one just come first.
        const compatible = mod
          ? nativeFirst(sortedFiles(available.filter((file) => fitsInstance(file, target!))), target!.loader.loaderType)
          : asset
            ? sortedFiles(available).sort(
                (a, b) =>
                  Number(b.minecraftVersions.includes(assetTarget!.minecraftVersion)) -
                  Number(a.minecraftVersions.includes(assetTarget!.minecraftVersion)),
              )
            : sortedFiles(
                available.filter(
                  (file) =>
                    (!packVersion || file.minecraftVersions.includes(packVersion)) &&
                    (!packLoader || !file.loaders.length || file.loaders.includes(packLoader)),
                ),
              );
        setFiles(compatible);
        setFileId(compatible[0]?.fileId ?? "");
      })
      .catch((reason) => {
        if (active) setError(readError(reason));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [
    project.provider,
    project.projectId,
    installed,
    mod,
    asset,
    pack,
    packVersion,
    packLoader,
    targetId,
    target?.minecraftVersion,
    target?.loader.loaderType,
    assetTarget?.minecraftVersion,
    retry,
  ]);

  function install(event: FormEvent) {
    event.preventDefault();
    if (selected && !locked && !installed && !loading && (!mod || target) && (!asset || assetTarget))
      onInstall(targetId, selected.fileId);
  }

  const image = shot === null ? null : gallery[shot];
  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="create-modal project-page"
        role="dialog"
        aria-modal="true"
        aria-labelledby="project-title"
      >
        <header className="project-head">
          <span className="project-icon">
            {project.iconUrl ? (
              <img src={project.iconUrl} alt="" />
            ) : (
              <img className="cover-placeholder" src={packageIcon} alt="" />
            )}
          </span>
          <div className="project-heading">
            <h2 id="project-title">{project.name}</h2>
            <p className="project-meta">
              {[details?.authors.slice(0, 3).join(", "), `↓ ${formatDownloads.format(project.downloadCount)}`, updated]
                .filter(Boolean)
                .join(" · ")}
            </p>
            <div className="card-badges">
              {details?.categories.map((id) => (
                <span className="badge genre-badge" key={id}>
                  <BlockIcon kind={id} size={13} />
                  {genreNames[id]}
                </span>
              ))}
              {details?.loaders.map((item) => (
                <span className="badge" key={item}>
                  {loaderName(item)}
                </span>
              ))}
              {versions.length > 0 && (
                <span className="badge" title={versions.join(", ")}>
                  {versions.slice(0, 3).join(" · ")}
                  {versions.length > 3 ? ` +${versions.length - 3}` : ""}
                </span>
              )}
            </div>
          </div>
          <button className="icon-button" aria-label="Закрыть" onClick={onClose}>
            <Icon name="close" size={18} />
          </button>
        </header>
        <div className="project-body">
          {gallery.length > 0 && (
            <div className="project-gallery">
              {gallery.map((item, index) => (
                <button
                  type="button"
                  key={item.url}
                  className="project-thumb"
                  title={item.title}
                  onClick={() => setShot(index)}
                >
                  <img src={item.thumbnailUrl ?? item.url} alt={item.title} loading="lazy" />
                </button>
              ))}
            </div>
          )}
          {details?.descriptionHtml ? (
            <RichText html={details.descriptionHtml} base={base} />
          ) : (
            <p className="project-summary">{details || detailsFailed ? project.summary : "Загружаем описание…"}</p>
          )}
        </div>
        <form className="project-install" onSubmit={install}>
          {mod && targets.length > 0 && (
            <Hotbar
              label="Установить в сборку"
              className="target-bar"
              value={targetId}
              onChange={setTargetId}
              slots={targets.map(instanceSlot)}
            />
          )}
          {asset && assetTargets.length > 0 && (
            <Hotbar
              label="Установить в"
              className="target-bar"
              value={targetId}
              onChange={setTargetId}
              slots={assetTargets.map(assetSlot)}
            />
          )}
          {mod && targets.length === 0 && <p className="settings-footnote">Нет сборок с модами.</p>}
          {!installed && project.distributionAllowed === false && (
            <p className="settings-footnote">
              Автор запретил загрузку через лаунчеры. Кнопка «Добавить» попробует Modrinth.
            </p>
          )}
          {error && (
            <div className="curseforge-error" role="alert">
              {error}
              {!files.length && (
                <button type="button" className="catalog-link" onClick={() => setRetry((value) => value + 1)}>
                  Повторить
                </button>
              )}
            </div>
          )}
          <div className="project-install-row">
            {!installed && (
              <VaultPicker
                label="Версия"
                value={fileId}
                disabled={loading || !files.length}
                placeholder={loading ? "Загружаем…" : "Нет совместимых версий"}
                onChange={setFileId}
                layers={fileLayers(files)}
              />
            )}
            {project.projectUrl && (
              <button
                type="button"
                className="secondary-button"
                onClick={() => void launcherApi.openLink(project.projectUrl!)}
              >
                {providerLabel(project.provider)} ↗
              </button>
            )}
            <button
              className={installed ? "primary-button mod-is-installed" : "primary-button"}
              type="submit"
              disabled={
                locked || loading || !selected || Boolean(installed) || (mod && !target) || (asset && !assetTarget)
              }
            >
              {installed ? "✓ Добавлено" : mod ? "Добавить" : "Установить"}
            </button>
          </div>
        </form>
      </div>
      {image && (
        <div
          className="project-lightbox"
          role="dialog"
          aria-label={image.title || project.name}
          onMouseDown={() => setShot(null)}
        >
          <img src={image.url} alt={image.title} />
          {image.title && <span>{image.title}</span>}
          {gallery.length > 1 && (
            <>
              <button
                type="button"
                className="lightbox-step previous"
                aria-label="Предыдущий снимок"
                onMouseDown={(event) => {
                  event.stopPropagation();
                  setShot((shot! + gallery.length - 1) % gallery.length);
                }}
              >
                <Icon name="arrow" size={22} />
              </button>
              <button
                type="button"
                className="lightbox-step next"
                aria-label="Следующий снимок"
                onMouseDown={(event) => {
                  event.stopPropagation();
                  setShot((shot! + 1) % gallery.length);
                }}
              >
                <Icon name="arrow" size={22} />
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
}
