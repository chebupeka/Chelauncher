import { DesignPicker, PrismSettings, useAppearance } from "./prism/appearance";
import { StorageSettings } from "./StorageSettings";
import type { Instance } from "./api";
import { Colors } from "./Personalize";
import { useState } from "react";
import { launcherApi, type VanillaMode, type SystemMemory, type GlobalSettings } from "./api";
import { readSamples, saveSamples } from "./vanillaPerformance";
import { VanillaSettings } from "./VanillaSettings";
import { MemoryBar } from "./Pickers";
import { Icon } from "./Icon";

export function useLaunchSettings(
  notify: (text: string, kind?: "success" | "error" | "info") => void,
  fail: (reason: unknown) => void,
) {
  const [vanillaMode, setVanillaMode] = useState<VanillaMode>("LEGACY");
  const [measureVanilla, setMeasureVanilla] = useState(false);
  const [samples, setSamples] = useState(readSamples);
  const [memoryMib, setMemoryMib] = useState(4096);
  const [memoryAuto, setMemoryAuto] = useState(true);
  const [systemMemory, setSystemMemory] = useState<SystemMemory>({ totalMib: null, recommendedMib: null });
  const [windowWidth, setWindowWidth] = useState("");
  const [windowHeight, setWindowHeight] = useState("");
  const [fullscreen, setFullscreen] = useState(false);
  const [jvmArgs, setJvmArgs] = useState("");
  const [settingsBusy, setSettingsBusy] = useState(false);
  function applySettings(settings: GlobalSettings) {
    setVanillaMode(settings.vanillaMode ?? "LEGACY");
    setMeasureVanilla(settings.measureVanilla ?? false);
    setMemoryMib(settings.memoryMib);
    setMemoryAuto(settings.memoryAuto ?? true);
    setWindowWidth(settings.gameWindow?.width ? String(settings.gameWindow.width) : "");
    setWindowHeight(settings.gameWindow?.height ? String(settings.gameWindow.height) : "");
    setFullscreen(settings.gameWindow?.fullscreen ?? false);
    setJvmArgs((settings.extraJvmArgs ?? []).join(" "));
  }
  async function saveVanilla(mode: VanillaMode, measure = measureVanilla) {
    if (settingsBusy || (mode === vanillaMode && measure === measureVanilla)) return;
    setSettingsBusy(true);
    try {
      await launcherApi.setVanillaOptions(mode, measure);
      setVanillaMode(mode);
      setMeasureVanilla(measure);
    } catch (error) {
      fail(error);
    } finally {
      setSettingsBusy(false);
    }
  }
  async function saveLaunchOptions() {
    const width = windowWidth.trim() ? Number(windowWidth) : null;
    const height = windowHeight.trim() ? Number(windowHeight) : null;
    if ((width === null) !== (height === null)) {
      notify("Укажите и ширину, и высоту окна или оставьте оба поля пустыми", "error");
      return;
    }
    setSettingsBusy(true);
    try {
      const settings = await launcherApi.setLaunchOptions({
        memoryAuto,
        memoryMib,
        gameWindow: { width, height, fullscreen },
        extraJvmArgs: jvmArgs.split(/\s+/).filter(Boolean),
      });
      applySettings(settings);
      notify("Настройки запуска сохранены");
    } catch (error) {
      fail(error);
    } finally {
      setSettingsBusy(false);
    }
  }
  return {
    vanillaMode,
    setVanillaMode,
    measureVanilla,
    setMeasureVanilla,
    samples,
    setSamples,
    memoryMib,
    setMemoryMib,
    memoryAuto,
    setMemoryAuto,
    systemMemory,
    setSystemMemory,
    windowWidth,
    setWindowWidth,
    windowHeight,
    setWindowHeight,
    fullscreen,
    setFullscreen,
    jvmArgs,
    setJvmArgs,
    settingsBusy,
    setSettingsBusy,
    applySettings,
    saveVanilla,
    saveLaunchOptions,
  };
}

