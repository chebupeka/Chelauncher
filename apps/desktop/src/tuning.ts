import type { FrameStats, GameTarget, LoaderType, ProcessExit } from "./api";

export type Gpu = {
  name: string;
  vramMib: number | null;
  width: number | null;
  height: number | null;
  hz: number | null;
};
export type Hardware = {
  cpu: string;
  cores: number;
  threads: number;
  installedMib: number;
  totalMib: number;
  freeMib: number;
  laptop: boolean;
  onBattery: boolean;
  gpus: Gpu[];
};
export type Preset = "fast" | "balanced" | "quality" | "low" | "laptop";
export const presets: [Preset, string][] = [
  ["fast", "Максимум FPS"],
  ["balanced", "Баланс"],
  ["quality", "Качество"],
  ["low", "Слабый ПК"],
  ["laptop", "Ноутбук"],
];
export const fpsGoals = [60, 120, 144, 240];
export type VideoState = { current: Record<string, string>; canRestore: boolean };
export const labels: Record<string, string> = {
  renderDistance: "Прорисовка",
  simulationDistance: "Симуляция",
  maxFps: "Лимит FPS",
  enableVsync: "Вертикальная синхронизация",
  graphicsMode: "Графика",
  fancyGraphics: "Детальная графика",
  clouds: "Облака",
  particles: "Частицы",
  renderClouds: "Облака",
  entityShadows: "Тени существ",
  ao: "Мягкое освещение",
  graphicsPreset: "Режим настроек",
  cutoutLeaves: "Прозрачная листва",
  improvedTransparency: "Улучшенная прозрачность",
  biomeBlendRadius: "Смешивание биомов",
};
export function pretty(key: string, val: string) {
  if (key === "renderDistance" || key === "simulationDistance") {
    const count = Number(val);
    const word =
      count % 100 >= 11 && count % 100 <= 14
        ? "чанков"
        : count % 10 === 1
          ? "чанк"
          : count % 10 >= 2 && count % 10 <= 4
            ? "чанка"
            : "чанков";
    return val + " " + word;
  }
  if (key === "graphicsPreset")
    return (
      (
        { '"custom"': "Свой", '"fancy"': "Детально", '"fast"': "Быстро", '"fabulous"': "Максимум" } as Record<
          string,
          string
        >
      )[val] ?? val
    );
  if (key === "biomeBlendRadius") return val === "0" ? "Выкл." : 2 * Number(val) + 1 + " × " + (2 * Number(val) + 1);
  if (key === "maxFps" && val === "260") return "Без лимита";
  if (key === "graphicsMode") return ["Быстро", "Детально", "Максимум"][Number(val)];
  if (key === "particles") return ["Все", "Меньше", "Минимум"][Number(val)];
  if (key === "renderClouds") return val === '"true"' ? "Детально" : val === '"fast"' ? "Быстро" : "Выкл.";
  return val === "true" ? "Вкл." : val === "false" ? "Выкл." : val;
}
export function gpuHint(g: Gpu | undefined) {
  // A hint, never a statement about which adapter Java is using.
  return /(?:intel.*(?:uhd|iris|hd graphics)|radeon(?:\(tm\))?\s+(?:graphics|[678]\d\dM\b|Vega)|AMD Radeon(TM)? Graphics)/i.test(
    g?.name ?? "",
  );
}
/** A render preset only becomes custom when one of its visual settings changes. */
export function videoProposal(advice: Record<string, string>, current: Record<string, string>) {
  const available = Object.entries(advice).filter(([k]) => current[k] != null);
  const presetSettings = [
    "cutoutLeaves",
    "improvedTransparency",
    "entityShadows",
    "ao",
    "renderClouds",
    "particles",
    "biomeBlendRadius",
  ];
  const updatePreset = available.some(([k, v]) => presetSettings.includes(k) && v !== current[k]);
  const options = available.filter(([k]) => k !== "graphicsPreset" || updatePreset);
  return { options, changes: options.filter(([k, v]) => current[k] !== v) };
}
export function recommend(
  hw: Hardware,
  gpu: Gpu | undefined,
  preset: Preset,
  goal: number,
  modCount: number,
  version = "",
) {
  if (preset === "laptop" || !fpsGoals.includes(goal)) goal = 60;
  const shared = gpuHint(gpu);
  const lowMemory = hw.totalMib > 0 && hw.totalMib < 6000;
  const fewCores = hw.cores > 0 && hw.cores <= 3;
  const limitedGpu = shared || !gpu?.vramMib || gpu.vramMib <= 3072;
  const highResolution = (gpu?.width ?? 0) * (gpu?.height ?? 0) > 2600000;
  const penalty = goal === 240 ? 5 : goal === 144 ? 3 : goal === 120 ? 2 : 0;
  const low = preset === "low" || lowMemory;
  const battery = preset === "laptop";
  const quality = preset === "quality" && !low;
  const fast = preset === "fast" || low;
  const base = low ? 6 : limitedGpu ? 10 : (gpu?.vramMib ?? 0) >= 8192 ? 16 : 12;
  const distance = Math.max(
    4,
    Math.min(
      fewCores ? 9 : 22,
      base - penalty + (quality ? 4 : fast && !low ? -3 : battery ? -1 : 0) - (highResolution && limitedGpu ? 2 : 0),
    ),
  );
  const simulation = Math.min(
    Math.max(5, distance),
    fewCores || low || fast || battery ? 5 : quality && hw.cores >= 6 ? 10 : hw.cores >= 6 ? 8 : 6,
  );
  const trim = fast || battery || (!quality && (limitedGpu || goal > 120));
  const modern = /^2[6-9]\./.test(version);
  const oldFormat = /^(?:1\.[0-6](?:\.|$)|[ab]\d|rd-|inf-|c\d)/i.test(version);
  const memoryTarget = modCount >= 140 ? 8192 : modCount > 50 ? 6144 : low && !modern ? 2048 : 4096;
  // Budget against OS-visible physical RAM. Transient free memory is a warning,
  // never a permanent heap setting derived while a browser or another game runs.
  const ceiling = hw.totalMib ? Math.floor((hw.totalMib * (shared ? 0.42 : 0.5)) / 512) * 512 : 2048;
  const memory = Math.max(1024, Math.min(memoryTarget, ceiling));
  const values: Record<string, string> = {
    renderDistance: String(distance),
    simulationDistance: String(simulation),
    maxFps: String(battery ? Math.min(goal, 60) : goal === 144 ? 150 : goal),
    graphicsMode: trim ? "0" : "1",
    particles: fast ? "2" : quality ? "0" : "1",
    renderClouds: fast || battery ? '"false"' : quality ? '"true"' : '"fast"',
    graphicsPreset: '"custom"',
    cutoutLeaves: String(!trim),
    biomeBlendRadius: fast ? "0" : quality ? "3" : "1",
    entityShadows: String(!trim),
    ao: String(!fast),
  };
  if (oldFormat) {
    // renderDistance was an enum in the old options format. Avoid writing a chunk count.
    delete values.renderDistance;
    delete values.simulationDistance;
    delete values.maxFps;
    values.fancyGraphics = String(!trim);
    values.clouds = String(!trim);
  }
  // Enhanced transparency has a separate GPU cost. Only propose turning it off.
  if (trim) values.improvedTransparency = "false";
  if (!battery && goal > (gpu?.hz ?? 0) && gpu?.hz) values.enableVsync = "false";
  const memoryWarning =
    memory < memoryTarget && modCount > 50
      ? "Модов много. Если игра вылетает, попробуйте отключить часть из них."
      : modern && memory < 4096
        ? "Этой версии игры может не хватить памяти."
        : hw.freeMib > 0 && hw.freeMib < memory + 1024
          ? "Мало свободной памяти. Перед игрой закройте лишние программы."
          : "";
  const reasons = [
    "Для " +
      goal +
      " FPS на один кадр есть " +
      (1000 / goal).toLocaleString("ru-RU", { maximumFractionDigits: 2 }) +
      " мс. Реальную скорость покажет тест FPS.",
    shared
      ? "Встроенная графика тоже использует память компьютера. Оставим ей запас."
      : !gpu?.vramMib
        ? "Объём видеопамяти неизвестен. Поэтому дальность прорисовки выбрана с запасом."
        : "",
    highResolution && limitedGpu ? "Если игра тормозит, попробуйте окно 1600 × 900 или 1280 × 800." : "",
    fewCores ? "Чтобы разгрузить процессор, уменьшим дальность симуляции." : "",
    oldFormat ? "В этой версии дальность и лимит FPS меняются в самой игре." : "",
    goal === 144 && !battery && !oldFormat ? "Ближайший лимит выше 144 FPS в игре — 150 FPS." : "",
    battery ? "На ноутбуке ограничиваем частоту до 60 FPS для экономии заряда." : "",
    !battery && gpu?.hz && goal > gpu.hz ? "Экран обновляется " + gpu.hz + " раз в секунду." : "",
  ].filter(Boolean);
  return { values, memory, reasons, memoryWarning };
}

