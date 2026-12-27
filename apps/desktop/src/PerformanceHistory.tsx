import { useState } from "react";
import { comparable, slowPerMinute, labels, pretty, type Run } from "./tuning";
import { Tabs } from "./Panel";
import { seriesResult } from "./benchSeries";

type Metric = "fps" | "p99" | "lags";
const num = (n: number) => n.toLocaleString("ru-RU", { maximumFractionDigits: 1 });
const values = (r: Run) => ({ fps: r.averageFps, p99: r.p99Ms, lags: slowPerMinute(r) });
const when = (r: Run) =>
  r.legacySample
    ? "Архив " + r.version
    : new Date(r.date).toLocaleString("ru-RU", {
        day: "2-digit",
        month: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
      });
const caption = (r: Run) =>
  [
    when(r),
    r.mode,
    r.repetitions === 3 && r.round ? r.round + "/3" : "",
    r.world || "Сессия",
    r.omitted?.length ? "без " + r.omitted.length + " мод." : "",
  ]
    .filter(Boolean)
    .join(" · ");
export function PerformanceHistory({ runs }: { runs: Run[] }) {
  const [metric, setMetric] = useState<Metric>("fps");
  const [first, setFirst] = useState(Math.min(1, runs.length - 1)),
    [second, setSecond] = useState(0);
  if (!runs.length) return <p className="panel-note">Замеров пока нет. Откройте «Тест FPS».</p>;
  const a = runs[first] ?? runs[0],
    b = runs[second] ?? runs[0];
  const summary = seriesResult(runs, b);
  const series = runs.slice(0, 30).reverse();
  const max = Math.max(1, ...series.map((r) => values(r)[metric]));
  const unit = { fps: "FPS", p99: "мс", lags: "фризов/мин" }[metric];
  function picker(label: string, index: number, change: (id: number) => void) {
    return (
      <label>
        <strong>{label}</strong>
        <select aria-label={label} value={index} onChange={(e) => change(Number(e.target.value))}>
          {runs.map((r, i) => (
            <option key={i} value={i}>
              {caption(r)}
            </option>
          ))}
        </select>
      </label>
    );
  }
  const metrics: [string, (r: Run) => number, boolean][] = [
    ["Средний FPS", (r) => r.averageFps, true],
    ["P95, мс", (r) => r.p95Ms, false],
    ["P99, мс", (r) => r.p99Ms, false],
    ["Кадры ≥50 мс / мин", slowPerMinute, false],
    ["Кадры ≥100 мс / мин", (r) => (r.over100Ms * 60000) / r.durationMs, false],
  ];
  if (a.startupMs && b.startupMs)
    metrics.push([
      a.world && a.world !== "Меню" && b.world && b.world !== "Меню" ? "До входа в мир, с" : "До начала прогрева, с",
      (r) => r.startupMs! / 1000,
      false,
    ]);
  return (
    <>
      <Tabs<Metric>
        items={[
          ["fps", "Средний FPS"],
          ["p99", "Время кадра"],
          ["lags", "Задержки"],
        ]}
        value={metric}
        change={setMetric}
      />
      {(a.legacySample || b.legacySample) && <small>Архивный замер CJAVA может относиться к другой сборке.</small>}
      <div className="lab-chart" aria-label="Последние замеры от старых к новым">
        {series.map((r, i) => {
          const n = values(r)[metric];
          const id = series.length - i - 1;
          const label = caption(r) + " · " + num(n) + " " + unit;
          return (
            <button key={i} aria-label={label} title={label} data-chosen={id === second} onClick={() => setSecond(id)}>
              {series.length <= 12 && <small>{num(n)}</small>}
              <i style={{ height: Math.max(1, (n / max) * 93) }} />
            </button>
          );
        })}
      </div>
      {runs.length > 1 ? (
        <div className="lab-pickers">
          {picker("До", first, setFirst)}
          {picker("После", second, setSecond)}
        </div>
      ) : (
        <strong>{caption(b)}</strong>
      )}
      <div className="lab-reading" aria-live="polite">
        {first !== second && <span>{num(values(a)[metric])} → </span>}
        <strong>
          {num(values(b)[metric])} {unit}
        </strong>
        {metric !== "fps" && (
          <small>{metric === "p99" ? "P99 · меньше — лучше" : "Кадры от 50 мс · меньше — лучше"}</small>
        )}
      </div>
      {summary && (summary.count === 3 || (a.series === b.series && first !== second)) && (
        <section className="panel-note lab-series">
          <h3>{summary.count === 3 ? "Итог трёх повторов" : "Итог сравнения"}</h3>
          {[summary.control, summary.variant].map(
            (row, i) =>
              row && (
                <div key={i}>
                  <strong>{row.label}</strong> · {num(row.fps)} FPS
                  {summary.count === 3 && " (" + num(row.min) + "–" + num(row.max) + ")"}
                </div>
              ),
          )}
          {summary.delta !== undefined && (
            <div>
              {summary.variant.omitted ? "Без выбранной группы модов" : "В режиме CJAVA"} ·{" "}
              {summary.delta > 0 ? "+" : ""}
              {num(summary.delta)}% FPS.
              {summary.overlap && " Результаты близки. Повторите тест для проверки."}
              {summary.count === 1 && " Для точности повторите тест."}
            </div>
          )}
          {summary.capped && <div>Лимит FPS мог скрыть разницу.</div>}
        </section>
      )}
      {runs.length > 1 &&
        (first === second ? (
          <small>Для сравнения выберите другой замер.</small>
        ) : (
          !comparable(a, b) && <small>Условия отличались. Для точного сравнения запустите тест в одном мире.</small>
        ))}
      <details className="fold">
        <summary>Подробные результаты</summary>
        <div className="fold-body">
          {summary?.count === 3 && (
            <small>
              Итог серии — медиана. P99 ·{" "}
              {[summary.control, summary.variant]
                .filter(Boolean)
                .map((row) => num(row!.p99) + " мс")
                .join(" → ")}
            </small>
          )}
          <table className="lab-table">
            <thead>
              <tr>
                <th>Показатель</th>
                <th>До</th>
                <th>После</th>
                <th>Разница</th>
              </tr>
            </thead>
            <tbody>
              {metrics.map(([label, read, more]) => {
                const x = read(a),
                  y = read(b),
                  diff = y - x;
                return (
                  <tr key={label}>
                    <td>{label}</td>
                    <td>{num(x)}</td>
                    <td>{num(y)}</td>
                    <td className={Math.abs(diff) < 0.05 ? "" : diff > 0 === more ? "better" : "worse"}>
                      {Math.abs(diff) < 0.05 ? "≈ 0" : (diff > 0 ? "+" : "") + num(diff)}
                    </td>
                  </tr>
                );
              })}
              {(a.javaMajor || b.javaMajor) && (
                <tr>
                  <td>Версия Java</td>
                  <td>{a.javaMajor ?? "—"}</td>
                  <td className={a.javaMajor === b.javaMajor ? "" : "changed"}>{b.javaMajor ?? "—"}</td>
                  <td>—</td>
                </tr>
              )}
              {(a.heapMib || b.heapMib) && (
                <tr>
                  <td>Лимит памяти JVM, МиБ</td>
                  <td>{a.heapMib ?? "—"}</td>
                  <td className={a.heapMib === b.heapMib ? "" : "changed"}>{b.heapMib ?? "—"}</td>
                  <td>—</td>
                </tr>
              )}
              <tr>
                <td>Длительность, с</td>
                <td>{num(a.durationMs / 1000)}</td>
                <td>{num(b.durationMs / 1000)}</td>
                <td>—</td>
              </tr>
            </tbody>
          </table>
          {a.video && b.video && (
            <details className="fold">
              <summary>Сравнить настройки графики</summary>
              <table className="lab-table">
                <thead>
                  <tr>
                    <th>Настройка</th>
                    <th>До</th>
                    <th>После</th>
                  </tr>
                </thead>
                <tbody>
                  {Object.keys(labels)
                    .filter((k) => a.video?.[k] != null || b.video?.[k] != null)
                    .map((k) => (
                      <tr key={k}>
                        <td>{labels[k]}</td>
                        <td>{a.video?.[k] == null ? "—" : pretty(k, a.video[k])}</td>
                        <td className={a.video?.[k] === b.video?.[k] ? "" : "changed"}>
                          {b.video?.[k] == null ? "—" : pretty(k, b.video[k])}
                        </td>
                      </tr>
                    ))}
                </tbody>
              </table>
            </details>
          )}
          {[a, b].map((r, i) =>
            r.omitted?.length ? (
              <small key={i}>
                {i ? "После" : "До"} · отключены {r.omitted.join(", ")}
              </small>
            ) : null,
          )}
          <p>P99 показывает, сколько времени хватило для 99% кадров. Чем меньше, тем лучше.</p>
        </div>
      </details>
    </>
  );
}
