import { useState, useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { inTauri, type Profile } from "./api";
import { PlayerHead } from "./PlayerHead";
import { currentSeason, readAtmospherePreference } from "./SeasonalScene";
import { Icon, type IconName } from "./Icon";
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
  activeProfile,
}: {
  page: Page;
  generatorEnabled: boolean;
  online: boolean;
  goTo: (page: Page) => void;
  openAccount: () => void;
  activeProfile?: Profile;
}) {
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
      goTo(navigation[index].page);
    }
    window.addEventListener("keydown", pickSlot);
    return () => window.removeEventListener("keydown", pickSlot);
  }, [online, goTo, navigation]);
  return (
    <aside className="rail">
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
        className={`rail-profile ${page === "account" ? "active" : ""}`}
        aria-label={activeProfile ? `Личный кабинет ${activeProfile.nickname}` : "Войти"}
        aria-current={page === "account" ? "page" : undefined}
        onClick={openAccount}
      >
        <PlayerHead profile={activeProfile} size={40} />
        <span className="tip">{activeProfile?.nickname ?? "Войти"}</span>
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
      <Icon name={icon} size={21} />
      <span className="tip">{children}</span>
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