export type Run = FrameStats & {
  date: number;
  version: string;
  loader: LoaderType;
  key: string;
  label: string;
  mode: string;
  video?: Record<string, string>;
  legacySample?: boolean;
  startupMs?: number;
  javaMajor?: number;
  heapMib?: number;
  world?: string;
  omitted?: string[];
  fingerprint?: string;
  series?: string;
  composition?: string;
  phase?: "before" | "after";
  round?: number;
  repetitions?: 1 | 3;
  paired?: boolean;
};
const historyKey = "chelauncher.performance.v2";
export function targetKey(t: GameTarget) {
  return "instanceId" in t ? t.instanceId : t.loaderType + ":" + t.minecraftVersion;
}
export function history(): Run[] {
  try {
    const data: unknown = JSON.parse(localStorage.getItem(historyKey) ?? "[]");
    if (Array.isArray(data))
      return data
        .filter(
          (r) =>
            r &&
            typeof r.key === "string" &&
            typeof r.label === "string" &&
            typeof r.mode === "string" &&
            typeof r.version === "string" &&
            [r.date, r.frameCount, r.durationMs, r.averageFps, r.p95Ms, r.p99Ms, r.over50Ms, r.over100Ms].every(
              (n) => Number.isFinite(n) && n >= 0,
            ) &&
            (r.series === undefined || typeof r.series === "string") &&
            (r.composition === undefined || typeof r.composition === "string") &&
            (r.fingerprint === undefined || typeof r.fingerprint === "string") &&
            (r.omitted === undefined ||
              (Array.isArray(r.omitted) && r.omitted.every((v: unknown) => typeof v === "string"))) &&
            (r.world === undefined || typeof r.world === "string") &&
            (r.video == null ||
              (typeof r.video === "object" &&
                !Array.isArray(r.video) &&
                Object.values(r.video).every((v) => typeof v === "string"))) &&
            (r.javaMajor == null || (Number.isInteger(r.javaMajor) && r.javaMajor >= 17)) &&
            (r.heapMib == null || (Number.isInteger(r.heapMib) && r.heapMib > 0)) &&
            (r.startupMs == null || (Number.isFinite(r.startupMs) && r.startupMs >= 0)) &&
            r.durationMs >= 5000 &&
            r.frameCount >= 30 &&
            r.p99Ms >= r.p95Ms &&
            r.over50Ms <= r.frameCount &&
            r.over100Ms <= r.over50Ms,
        )
        .slice(0, 200);
  } catch {
    /* Corrupt web storage must not block launch. */
  }
  return [];
}
/** The old table only identified the version and JVM. Do not invent dates, worlds or pack IDs. */
export function includeOlderSamples(
  runs: Run[],
  earlier: (FrameStats & { mode: string; version: string })[],
  key: string,
  version: string,
  loader: LoaderType,
): Run[] {
  const selected = runs.filter((r) => r.key === key);
  if (loader !== "VANILLA") return selected;
  for (const sample of earlier) {
    if (
      sample.version !== version ||
      runs.some(
        (r) =>
          r.version === version &&
          r.mode === sample.mode &&
          r.averageFps === sample.averageFps &&
          r.durationMs === sample.durationMs &&
          r.frameCount === sample.frameCount,
      )
    )
      continue;
    selected.push({ ...sample, date: 0, legacySample: true, key: "legacy:" + version, label: "Архив CJAVA", loader });
  }
  return selected.slice(0, 200);
}
export function remember(run: Run) {
  const next = [run, ...history()].slice(0, 200);
  try {
    localStorage.setItem(historyKey, JSON.stringify(next));
  } catch {
    /* transient */
  }
  return next;
}
export function rememberPlay(exit: ProcessExit, id: string, label: string, version: string, loader: LoaderType) {
  if (exit.success && exit.frameStats)
    remember({
      ...exit.frameStats,
      date: Date.now(),
      version,
      loader,
      key: id === "quick" ? loader + ":" + version : id,
      label,
      mode: exit.vanilla?.mode ?? loader,
    });
}
/** Use a matching full world pass only. A capped sample can't reveal spare GPU capacity. */
export function measuredAdvice(
  runs: Run[],
  key: string,
  current: Record<string, string> | undefined,
  goal: number,
  hz?: number | null,
) {
  if (!current || !fpsGoals.includes(goal)) return "";
  const sample = runs.find(
    (r) =>
      r.key === key &&
      r.fingerprint &&
      r.world &&
      r.world !== "Меню" &&
      !r.omitted?.length &&
      r.video &&
      Object.keys(r.video).length > 0 &&
      Object.entries(r.video).every(([k, v]) => current[k] === v) &&
      Object.keys(current).length === Object.keys(r.video).length,
  );
  if (!sample) return "";
  const intro =
    "В мире «" +
    sample.world +
    "» с этими параметрами было " +
    Math.round(sample.averageFps) +
    " FPS, P99 " +
    sample.p99Ms.toLocaleString("ru-RU") +
    " мс. ";
  const cap = Number(current.maxFps);
  if ((cap > 0 && cap < 260 && cap < goal) || (current.enableVsync === "true" && hz && hz < goal))
    return intro + "Лимит FPS или VSync ниже цели. Сначала проверьте ограничение кадров.";
  if (sample.averageFps < goal * 0.9)
    return intro + "Средняя частота ниже цели. Снизьте прорисовку на два чанка и повторите тест в этом мире.";
  if (sample.p99Ms > 1500 / goal)
    return (
      intro +
      "Средний FPS близок к цели или выше, но встречались долгие кадры. Проверьте симуляцию и сравните группы модов."
    );
  return (
    intro +
    "Цель по средней частоте достигнута. Можно оставить текущие параметры и проверить стабильность повторным тестом."
  );
}
export function slowPerMinute(run: FrameStats) {
  return (run.over50Ms * 60000) / run.durationMs;
}
export function comparable(a: Run, b: Run) {
  return (
    a.key === b.key &&
    a.version === b.version &&
    a.loader === b.loader &&
    a.world !== undefined &&
    a.world === b.world &&
    a.fingerprint === b.fingerprint &&
    a.composition === b.composition &&
    !!a.fingerprint &&
    Math.abs(a.durationMs - b.durationMs) < 1000
  );
}
