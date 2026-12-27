import type { FrameStats, ProcessExit, VanillaMode } from "./api";

export const modeLabels: Record<VanillaMode, string> = {
  LEGACY: "Legacy Java",
  CJAVA: "CJAVA",
};

export type VanillaSample = FrameStats & {
  version: string;
  mode: VanillaMode;
  renderAgent: boolean;
  lwjglFix: boolean;
};

const key = "chelauncher.vanilla.frames.v1";
const limit = 6;

function isSample(sample: unknown): sample is VanillaSample {
  if (!sample || typeof sample !== "object") return false;
  const s = sample as VanillaSample;
  return typeof s.version === "string" && s.version.length <= 40
    && typeof s.mode === "string" && Object.hasOwn(modeLabels, s.mode)
    && typeof s.renderAgent === "boolean" && typeof s.lwjglFix === "boolean"
    && [s.frameCount, s.durationMs, s.averageFps, s.p95Ms, s.p99Ms, s.over50Ms, s.over100Ms]
      .every(n => Number.isFinite(n) && n >= 0)
    && s.frameCount >= 30 && s.durationMs >= 5000 && s.p95Ms <= s.p99Ms && s.p99Ms <= 1000
    && s.over100Ms <= s.over50Ms && s.over50Ms <= s.frameCount;
}

export function readSamples(): VanillaSample[] {
  try {
    const data: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(data) ? data.filter(isSample).slice(0, limit) : [];
  } catch { return []; }
}

export function saveSamples(samples: VanillaSample[]) {
  try {
    if (samples.length) localStorage.setItem(key, JSON.stringify(samples));
    else localStorage.removeItem(key);
  } catch { /* The in-memory result remains available. */ }
}

export function recordSample(previous: VanillaSample[], version: string, exit: ProcessExit) {
  const { vanilla, frameStats } = exit;
  if (!exit.success || !vanilla?.mode || vanilla.measurement !== "ACTIVE" || !frameStats) return previous;
  const sample = { ...frameStats, version, mode: vanilla.mode, renderAgent: vanilla.renderAgent, lwjglFix: vanilla.lwjglFix };
  if (!isSample(sample)) return previous;
  return [sample, ...previous.filter(s => s.version !== version || s.mode !== sample.mode)].slice(0, limit);
}

export function canRetryVanilla(exit: ProcessExit) {
  return !exit.success && !!exit.vanilla?.mode && (exit.vanilla.mode === "CJAVA" || exit.vanilla.measurement === "ACTIVE");
}

export function performanceSummary(exit: ProcessExit) {
  const info = exit.vanilla;
  if (!info?.mode || !exit.success) return "";
  if (exit.frameStats) {
    const stats = exit.frameStats;
    return `В среднем ${stats.averageFps.toLocaleString("ru-RU")} FPS`;
  }
  if (info.measurement === "ACTIVE") return "Для замера поиграйте в активном окне хотя бы 10 секунд";
  if (info.measurement === "UNAVAILABLE") return "Замер FPS недоступен для этой версии";
  if (info.mode === "CJAVA" && !info.renderAgent && !info.lwjglFix) {
    return "Оптимизация отрисовки недоступна для этой версии";
  }
  return "";
}
