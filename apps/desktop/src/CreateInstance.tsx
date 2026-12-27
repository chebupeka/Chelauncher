import { useState, useEffect, type FormEvent } from "react";
import {
  type BoostOptions,
  type LoaderType,
  type LoaderVersion,
  type Instance,
  type MinecraftVersion,
  launcherApi,
  loaderName,
  readError,
} from "./api";
import { BoostOptionsPanel, saveBoostOptions } from "./FpsBoost";
import { ChoiceTile, Hotbar, VaultPicker, loaderSlots, versionLayers } from "./Pickers";
import { Icon } from "./Icon";
import type { Starter } from "./Library";

export function CreateInstance({
  request,
  versions,
  versionsLoading,
  versionsError,
  boostOptions,
  setBoostOptions,
  close,
  created,
}: {
  request?: { starter?: Starter };
  versions: MinecraftVersion[];
  versionsLoading: boolean;
  versionsError: string;
  boostOptions: BoostOptions;
  setBoostOptions: (value: BoostOptions) => void;
  close: () => void;
  created: (pack: Instance, boost?: BoostOptions) => void;
}) {
  const creating = Boolean(request);
  const [createBusy, setCreateBusy] = useState(false);
  const [createError, setCreateError] = useState("");
  const [instanceName, setInstanceName] = useState("");
  const [instanceVersion, setInstanceVersion] = useState("");
  const [loaderType, setLoaderType] = useState<LoaderType>("FABRIC");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersion[]>([]);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const [createSelection, setCreateSelection] = useState<BoostOptions | null>(null);
  const [boostOnCreate, setBoostOnCreate] = useState(true);
  useEffect(() => {
    if (!request) return;
    const { starter } = request;
    setCreateSelection(null);
    setInstanceName(starter?.name ?? "");
    setLoaderType(starter?.loader ?? "FABRIC");
    setCreateError("");
  }, [request]);
  useEffect(() => {
    setInstanceVersion(
      (current) => current || versions.find((v) => v.releaseType === "release")?.id || versions[0]?.id || "",
    );
  }, [versions]);
  useEffect(() => {
    if (!creating || !instanceVersion || loaderType === "VANILLA") {
      setLoaderVersions([]);
      setLoaderVersion("");
      setLoaderLoading(false);
      return;
    }
    let active = true;
    setLoaderVersions([]);
    setLoaderVersion("");
    setLoaderLoading(true);
    setCreateError("");
    launcherApi
      .loaderVersions(instanceVersion, loaderType)
      .then((available) => {
        if (!active) return;
        setLoaderVersions(available);
        setLoaderVersion(available.find((x) => x.stable)?.version ?? available[0]?.version ?? "");
      })
      .catch((error) => {
        if (active) setCreateError(readError(error));
      })
      .finally(() => {
        if (active) setLoaderLoading(false);
      });
    return () => {
      active = false;
    };
  }, [creating, instanceVersion, loaderType]);
  useEffect(() => {
    if (!creating) return;
    function closeOnEscape(event: KeyboardEvent) {
      if (event.key === "Escape" && !createBusy) close();
    }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [creating, createBusy]);
  async function createInstance(event: FormEvent) {
    event.preventDefault();
    if (createBusy || (loaderType !== "VANILLA" && (loaderLoading || !loaderVersion))) return;
    setCreateBusy(true);
    setCreateError("");
    try {
      const instance = await launcherApi.createInstance(
        instanceName.trim(),
        `Pack-${crypto.randomUUID()}`,
        instanceVersion,
        loaderType,
        loaderType === "VANILLA" ? null : loaderVersion,
      );
      created(instance, boostOnCreate && loaderType !== "VANILLA" ? (createSelection ?? boostOptions) : undefined);
    } catch (error) {
      setCreateError(readError(error));
    } finally {
      setCreateBusy(false);
    }
  }
  if (!creating) return null;
  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !createBusy) close();
      }}
    >
      <div className="create-modal" data-glass role="dialog" aria-modal="true" aria-labelledby="create-title">
        <div className="modal-head">
          <div>
            <h2 id="create-title">Создать сборку</h2>
          </div>
          <button className="icon-button" aria-label="Закрыть" disabled={createBusy} onClick={() => close()}>
            <Icon name="close" size={22} />
          </button>
        </div>
        <form onSubmit={createInstance} className="create-form">
          <label htmlFor="instance-name">
            Название сборки
            <input
              id="instance-name"
              value={instanceName}
              disabled={createBusy}
              onChange={(event) => setInstanceName(event.target.value)}
              placeholder="Мой мир с модами"
              required
              autoFocus
            />
          </label>
          <Hotbar
            label="Тип сборки"
            value={loaderType}
            disabled={createBusy}
            onChange={setLoaderType}
            slots={loaderSlots(["FABRIC", "FORGE", "NEO_FORGE", "QUILT", "VANILLA"], loaderName)}
          />
          <div className="form-row">
            <VaultPicker
              label="Версия Minecraft"
              layers={versionLayers(versions)}
              value={instanceVersion}
              disabled={createBusy || versionsLoading}
              placeholder={versionsLoading ? "Загружаем…" : "Выбрать"}
              onChange={setInstanceVersion}
            />
            {loaderType !== "VANILLA" && (
              <VaultPicker
                label={loaderName(loaderType)}
                title={`Версия ${loaderName(loaderType)}`}
                value={loaderVersion}
                disabled={createBusy || loaderLoading || !loaderVersions.length}
                placeholder={loaderLoading ? "Подбираем…" : "Недоступен"}
                onChange={setLoaderVersion}
                layers={[
                  {
                    key: "stable",
                    label: "Стабильные",
                    items: loaderVersions
                      .filter((item) => item.stable)
                      .map((item) => ({ value: item.version, label: item.version })),
                  },
                  {
                    key: "unstable",
                    label: "Тестовые",
                    deep: true,
                    items: loaderVersions
                      .filter((item) => !item.stable)
                      .map((item) => ({ value: item.version, label: item.version })),
                  },
                ].filter((layer) => layer.items.length)}
              />
            )}
          </div>
          {loaderType !== "VANILLA" && !loaderLoading && !loaderVersion && (
            <p className="settings-footnote">{loaderName(loaderType)} недоступен для этой версии</p>
          )}
          {(createError || versionsError) && (
            <div className="curseforge-error" role="alert">
              {createError || versionsError}
            </div>
          )}
          {loaderType !== "VANILLA" && (
            <ChoiceTile
              checked={boostOnCreate}
              disabled={createBusy}
              onToggle={() => setBoostOnCreate((value) => !value)}
              title="Сразу включить FPS boost"
            />
          )}
          {loaderType !== "VANILLA" && boostOnCreate && (
            <details className="boost-settings">
              <summary>Настроить FPS boost</summary>
              <BoostOptionsPanel
                onReady={setCreateSelection}
                version={instanceVersion}
                loader={loaderType}
                options={boostOptions}
                disabled={createBusy}
                onChange={(next) => {
                  setBoostOptions(next);
                  saveBoostOptions(next);
                }}
              />
            </details>
          )}
          <div className="modal-actions">
            <button type="button" className="secondary-button" disabled={createBusy} onClick={() => close()}>
              Отмена
            </button>
            <button
              type="submit"
              className="primary-button"
              disabled={
                createBusy ||
                versionsLoading ||
                !instanceVersion ||
                !instanceName.trim() ||
                (loaderType !== "VANILLA" && (loaderLoading || !loaderVersion))
              }
            >
              <Icon name="plus" size={19} />
              {createBusy ? "Создаём…" : "Создать сборку"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
