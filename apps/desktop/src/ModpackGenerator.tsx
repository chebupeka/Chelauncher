import { type FormEvent, useEffect, useRef, useState } from "react";
import { ErrorNote } from "./Panel";
import { launcherApi, readError, type AiModel, type GeneratedMod, type GeneratedModpack, type Instance, type MinecraftVersion } from "./api";
import { VaultPicker, versionLayers, type VaultLayer } from "./Pickers";
import packageIcon from "./assets/icons/package.png";

type GeneratorProps = {
  configured: boolean;
  catalogConfigured: boolean;
  versions: MinecraftVersion[];
  runningId: string | null;
  pendingMods: string[];
  instances: Instance[];
  onMessage: (text: string, kind?: "success" | "error") => void;
  onPendingChange: (key: string, active: boolean) => void;
  onInstalled: (instance: Instance) => void;
  onOpen: (id: string) => void;
};

type Progress = { done: number; total: number; current: string };
type Failure = { mod: GeneratedMod; message: string };
type Outcome = { instance: Instance; installed: number; failed: Failure[] };

const moddedVersions = ["1.21.1", "1.20.1"];

export function ModpackGenerator({ configured, catalogConfigured, versions, runningId, pendingMods, instances, onMessage, onPendingChange, onInstalled, onOpen }: GeneratorProps) {
  const releases = versions.filter(version => version.releaseType === "release");
  const [prompt, setPrompt] = useState("");
  const [version, setVersion] = useState("");
  const [chooseModel,setChooseModel] = useState(false);
  const [models, setModels] = useState<AiModel[]>([]);
  const [modelId, setModelId] = useState("");
  const [modelsError, setModelsError] = useState("");
  const [generating, setGenerating] = useState(false);
  const [pack, setPack] = useState<GeneratedModpack | null>(null);
  const [name, setName] = useState("");
  const [excluded, setExcluded] = useState<string[]>([]);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [error, setError] = useState("");
  // Ignores answers to a request the player has already cancelled or replaced.
  const request = useRef(0);
  const ready = configured && catalogConfigured;
  const chosen = pack?.mods.filter(mod => !excluded.includes(mod.project.projectId)) ?? [];
  const installing = progress !== null;
  const created = instances.find(instance => instance.id === outcome?.instance.id);
  const retryBlocked = !created || runningId === created.id || pendingMods.some(key => key.startsWith(created.id + ":"));

  // The newest release rarely has many Fabric mods yet; start from the versions modders target most.
  useEffect(() => {
    if (version || !releases[0]) return;
    setVersion(moddedVersions.find(id => releases.some(release => release.id === id)) ?? releases[0].id);
  }, [versions, version]);

  useEffect(() => {
    if (!ready || !chooseModel) return;
    let active = true;
    launcherApi.aiModels()
      .then(available => { if (active) setModels(available); })
      .catch(reason => { if (active) setModelsError(readError(reason)); });
    return () => { active = false; };
  }, [ready,chooseModel]);

  async function generate(event: FormEvent) {
    event.preventDefault();
    if (!prompt.trim() || !version || generating || installing) return;
    const id = ++request.current;
    setGenerating(true); setError(""); setPack(null); setOutcome(null); setExcluded([]);
    try {
      const result = await launcherApi.generateModpack({ prompt: prompt.trim(), minecraftVersion: version, modelId: modelId || null });
      if (id !== request.current) return;
      setPack(result); setName(result.name);
      if (!result.mods.length) setError("Ни один мод не нашёлся для этой версии. Попробуйте другую версию или модель.");
    } catch (reason) { if (id === request.current) setError(readError(reason)); }
    finally { if (id === request.current) setGenerating(false); }
  }

  function cancel() {
    request.current++;
    setGenerating(false);
    void launcherApi.cancelModpackGeneration();
  }

  function toggle(projectId: string) {
    setExcluded(current => current.includes(projectId) ? current.filter(item => item !== projectId) : [...current, projectId]);
  }

  async function install() {
    if (!pack || !chosen.length || installing) return;
    setError("");
    setProgress({ done: 0, total: chosen.length, current: "Fabric" });
    try {
      const loaders = await launcherApi.loaderVersions(pack.minecraftVersion, "FABRIC");
      const loaderVersion = loaders.find(item => item.stable)?.version ?? loaders[0]?.version;
      if (!loaderVersion) throw new Error(`Fabric пока недоступен для Minecraft ${pack.minecraftVersion}. Выберите другую версию.`);
      const instance = await launcherApi.createInstance(name.trim() || pack.name, `Pack-${crypto.randomUUID()}`, pack.minecraftVersion, "FABRIC", loaderVersion);
      onInstalled(instance);
      setOutcome(await installMods(instance, chosen, 0)); setPack(null);
    } catch (reason) { setError(readError(reason)); onMessage(readError(reason), "error"); }
    finally { setProgress(null); }
  }

  /** One at a time: later mods often share dependencies that earlier ones already brought in. */
  async function installMods(start: Instance, mods: GeneratedMod[], alreadyInstalled: number): Promise<Outcome> {
    let instance = start;
    let installed = alreadyInstalled;
    const failed: Failure[] = [];
    const key = start.id + ":generate";
    onPendingChange(key, true);
    try {
      for (const [index, mod] of mods.entries()) {
        setProgress({ done: index, total: mods.length, current: mod.project.name });
        if (instance.managedMods.some(item => String(item.projectId) === mod.project.projectId)) { installed++; continue; }
        try { instance = await launcherApi.installCurseforgeMod(instance.id, mod.project.projectId, mod.file.fileId); installed++; }
        catch (reason) { failed.push({ mod, message: installProblem(reason) }); }
      }
      onInstalled(instance);
      onMessage("«" + instance.displayName + "» · установлено " + installed + ", ошибок " + failed.length, failed.length ? "error" : "success");
      return { instance, installed, failed };
    } finally { onPendingChange(key, false); }
  }

  async function retryFailed() {
    if (!outcome?.failed.length || installing || retryBlocked) return;
    setError("");
    try { setOutcome(await installMods(created!, outcome.failed.map(item => item.mod), outcome.installed)); }
    catch (reason) { setError(readError(reason)); }
    finally { setProgress(null); }
  }

  const modelName = (id: string) => models.find(model => model.id === id)?.name ?? id;

  return <div className="page-scroll catalog-page generator-page">
    <div className="catalog-content">
      {!ready ? <div className="catalog-notice" data-glass>Генератор сейчас недоступен. Попробуйте собрать набор из каталога.</div> : <>
        <form className="generator-form" data-glass onSubmit={generate}>
          <label htmlFor="generator-prompt">Во что хочется поиграть?</label>
          <textarea id="generator-prompt" value={prompt} maxLength={2000} rows={4} disabled={generating || installing} onChange={event => setPrompt(event.target.value)} placeholder="Мир с магией, драконами и замками" />
          <div className="generator-options curseforge-filters">
            <VaultPicker label="Версия Minecraft" value={version} disabled={generating || installing} onChange={setVersion} layers={versionLayers(releases)} />
            {chooseModel ? <VaultPicker label="Модель ИИ" value={modelId} disabled={generating || installing} display={modelId ? undefined : "Авто"} onChange={setModelId} layers={modelLayers(models)} /> : <button type="button" className="panel-action" disabled={generating||installing} onClick={()=>setChooseModel(true)}>Выбрать модель</button>}
          </div>
          {modelsError && <p className="settings-footnote">Список моделей не загрузился, работает «Авто».</p>}
          <div className="generator-actions">
            <span className="settings-footnote">Описание получит ИИ. Не вводите личные данные.</span>
            {generating && <button type="button" className="secondary-button" onClick={cancel}>Отмена</button>}
            <button className="primary-button" type="submit" disabled={generating || installing || !prompt.trim() || !version}>{generating ? "Подбираем моды…" : pack ? "Подобрать заново" : "Подобрать моды"}</button>
          </div>
        </form>
        <ErrorNote message={error} />
        {pack && !generating && <section className="generator-result">
          <div className="generator-summary" data-glass>
            <label>Название сборки<input value={name} maxLength={60} disabled={installing} onChange={event => setName(event.target.value)} /></label>
            {pack.description && <p>{pack.description}</p>}
            <div className="card-badges"><span className="badge">Minecraft {pack.minecraftVersion}</span><span className="badge">Fabric</span>{chooseModel && <span className="badge">{modelName(pack.modelId)}</span>}</div>
          </div>
          <div className="catalog-section-title"><h2>Моды</h2><span>Выбрано {chosen.length} из {pack.mods.length}</span></div>
          <div className="generator-mods">{pack.mods.map(mod => {
            const off = excluded.includes(mod.project.projectId);
            return <button type="button" key={mod.project.projectId} className={`generator-mod ${off ? "excluded" : ""}`} data-glass aria-pressed={!off} disabled={installing} onClick={() => toggle(mod.project.projectId)}>
              <span className="generator-mod-icon">{mod.project.iconUrl ? <img src={mod.project.iconUrl} alt="" loading="lazy" /> : <img className="cover-placeholder" src={packageIcon} alt="" />}</span>
              <span className="generator-mod-text"><strong>{mod.project.name}</strong><small>{mod.reason || mod.project.summary}</small></span>
              <span className="generator-check" aria-hidden="true">{off ? "" : "✓"}</span>
            </button>;
          })}</div>
          {pack.unresolved.length > 0 && <details className="installed-mods" data-glass><summary>Не удалось подобрать · {pack.unresolved.length}</summary><ul>{pack.unresolved.map(item => <li key={item.name}><span>{item.name}</span><small>{item.problem}</small></li>)}</ul></details>}
          {progress && <InstallProgress progress={progress} />}
          <div className="generator-actions"><button className="primary-button" disabled={installing || !chosen.length || !name.trim()} onClick={() => void install()}>{installing ? "Установка…" : `Создать сборку · ${chosen.length}`}</button></div>
        </section>}
        {outcome && <div className="catalog-notice generator-outcome" data-glass role="status"><div><strong>Сборка «{outcome.instance.displayName}» готова</strong><span>Установлено модов: {outcome.installed}{outcome.failed.length ? `, не удалось: ${outcome.failed.length}` : ""}.</span>{outcome.failed.length > 0 && <ul className="generator-failed">{outcome.failed.map(item => <li key={item.mod.project.projectId}>{item.mod.project.name}: {item.message}</li>)}</ul>}{progress && <InstallProgress progress={progress} />}</div><div className="generator-outcome-actions">{outcome.failed.length > 0 && <button className="secondary-button" disabled={installing || retryBlocked} onClick={() => void retryFailed()}>{installing ? "Повторяем…" : `Повторить · ${outcome.failed.length}`}</button>}<button className="primary-button" disabled={installing || !created} onClick={() => onOpen(outcome.instance.id)}>К сборке</button></div></div>}
      </>}
    </div>
  </div>;
}

/** Models grouped by provider, with the automatic free choice on the surface. */
function modelLayers(models: AiModel[]): VaultLayer[] {
  const layers: VaultLayer[] = [{ key: "auto", label: "Авто", items: [{ value: "", label: "Авто", hint: "свободная бесплатная модель" }] }];
  for (const model of models.filter(item => item.id !== "openrouter/free")) {
    const provider = model.id.split("/")[0] || "Другие";
    const layer = layers.find(item => item.key === provider);
    const item = { value: model.id, label: model.name.replace(/^[^:]+:\s*/, "") };
    if (layer) layer.items.push(item);
    else layers.push({ key: provider, label: provider, items: [item] });
  }
  return layers;
}

function InstallProgress({ progress }: { progress: Progress }) {
  return <div className="generator-progress" role="status"><div><span>Устанавливаем {progress.current}</span><span>{progress.done} / {progress.total}</span></div><progress max={progress.total} value={progress.done} /></div>;
}

/** CDN hiccups are common and worth retrying; say so instead of showing a raw transport error. */
function installProblem(reason: unknown): string {
  const message = readError(reason);
  return /download failed|error sending request|external service is unavailable/i.test(message)
    ? "не скачался из-за сбоя сети. Нажмите «Повторить»."
    : message;
}
