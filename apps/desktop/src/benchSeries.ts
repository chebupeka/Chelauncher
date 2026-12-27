import type { InstalledMod } from "./api";
import type { Run } from "./tuning";

export type Phase = "before" | "after";
export type Pass = { phase: Phase; round: number };
/** Alternate A/B and B/A so the second variant doesn't always get warm caches. */
export function passes(paired: boolean, repetitions: 1 | 3): Pass[] {
  const result: Pass[] = [];
  for (let round = 1; round <= repetitions; round++) {
    const phases: Phase[] = !paired ? ["after"] : round % 2 === 1 ? ["before", "after"] : ["after", "before"];
    for (const phase of phases) result.push({ phase, round });
  }
  return result;
}

/** All enabled dependants that would lose a required mod in the test copy. */
export function dependants(mods: InstalledMod[], omitted: Set<string>) {
  const needed = new Set(omitted);
  const clients = new Map<string, string[]>();
  for (const mod of mods) {
    if (!mod.enabled) continue;
    for (const id of mod.requiredDependencies ?? []) {
      const group = clients.get(id) ?? [];
      group.push(mod.id);
      clients.set(id, group);
    }
  }
  for (const key of needed) for (const child of clients.get(key) ?? []) needed.add(child);
  return mods.filter((m) => needed.has(m.id) && !omitted.has(m.id));
}

function sameSetup(first: Run, next: Run) {
  return (
    first.key === next.key &&
    first.loader === next.loader &&
    first.version === next.version &&
    first.world === next.world &&
    !!first.fingerprint &&
    first.fingerprint === next.fingerprint &&
    !!first.composition &&
    first.composition === next.composition &&
    Math.abs(first.durationMs - next.durationMs) < 1000 &&
    Object.keys(first.video ?? {}).length === Object.keys(next.video ?? {}).length &&
    Object.entries(first.video ?? {}).every(([key, v]) => next.video?.[key] === v)
  );
}
function facts(group: Run[]) {
  if (!group.length) return;
  const first = group[0];
  if (
    !group.every(
      (r) =>
        first.mode === r.mode &&
        first.javaMajor === r.javaMajor &&
        first.heapMib === r.heapMib &&
        JSON.stringify(r.omitted ?? []) === JSON.stringify(first.omitted ?? []),
    )
  )
    return;
  const sorted = (read: (r: Run) => number) => group.map(read).sort((a, b) => a - b);
  const mid = Math.floor(group.length / 2);
  const rates = sorted((r) => r.averageFps);
  if (!rates[0]) return;
  return {
    fps: rates[mid],
    min: rates[0],
    max: rates[rates.length - 1],
    p99: sorted((r) => r.p99Ms)[mid],
    label: first.mode,
    omitted: first.omitted?.length ?? 0,
  };
}
/** Never pool partial series, unrelated worlds, or samples with changing packs. */
export function seriesResult(runs: Run[], selected: Run) {
  const count = selected.repetitions;
  if (!selected.series || !selected.phase || (count !== 1 && count !== 3)) return;
  const group = runs.filter((r) => r.series === selected.series);
  if (!group.every((r) => r.repetitions === count && r.paired === selected.paired && sameSetup(selected, r))) return;
  const before = group.filter((r) => r.phase === "before"),
    after = group.filter((r) => r.phase === "after");
  const valid = (items: Run[]) =>
    items.length === count &&
    Array.from({ length: count }, (_, i) => i + 1).every((n) => items.some((r) => r.round === n));
  if (!valid(after) || (selected.paired ? !valid(before) : before.length !== 0)) return;
  const control = facts(before),
    variant = facts(after);
  if (!variant || (selected.paired && !control)) return;
  if (count === 1 && !control) return;
  return {
    count,
    control,
    variant,
    delta: control ? (variant.fps / control.fps - 1) * 100 : undefined,
    overlap: control && count === 3 && variant.min <= control.max && control.min <= variant.max,
    capped: group.some((r) => {
      const limit = Number(r.video?.maxFps);
      return (limit > 0 && limit < 260 && r.averageFps >= limit * 0.97) || r.video?.enableVsync === "true";
    }),
  };
}
