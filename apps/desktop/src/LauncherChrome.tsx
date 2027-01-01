import { DownloadCenter } from "./DownloadCenter";
import { useState, useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { inTauri, type Profile } from "./api";
import { PlayerHead } from "./PlayerHead";
import { currentSeason, readAtmospherePreference } from "./SeasonalScene";
import { Icon, type IconName } from "./Icon";
import { useTray } from "./useTray";
import { PrismMark, Spark, ThemePicker, useAppearance } from "./prism/appearance";
export type Page = "play" | "catalog" | "generator" | "settings" | "account";
// The rail is an inventory column: digits 1–4 pick a page, like hotbar slots in the game.
// `network` pages have nothing to show offline and stay closed until the internet returns.
const allPages: { page: Page; icon: IconName; label: string; network?: boolean }[] = [
  { page: "play", icon: "play", label: "Играть" },
  { page: "catalog", icon: "grid", label: "Каталог" },
  { page: "generator", icon: "sparkles", label: "ИИ-сборка", network: true },
  { page: "settings", icon: "settings", label: "Настройки" },
];
export function useAtmosphere() {
  const [season, setSeason] = useState(currentSeason);
  const [atmosphereEnabled, setAtmosphereEnabled] = useState(readAtmospherePreference);
  useEffect(() => {
    const timer = window.setInterval(() => setSeason(currentSeason()), 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, []);
  // The accent colour follows the season, including dialogs rendered outside the app frame.
  useEffect(() => {
    document.documentElement.dataset.season = season;
  }, [season]);
  function toggleAtmosphere() {
    const next = !atmosphereEnabled;
    setAtmosphereEnabled(next);
    try {
      localStorage.setItem("chelauncher.atmosphere", next ? "on" : "off");
    } catch {
      /* The setting still works when browser storage is unavailable. */
    }
  }
  return { season, atmosphereEnabled, toggleAtmosphere };
}
const basicPages = allPages.filter((item) => item.page !== "generator");

export function NavigationRail({
  page,
  generatorEnabled,
  online,
  goTo,
  openAccount,
  openFriends,
  libraryOpen,
  toggleLibrary,
  invited,
  activeProfile,
}: {
  page: Page;
  generatorEnabled: boolean;
  online: boolean;
  goTo: (page: Page) => void;
  openAccount: () => void;
  openFriends: () => void;
  libraryOpen: boolean;
  toggleLibrary: () => void;
  invited: boolean;
  activeProfile?: Profile;
}) {
  const [picked, setPicked] = useState(false);
  const { prism } = useAppearance();
  const menu = useTray();
  const navigation = generatorEnabled ? allPages : basicPages;
  useEffect(() => {
    function pickSlot(event: KeyboardEvent) {
      const index = Number(event.key) - 1;
      if (
        event.defaultPrevented ||
        event.ctrlKey ||
        event.altKey ||
        event.metaKey ||
        !(index >= 0 && index < navigation.length) ||
        (!online && navigation[index].network)
      )
        return;
      // Typing, a focused hotbar or slider, or an open dialog keeps the digit for itself.
      if (
        (event.target as HTMLElement).closest?.(
          "input, textarea, select, [contenteditable='true'], [role='radiogroup'], [role='slider']",
        ) ||
        document.querySelector("dialog[open], [aria-modal='true']")
      )
        return;
      menu.close();
      goTo(navigation[index].page);
    }
    window.addEventListener("keydown", pickSlot);
    return () => window.removeEventListener("keydown", pickSlot);
  }, [online, goTo, navigation]);
  if (prism) {
    const home = page === "play" && !libraryOpen;
    return (
      <aside className="rail">
        <div ref={menu.ref} className="prism-navigation">
          <button type="button" className="prism-menu" aria-label="Меню лаунчера" title="Меню лаунчера"
            aria-expanded={menu.open} aria-controls="launcher-pages" onClick={menu.toggle}>
            {menu.open ? <Icon name="close" /> : (
              <svg width="23" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                strokeWidth="1.8" aria-hidden="true"><path d="M2 5h20M2 12h15M2 19h20" /></svg>
            )}
          </button>
          <button className="prism-brand" title="Главная" aria-label="Chelauncher · Главная"
            onClick={() => { menu.close(); goTo("play"); }}>
            <PrismMark />Chelauncher
          </button>
          {!home && (
            <button type="button" className="prism-home" onClick={() => goTo("play")}>
              <Icon name="arrow" size={17} /> На главную
            </button>
          )}
          <nav id="launcher-pages" className="nav-list" aria-label="Основная навигация" hidden={!menu.open}
            onClick={(event) => {
              if ((event.target as HTMLElement).closest("button")) menu.close();
            }}>
            {navigation.map((item, index) => (
              <NavButton key={item.page} icon={item.icon} hotkey={index + 1}
                active={page === item.page && !libraryOpen} disabled={!online && !!item.network}
                offline={!online && !!item.network} onClick={() => goTo(item.page)}>
                {item.label}
              </NavButton>
            ))}
            <button type="button" className="nav-item" onClick={toggleLibrary}>
              <Icon name="layers" /><span className="rail-label">Мои сборки</span>
            </button>
            <DownloadCenter />
          </nav>
        </div>
        <button className="rail-profile" title={activeProfile?.nickname ?? "Войти"} onClick={openAccount}
          aria-current={page === "account" ? "page" : undefined}
          aria-label={activeProfile ? "Личный кабинет " + activeProfile.nickname : "Войти"}>
          {activeProfile?.skinId ? <PlayerHead profile={activeProfile} size={38} /> : <Spark />}
          <span className="rail-label">{activeProfile?.nickname ?? "Войти"}</span>
          <Icon name="chevron" size={14} />
        </button>
        {page === "play" && (
          <div className="prism-actions">
            {home && <ThemePicker />}
            <button className="nav-item library-toggle" aria-pressed={libraryOpen} aria-label="Мои сборки"
              title={libraryOpen ? "Скрыть сборки" : "Мои сборки"} onClick={toggleLibrary}>
              <Icon name={libraryOpen ? "close" : "grid"} size={19} />
            </button>
            <button className="nav-item friends-toggle" data-invited={invited || undefined}
              aria-label="Друзья" title="Друзья" onClick={openFriends}><Icon name="friends" /></button>
          </div>
        )}
        {page !== "play" && (
          <button className="nav-item friends-toggle" data-invited={invited || undefined}
            aria-label="Друзья" title="Друзья" onClick={openFriends}><Icon name="friends" /></button>
        )}
      </aside>
    );
  }
  return (
    <aside
      className="rail"
      data-picked={picked || undefined}
      onClickCapture={(e) => {
        if (e.detail !== 0) setPicked(true);
      }}
      onPointerLeave={() => setPicked(false)}
    >
      <nav className="nav-list" aria-label="Основная навигация">
        {navigation.map((item, index) => (
          <NavButton
            key={item.page}
            icon={item.icon}
            hotkey={index + 1}
            active={page === item.page}
            disabled={!online && item.network}
            offline={!online && item.network}
            onClick={() => goTo(item.page)}
          >
            {item.label}
          </NavButton>
        ))}
      </nav>
      <button
        className="nav-item friends-toggle"
        data-invited={invited || undefined}
        aria-label="Друзья"
        onClick={openFriends}
      >
        <Icon name="friends" />
        <span className="rail-label">Друзья</span>
      </button>
      <DownloadCenter />
      <button
        className={`rail-profile ${page === "account" ? "active" : ""}`}
        title={activeProfile?.nickname}
        aria-label={activeProfile ? `Личный кабинет ${activeProfile.nickname}` : "Войти"}
        aria-current={page === "account" ? "page" : undefined}
        onClick={openAccount}
      >
        <PlayerHead profile={activeProfile} size={40} />
        <span className="rail-label">{activeProfile?.nickname ?? "Войти"}</span>
      </button>
    </aside>
  );
}

function NavButton({
  icon,
  hotkey,
  active,
  disabled,
  offline,
  onClick,
  children,
}: {
  icon: IconName;
  hotkey: number;
  active: boolean;
  disabled?: boolean;
  offline?: boolean;
  onClick: () => void;
  children: string;
}) {
  return (
    <button
      className={`nav-item ${active ? "active" : ""}`}
      aria-current={active ? "page" : undefined}
      aria-keyshortcuts={String(hotkey)}
      disabled={disabled}
      data-offline={offline || undefined}
      onClick={onClick}
    >
      <span className="slot-key" aria-hidden="true">
        {hotkey}
      </span>
      <Icon name={icon} size={24} fill={active} />
      <span className="rail-label">{children}</span>
    </button>
  );
}

export function WindowControls({ online }: { online: boolean }) {
  function windowAction(action: "minimize" | "maximize" | "close") {
    if (!inTauri()) return;
    const appWindow = getCurrentWindow();
    void (action === "minimize"
      ? appWindow.minimize()
      : action === "maximize"
        ? appWindow.toggleMaximize()
        : appWindow.close());
  }
  return (
    <>
      <div className="drag-region" data-tauri-drag-region />
      <div className="window-controls" data-tauri-drag-region>
        <button aria-label="Свернуть" onClick={() => windowAction("minimize")}>
          <Icon name="minimize" size={16} />
        </button>
        <button aria-label="Развернуть" onClick={() => windowAction("maximize")}>
          <Icon name="maximize" size={14} />
        </button>
        <button aria-label="Закрыть" onClick={() => windowAction("close")}>
          <Icon name="close" size={16} />
        </button>
      </div>
      {!online && (
        <div className="offline-badge" role="status">
          <Icon name="offline" size={15} />
          Офлайн
        </div>
      )}
    </>
  );
}
