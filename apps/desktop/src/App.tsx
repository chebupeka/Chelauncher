import { FormEvent, useEffect, useState } from "react";
import {
  launcherApi,
  type ContentKind,
  type ContentProject,
  type Instance,
  type MinecraftVersion,
  type Profile,
} from "./api";

type Page = "instances" | "catalog" | "settings";

export function App() {
  const [page, setPage] = useState<Page>("instances");
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [nickname, setNickname] = useState("");
  const [creatingInstance, setCreatingInstance] = useState(false);
  const [instanceName, setInstanceName] = useState("");
  const [instanceDirectory, setInstanceDirectory] = useState("");
  const [instanceVersion, setInstanceVersion] = useState("");
  const [curseforgeConfigured, setCurseforgeConfigured] = useState(false);
  const [catalogKind, setCatalogKind] = useState<ContentKind>("MODPACK");
  const [catalogQuery, setCatalogQuery] = useState("");
  const [catalogResults, setCatalogResults] = useState<ContentProject[]>([]);
  const [catalogBusy, setCatalogBusy] = useState(false);
  const [message, setMessage] = useState("Загрузка локального состояния…");

  useEffect(() => {
    Promise.all([
      launcherApi.profiles(),
      launcherApi.instances(),
      launcherApi.versions(),
      launcherApi.curseforgeConfigured(),
    ])
      .then(([loadedProfiles, loadedInstances, loadedVersions, hasCurseforge]) => {
        setProfiles(loadedProfiles);
        setInstances(loadedInstances);
        setVersions(loadedVersions.filter((version) => version.releaseType === "release"));
        setInstanceVersion(loadedVersions.find((version) => version.releaseType === "release")?.id ?? "");
        setCurseforgeConfigured(hasCurseforge);
        setMessage("Готово");
      })
      .catch((error: unknown) => setMessage(readError(error)));
  }, []);

  async function createProfile(event: FormEvent) {
    event.preventDefault();
    try {
      const profile = await launcherApi.createOfflineProfile(nickname);
      setProfiles((current) => [...current.filter((item) => item.profileId !== profile.profileId), profile]);
      setNickname("");
      setMessage(`Профиль ${profile.nickname} сохранён`);
    } catch (error) {
      setMessage(readError(error));
    }
  }

  async function createVanillaInstance(event: FormEvent) {
    event.preventDefault();
    try {
      const instance = await launcherApi.createVanillaInstance(instanceName, instanceDirectory, instanceVersion);
      setInstances((current) => [...current, instance]);
      setInstanceName("");
      setInstanceDirectory("");
      setCreatingInstance(false);
      setMessage(`Сборка ${instance.displayName} создана`);
    } catch (error) {
      setMessage(readError(error));
    }
  }

  async function searchCatalog(event: FormEvent) {
    event.preventDefault();
    setCatalogBusy(true);
    try {
      const result = await launcherApi.searchCurseforge(catalogKind, catalogQuery);
      setCatalogResults(result.items);
      setMessage(`CurseForge: найдено ${result.totalCount.toLocaleString("ru-RU")}`);
    } catch (error) {
      setMessage(readError(error));
    } finally {
      setCatalogBusy(false);
    }
  }

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand"><span className="brand-mark">C</span><span>Chelauncher</span></div>
        <nav aria-label="Основная навигация">
          <NavButton active={page === "instances"} onClick={() => setPage("instances")}>Сборки</NavButton>
          <NavButton active={page === "catalog"} onClick={() => setPage("catalog")}>Каталог</NavButton>
          <NavButton active={page === "settings"} onClick={() => setPage("settings")}>Настройки</NavButton>
        </nav>
        <div className="profile-summary">
          <span className="avatar">{profiles[0]?.nickname.slice(0, 1).toUpperCase() ?? "?"}</span>
          <span>{profiles[0]?.nickname ?? "Нет профиля"}</span>
        </div>
      </aside>

      <main>
        <header className="topbar">
          <div>
            <p className="eyebrow">Minecraft launcher</p>
            <h1>{page === "instances" ? "Сборки" : page === "catalog" ? "Каталог" : "Настройки"}</h1>
          </div>
          <span className="status">{message}</span>
        </header>

        {page === "instances" && (
          <section className="content-grid">
            <div className="panel wide">
              <div className="panel-heading"><h2>Ваши сборки</h2><button className="primary" onClick={() => setCreatingInstance((value) => !value)}>Создать сборку</button></div>
              {creatingInstance && (
                <form className="instance-wizard" onSubmit={createVanillaInstance}>
                  <div><label htmlFor="instance-name">Название</label><input id="instance-name" value={instanceName} onChange={(event) => setInstanceName(event.target.value)} required /></div>
                  <div><label htmlFor="instance-directory">Имя папки</label><input id="instance-directory" value={instanceDirectory} onChange={(event) => setInstanceDirectory(event.target.value)} placeholder="MyPack" pattern="[^\\/:*?&quot;&lt;&gt;|]+" required /></div>
                  <div><label htmlFor="instance-version">Minecraft</label><select id="instance-version" value={instanceVersion} onChange={(event) => setInstanceVersion(event.target.value)} required>{versions.map((version) => <option value={version.id} key={version.id}>{version.id}</option>)}</select></div>
                  <div><label>Loader</label><input value="Vanilla" readOnly /></div>
                  <button className="primary" type="submit">Создать</button>
                </form>
              )}
              {instances.length === 0 ? (
                <div className="empty"><div className="cube">▦</div><h3>Пока нет сборок</h3><p>Следующий vertical slice добавит мастер Vanilla instance и установку игры.</p></div>
              ) : instances.map((instance) => (
                <article className="instance" key={instance.id}>
                  <div><h3>{instance.displayName}</h3><p>Minecraft {instance.minecraftVersion} · {instance.loader.loaderType}</p></div>
                  <button className="primary">Играть</button>
                </article>
              ))}
            </div>
            <div className="panel">
              <h2>Offline-профиль</h2>
              <p className="muted">Идентичность сохраняется между запусками.</p>
              <form onSubmit={createProfile}>
                <label htmlFor="nickname">Никнейм</label>
                <input id="nickname" value={nickname} onChange={(event) => setNickname(event.target.value)} placeholder="Alex_123" minLength={3} maxLength={16} />
                <button className="primary full" type="submit">Сохранить профиль</button>
              </form>
            </div>
          </section>
        )}

        {page === "catalog" && (
          <section className="panel">
            <div className="panel-heading">
              <div><h2>CurseForge</h2><p className="muted">Modpacks и моды через официальный API.</p></div>
              <span className={curseforgeConfigured ? "badge" : "badge warning"}>
                {curseforgeConfigured ? "API подключён" : "Нужен API key"}
              </span>
            </div>
            <div className="segmented" aria-label="Тип контента">
              <button className={catalogKind === "MODPACK" ? "selected" : ""} onClick={() => setCatalogKind("MODPACK")}>Modpacks</button>
              <button className={catalogKind === "MOD" ? "selected" : ""} onClick={() => setCatalogKind("MOD")}>Mods</button>
            </div>
            <form className="catalog-search" onSubmit={searchCatalog}>
              <input value={catalogQuery} onChange={(event) => setCatalogQuery(event.target.value)} placeholder="Название проекта" disabled={!curseforgeConfigured} />
              <button className="primary" type="submit" disabled={!curseforgeConfigured || catalogBusy}>{catalogBusy ? "Поиск…" : "Найти"}</button>
            </form>
            {!curseforgeConfigured && <p className="notice">Задайте <code>CHELAUNCHER_CURSEFORGE_API_KEY</code> перед запуском. Ключ не сохраняется в instance и не выводится в лог.</p>}
            <div className="catalog-list">
              {catalogResults.map((project) => (
                <article className="catalog-card" key={project.projectId}>
                  <div className="project-icon">{project.iconUrl ? <img src={project.iconUrl} alt="" /> : project.name.slice(0, 1)}</div>
                  <div><h3>{project.name}</h3><p>{project.summary}</p><span>{project.downloadCount.toLocaleString("ru-RU")} загрузок</span></div>
                </article>
              ))}
            </div>
          </section>
        )}

        {page === "settings" && (
          <section className="content-grid">
            <div className="panel"><h2>Память</h2><p className="metric">4 GB</p><input aria-label="Максимальная память" type="range" min="2" max="16" defaultValue="4" disabled /></div>
            <div className="panel"><h2>Версии Minecraft</h2><p className="metric">{versions.length}</p><p className="muted">Релизы получены из официального manifest, без хардкода.</p></div>
          </section>
        )}
      </main>
    </div>
  );
}

function NavButton({ active, onClick, children }: { active: boolean; onClick: () => void; children: string }) {
  return <button className={active ? "nav active" : "nav"} onClick={onClick}>{children}</button>;
}

function readError(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (typeof error === "object" && error !== null && "technicalDetails" in error) {
    return String(error.technicalDetails);
  }
  return "Неизвестная ошибка";
}