export function SettingsPage({
  packs,
  selected,
  values,
  atmosphereEnabled,
  toggleAtmosphere,
}: {
  packs: Instance[];
  selected?: string;
  values: ReturnType<typeof useLaunchSettings>;
  atmosphereEnabled: boolean;
  toggleAtmosphere: () => void;
}) {
  const { prism } = useAppearance();
  const {
    vanillaMode,
    measureVanilla,
    samples,
    setSamples,
    memoryMib,
    setMemoryMib,
    memoryAuto,
    setMemoryAuto,
    systemMemory,
    windowWidth,
    setWindowWidth,
    windowHeight,
    setWindowHeight,
    fullscreen,
    setFullscreen,
    jvmArgs,
    setJvmArgs,
    settingsBusy,
    saveVanilla,
    saveLaunchOptions,
  } = values;
  return (
    <div className="page-scroll settings-page">
      <div className="settings-grid">
        <DesignPicker />
        <section className="settings-card">
          <div className="settings-icon">
            <Icon name="layers" size={24} />
          </div>
          <h2>Память для игры</h2>
          <div className="settings-switch-row">
            <span>Подбирать автоматически</span>
            <button
              type="button"
              className="toggle-switch"
              role="switch"
              aria-label="Подбирать память автоматически"
              aria-checked={memoryAuto}
              onClick={() => setMemoryAuto((value) => !value)}
            >
              <span />
            </button>
          </div>
          <div className="memory-value">
            {memoryAuto ? (systemMemory.recommendedMib ? systemMemory.recommendedMib / 1024 : "…") : memoryMib / 1024}{" "}
            <span>ГБ{systemMemory.totalMib ? ` из ${Math.round(systemMemory.totalMib / 1024)}` : ""}</span>
          </div>
          {memoryAuto && vanillaMode === "CJAVA" && systemMemory.vanillaMib && (
            <details className="settings-footnote vanilla-versions">
              <summary>Память для игры без модов</summary>
              <p>
                Для Java 8 / 17–21 / 25 —{" "}
                {systemMemory.vanillaMib
                  .map((value) => (value / 1024).toLocaleString("ru-RU", { maximumFractionDigits: 2 }))
                  .join(" / ")}{" "}
                ГБ.
              </p>
            </details>
          )}
          <MemoryBar
            value={memoryAuto ? (systemMemory.recommendedMib ?? 0) : memoryMib}
            recommended={systemMemory.recommendedMib}
            onChange={memoryAuto ? undefined : setMemoryMib}
          />
          <button
            className="primary-button settings-save"
            disabled={settingsBusy}
            onClick={() => void saveLaunchOptions()}
          >
            {settingsBusy ? "Сохранение…" : "Сохранить"}
          </button>
        </section>
        <section className="settings-card">
          <div className="settings-icon">
            <Icon name="monitor" size={24} />
          </div>
          <h2>Окно игры</h2>
          <div className="window-size">
            <label>
              Ширина
              <input
                inputMode="numeric"
                value={windowWidth}
                onChange={(event) => setWindowWidth(event.target.value.replace(/\D/g, ""))}
                placeholder="1280"
                disabled={fullscreen}
              />
            </label>
            <span aria-hidden="true">×</span>
            <label>
              Высота
              <input
                inputMode="numeric"
                value={windowHeight}
                onChange={(event) => setWindowHeight(event.target.value.replace(/\D/g, ""))}
                placeholder="720"
                disabled={fullscreen}
              />
            </label>
          </div>
          <div className="settings-switch-row">
            <span>Полноэкранный режим</span>
            <button
              type="button"
              className="toggle-switch"
              role="switch"
              aria-label="Полноэкранный режим"
              aria-checked={fullscreen}
              onClick={() => setFullscreen((value) => !value)}
            >
              <span />
            </button>
          </div>
          <details className="advanced-options">
            <summary>Аргументы Java</summary>
            <input
              aria-label="Аргументы Java"
              value={jvmArgs}
              onChange={(event) => setJvmArgs(event.target.value)}
              placeholder="-XX:+UseG1GC"
              spellCheck={false}
            />
          </details>
          <button
            className="primary-button settings-save"
            disabled={settingsBusy}
            onClick={() => void saveLaunchOptions()}
          >
            {settingsBusy ? "Сохранение…" : "Сохранить"}
          </button>
        </section>
        <VanillaSettings
          mode={vanillaMode}
          setMode={(mode) => void saveVanilla(mode)}
          measure={measureVanilla}
          setMeasure={(value) => void saveVanilla(vanillaMode, value)}
          busy={settingsBusy}
          samples={samples}
          clear={() => {
            setSamples([]);
            saveSamples([]);
          }}
        />
        <StorageSettings packs={packs} selected={selected} />
        <PrismSettings />
        <Colors />
        {!prism && <section className="settings-card atmosphere-settings">
          <div className="settings-icon">
            <Icon name="palette" size={24} />
          </div>
          <div>
            <h2>Сезонная атмосфера</h2>
            <small className="settings-footnote">Менять лесной фон и эффекты по времени года.</small>
          </div>
          <button
            type="button"
            className="toggle-switch"
            role="switch"
            aria-label="Сезонная атмосфера"
            aria-checked={atmosphereEnabled}
            onClick={toggleAtmosphere}
          >
            <span />
          </button>
        </section>}
      </div>
    </div>
  );
}
