import type { VanillaMode } from "./api";
import { Icon } from "./Icon";
import { modeLabels, type VanillaSample } from "./vanillaPerformance";

const descriptions: Record<VanillaMode, string> = {
  LEGACY: "Обычный запуск с полной проверкой файлов.",
  CJAVA: "Подбирает память и ускоряет отрисовку в совместимых версиях.",
};

const modes: VanillaMode[] = ["LEGACY", "CJAVA"];
const decimal = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 });
const ms = (value: number) => value === 1000 ? "≥1000" : decimal.format(value);

type Props = {
  mode: VanillaMode;
  setMode: (value: VanillaMode) => void;
  measure: boolean;
  setMeasure: (value: boolean) => void;
  busy: boolean;
  samples: VanillaSample[];
  clear: () => void;
};

export function VanillaChoice({ mode, setMode, busy, version }: Pick<Props, "mode" | "setMode" | "busy"> & { version?: string }) {
  const hint = version && !__VANILLA_AGENT_VERSIONS__.includes(version)
    ? `В ${version} CJAVA подбирает настройки Java. Оптимизация отрисовки и замер FPS недоступны.`
    : descriptions.CJAVA;
  return <div className="vanilla-modes" role="group" aria-label="Режим запуска ванили">
    {modes.map(item => <button key={item} type="button" disabled={busy} aria-pressed={mode === item}
      title={item === "CJAVA" ? hint : descriptions[item]} onClick={() => setMode(item)}>
      {item === "CJAVA" && <Icon name="bolt" size={14} fill />}{modeLabels[item]}
    </button>)}
  </div>;
}

export function VanillaSettings({ mode, setMode, measure, setMeasure, busy, samples, clear }: Props) {
  return <section className="settings-card vanilla-settings" data-glass aria-labelledby="vanilla-title">
    <div className="vanilla-heading">
      <div className="settings-icon"><Icon name="bolt" size={24} /></div>
      <div><h2 id="vanilla-title">Minecraft без модов</h2>
      </div>
    </div>
    <VanillaChoice mode={mode} setMode={setMode} busy={busy} />
    <p className="vanilla-description" aria-live="polite">{descriptions[mode]}</p>
    <div className="settings-switch-row">
      <span>Измерять FPS
        {measure && <span className="settings-footnote" id="frame-help">Результат появится после выхода из игры.</span>}
      </span>
      <button type="button" className="toggle-switch" role="switch" aria-label="Измерять FPS"
        aria-describedby={measure ? "frame-help" : undefined} disabled={busy} aria-checked={measure} onClick={() => setMeasure(!measure)}><span /></button>
    </div>
    {(mode === "CJAVA" || measure) && <details className="settings-footnote vanilla-versions">
      <summary>Какие версии поддерживаются ({__VANILLA_AGENT_VERSIONS__.length})</summary>
      <p>Для замера FPS и ускорения графики нужны встроенная Java и исходные файлы игры.</p>
      <p>{__VANILLA_AGENT_VERSIONS__.join(" · ")}</p>
    </details>}
    {samples.length > 0 && <details className="vanilla-results vanilla-versions"><summary>Последний замер · {decimal.format(samples[0].averageFps)} FPS</summary>
      <div className="vanilla-result-title"><h3>Последние замеры</h3>
        <button type="button" className="icon-button" title="Очистить замеры" aria-label="Очистить замеры" onClick={clear}><Icon name="trash" size={16} /></button>
      </div>
      <div className="vanilla-table"><table aria-label="Результаты замеров">
        <thead><tr><th>Версия и режим</th><th>Сек.</th><th>FPS</th><th>P95, мс</th><th>P99, мс</th><th>≥50 мс</th><th>≥100 мс</th></tr></thead>
        <tbody>{samples.map(s => <tr key={s.version + s.mode}>
          <td>{s.version} · {modeLabels[s.mode]}
            {s.lwjglFix && <small> + LWJGL</small>}
            {s.mode === "CJAVA" && !s.renderAgent && <small> без патчей рендера</small>}
          </td>
          <td>{Math.round(s.durationMs / 1000)}</td>
          <td>{decimal.format(s.averageFps)}</td>
          <td>{ms(s.p95Ms)}</td><td>{ms(s.p99Ms)}</td><td>{s.over50Ms}</td><td>{s.over100Ms}</td>
        </tr>)}</tbody>
      </table></div>
      <p className="settings-footnote">P99 — время, которого хватило для 99% кадров. Чем меньше, тем плавнее.</p>
    </details>}
  </section>;
}
