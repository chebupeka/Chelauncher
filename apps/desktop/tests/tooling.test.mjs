import test from "node:test";
import assert from "node:assert/strict";
import {
  recommend,
  videoProposal,
  fpsGoals,
  presets,
  comparable,
  slowPerMinute,
  measuredAdvice,
  pretty,
  includeOlderSamples,
} from "../src/tuning.ts";
import { libraryMods } from "../src/modIndex.ts";
import { compareMods, sameIds, bytesLabel } from "../src/modAnalysis.ts";
const gpu = { name: "AMD Radeon(TM) 660M", vramMib: 2048, width: 2560, height: 1600, hz: 60 };
const pc = { gpu, cores: 6, threads: 12, totalMib: 14077, freeMib: 2500 };
test("hardware profiles honour bounds, resource contention, and discrete FPS steps", () => {
  for (const [preset] of presets)
    for (const totalMib of [3800, 7600, 16000, 64000]) {
      const goals = fpsGoals.map((goal) => recommend({ ...pc, totalMib }, gpu, preset, goal, 150));
      for (const [index, { values: v, memory }] of goals.entries()) {
        assert.ok(memory <= totalMib - 1024 && memory >= 1024);
        assert.ok(+v.simulationDistance >= 5 && +v.simulationDistance <= 10);
        assert.ok(+v.renderDistance >= 4 && +v.renderDistance <= 32);
        assert.equal(+v.maxFps % 10, 0);
        if (index) assert.ok(+v.renderDistance <= +goals[index - 1].values.renderDistance);
      }
    }
  assert.equal(recommend(pc, gpu, "balanced", 144, 0).values.maxFps, "150");
  assert.equal(recommend(pc, gpu, "laptop", 240, 0).values.maxFps, "60");
  assert.deepEqual(recommend(pc, gpu, "laptop", 240, 0), recommend(pc, gpu, "laptop", 60, 0));
  assert.equal(recommend(pc, undefined, "balanced", 60, 0).values.enableVsync, undefined);
});
test("old option formats never receive modern chunk counts or a frame limit", () => {
  for (const id of ["1.5.2", "1.6.4", "b1.7.3", "a1.2.6"]) {
    const { values } = recommend(pc, gpu, "fast", 144, 0, id);
    assert.equal(values.renderDistance, undefined);
    assert.equal(values.simulationDistance, undefined);
    assert.equal(values.maxFps, undefined);
    assert.equal(values.fancyGraphics, "false");
    assert.equal(values.clouds, "false");
  }
  assert.equal(recommend(pc, gpu, "balanced", 60, 28, "1.21.1").values.renderDistance, "8");
});
test("only known video keys change, switching the graphics preset requires a visual edit", () => {
  const suggestion = { maxFps: "120", graphicsPreset: '"custom"', extra: "true", cutoutLeaves: "false" };
  const current = { maxFps: "60", graphicsPreset: '"fancy"', cutoutLeaves: "false" };
  const { changes, options } = videoProposal(suggestion, current);
  assert.deepEqual(changes, [["maxFps", "120"]]);
  assert.ok(!options.some(([k]) => k === "graphicsPreset"));
  const edited = videoProposal(suggestion, { ...current, cutoutLeaves: "true" });
  assert.deepEqual(
    edited.changes.map(([k]) => k),
    ["maxFps", "graphicsPreset", "cutoutLeaves"],
  );
  assert.deepEqual(videoProposal(suggestion, {}).options, []);
});
test("benchmark comparisons require same scene and comparable lengths", () => {
  const a = {
    key: "abc",
    version: "1",
    loader: "FABRIC",
    durationMs: 60000,
    world: "flat",
    fingerprint: "a",
    over50Ms: 7,
  };
  assert.ok(comparable(a, { ...a, mode: "CJAVA" }));
  assert.ok(!comparable(a, { ...a, world: "world2" }));
  assert.ok(!comparable(a, { ...a, fingerprint: "b" }));
  assert.ok(!comparable(a, { ...a, durationMs: 40000 }));
  assert.equal(slowPerMinute(a), 7);
});
test("comparison pairs mods by declared id and detects versions and duplicates", () => {
  const preview = (id, name, version) => ({
    modIds: [id],
    provides: [],
    requires: [],
    enabled: true,
    name: id,
    filename: name,
    version,
  });
  const a = preview("a", "A.jar", "1"),
    b = preview("b", "B.jar", "1"),
    c = preview("a", "A2.jar", "2");
  const left = libraryMods([], [a, b]),
    right = libraryMods([], [c]);
  assert.deepEqual(
    compareMods(left, right).map((r) => r.change),
    ["changed", "left"],
  );
  assert.deepEqual(compareMods(left, left), []);
  assert.equal(sameIds(libraryMods([], [a, c])).length, 1);
  assert.equal(bytesLabel(1024), "1 КБ");
});

test("recommendations distinguish a capped world run from missing or stale data", () => {
  const video = { maxFps: "60", renderDistance: "10", enableVsync: "true" };
  const a = {
    key: "inst",
    loader: "FABRIC",
    world: "Test",
    fingerprint: "a",
    durationMs: 60000,
    omitted: [],
    averageFps: 59,
    p99Ms: 28,
    video,
  };
  assert.match(measuredAdvice([a], "inst", video, 120, 60), /Лимит FPS/);
  assert.match(measuredAdvice([a], "inst", video, 60, 60), /долгие кадры/);
  for (const sample of [
    { ...a, world: "Меню" },
    { ...a, key: "other" },
    { ...a, omitted: ["one"] },
    { ...a, video: { ...video, maxFps: "150" } },
  ]) {
    assert.equal(measuredAdvice([sample], "inst", video, 120, 60), "");
  }
  assert.equal(pretty("renderDistance", "4"), "4 чанка");
  assert.equal(pretty("simulationDistance", "12"), "12 чанков");
  assert.equal(pretty("renderDistance", "21"), "21 чанк");
  assert.equal(recommend(pc, gpu, "low", 60, 4, "26.3").memory, 4096);
});
test("archive only attaches matching Vanilla samples and never invents their date", () => {
  const old = { version: "1.21.1", mode: "CJAVA", durationMs: 10000, frameCount: 600, averageFps: 60 };
  assert.equal(includeOlderSamples([], [old], "id", "1.21.1", "FORGE").length, 0);
  assert.equal(includeOlderSamples([], [old], "id", "1.20", "VANILLA").length, 0);
  const items = includeOlderSamples([], [old], "id", "1.21.1", "VANILLA");
  assert.equal(items.length, 1);
  assert.equal(items[0].date, 0);
  assert.equal(items[0].legacySample, true);
  assert.equal(includeOlderSamples([{ ...old, key: "id" }], [old], "id", "1.21.1", "VANILLA").length, 1);
});
