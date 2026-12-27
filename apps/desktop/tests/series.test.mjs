import test from "node:test";
import assert from "node:assert/strict";
import { usesVulkanMod } from "../src/boostRules.ts";
import { dependants, passes, seriesResult } from "../src/benchSeries.ts";

test("recognize active Vulkan renderers without flagging unrelated extras", () => {
  const local = { enabled: true, filename: "VulkanMod_1.21.1-0.1.jar" };
  assert.ok(usesVulkanMod(local));
  assert.ok(usesVulkanMod({ ...local, filename: "other.jar", modrinthProjectId: "JYQhtZtO" }));
  assert.ok(usesVulkanMod({ ...local, filename: "custom.jar", projectName: "VulkanMod Reforged" }));
  assert.equal(usesVulkanMod({ ...local, enabled: false }), false);
  assert.equal(usesVulkanMod({ ...local, filename: "vulkanmodextra.jar" }), false);
});
function sample() {
  return passes(true, 3).map(({ phase, round }) => ({
    phase,
    round,
    paired: true,
    repetitions: 3,
    key: "test",
    series: "one",
    world: "world",
    version: "1.21.1",
    loader: "FABRIC",
    composition: "same",
    fingerprint: "a",
    durationMs: 60000,
    video: { maxFps: "260" },
    mode: phase,
    omitted: phase === "before" ? [] : ["client.jar"],
    p99Ms: 20 + round,
    averageFps: (phase === "before" ? [85, 90, 80] : [105, 100, 110])[round - 1],
  }));
}
test("counterbalanced benchmark reports median and range from matching runs", () => {
  const data = sample();
  assert.deepEqual(
    data.map((x) => x.phase),
    ["before", "after", "after", "before", "before", "after"],
  );
  const result = seriesResult(data, data[5]);
  assert.equal(result.control.fps, 85);
  assert.equal(result.variant.fps, 105);
  assert.equal(result.control.min, 80);
  assert.equal(result.variant.p99, 22);
  assert.equal(Math.round(result.delta), 24);
  assert.equal(result.overlap, false);
  assert.equal(result.capped, false);
  assert.deepEqual(passes(false, 1), [{ phase: "after", round: 1 }]);
  const solo = data.filter((x) => x.phase === "after").map((r) => ({ ...r, paired: false }));
  assert.equal(seriesResult(solo, solo[0]).variant.fps, 105);
});
test("no aggregate survives a missing pass, source change or inconsistent A/B exclusion", () => {
  const data = sample();
  assert.equal(seriesResult(data.slice(1), data[1]), undefined);
  for (const change of [
    { composition: "changed" },
    { version: "other" },
    { heapMib: 3072 },
    { javaMajor: 21 },
    { fingerprint: "changed" },
    { video: { maxFps: "60" } },
    { omitted: [] },
    { round: 1 },
    { series: "two" },
  ]) {
    const altered = data.map((r, i) => (i === 5 ? { ...r, ...change } : r));
    assert.equal(seriesResult(altered, altered[0]), undefined);
  }
  const limited = data.map((r) => ({ ...r, video: { maxFps: "100" } }));
  limited[5].averageFps = 80;
  const result = seriesResult(limited, limited[5]);
  assert.ok(result.capped && result.overlap);
});
test("transitive dependency closure only follows active clients, even in a cycle", () => {
  const mod = (id, requiredDependencies = [], enabled = true) => ({ id, requiredDependencies, enabled });
  const all = [
    mod("lib"),
    mod("first", ["lib", "second"]),
    mod("second", ["first"]),
    mod("disabled", ["lib"], false),
    mod("unrelated"),
  ];
  const initial = new Set(["lib"]);
  assert.deepEqual(
    dependants(all, initial).map((m) => m.id),
    ["first", "second"],
  );
  assert.deepEqual([...initial], ["lib"]);
});
