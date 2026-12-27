import test from "node:test";
import assert from "node:assert/strict";
import { canRetryVanilla, performanceSummary, readSamples, recordSample, saveSamples } from "../src/vanillaPerformance.ts";

function completed(mode = "CJAVA") {
  return {
    success: true,
    vanilla: { mode, renderAgent: mode === "CJAVA", lwjglFix: false, measurement: "ACTIVE" },
    frameStats: { frameCount: 600, durationMs: 10000, averageFps: 60, p95Ms: 20, p99Ms: 25, over50Ms: 3, over100Ms: 1 },
  };
}

test("baseline and enhanced results stay separate by version and mode", () => {
  let records = recordSample([], "1.21.1", completed("LEGACY"));
  records = recordSample(records, "1.21.1", completed());
  records = recordSample(records, "26.1.2", completed());
  assert.equal(records.length, 3);
  const updated = completed();
  updated.frameStats.averageFps = 65;
  records = recordSample(records, "1.21.1", updated);
  assert.equal(records.length, 3);
  assert.equal(records[0].averageFps, 65);
  assert.equal(records[2].mode, "LEGACY");
  for (let n = 0; n < 10; n++) records = recordSample(records, "1.21." + n, updated);
  assert.equal(records.length, 6);
  assert.equal(performanceSummary(updated), "В среднем 65 FPS");
});

test("incomplete or failed sessions do not overwrite a successful measurement", () => {
  const prior = recordSample([], "1.21.1", completed());
  const invalid = completed();
  invalid.frameStats.p99Ms = 5;
  assert.equal(recordSample(prior, "1.21.1", invalid), prior);
  const failed = { ...completed(), success: false };
  assert.equal(recordSample(prior, "1.21.1", failed), prior);
  assert.equal(recordSample(prior, "1.21.1", { success: true }), prior);
  assert.equal(performanceSummary({ success: true }), "");
  assert.match(performanceSummary({ ...completed(), frameStats: null }), /активном окне/);
  const unsupported = { mode: "CJAVA", measurement: "DISABLED", renderAgent: false, lwjglFix: false };
  assert.match(performanceSummary({ success: true, vanilla: unsupported }), /отрисовки недоступна/);
  assert.equal(performanceSummary({ success: true, vanilla: { ...unsupported, mode: "LEGACY" } }), "");
});

test("retry only offered for failed vanilla launches with active enhancements or measurement", () => {
  assert.equal(canRetryVanilla(completed()), false);
  assert.equal(canRetryVanilla({ success: false }), false);
  const failed = { ...completed("LEGACY"), success: false };
  assert.equal(canRetryVanilla(failed), true);
  failed.vanilla.measurement = "UNAVAILABLE";
  assert.equal(canRetryVanilla(failed), false);
  assert.match(performanceSummary({ ...failed, success: true, frameStats: null }), /недоступен/);
  failed.vanilla.measurement = "DISABLED";
  assert.equal(canRetryVanilla(failed), false);
  failed.vanilla.mode = "CJAVA";
  assert.equal(canRetryVanilla(failed), true);
});

test("bad or unavailable local storage never interrupts launch", () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  let stored = "not json";
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true, value: {
      getItem: () => stored,
      setItem: (_, value) => { stored = value; },
      removeItem: () => { stored = null; },
    },
  });
  try {
    assert.deepEqual(readSamples(), []);
    stored = '[null, {"mode":"CJAVA"}]';
    assert.deepEqual(readSamples(), []);
    const records = recordSample([], "1.21.1", completed());
    saveSamples(records);
    assert.deepEqual(readSamples(), records);
    saveSamples([]);
    assert.deepEqual(readSamples(), []);
    Object.defineProperty(globalThis, "localStorage", { configurable: true, get: () => { throw new Error("disabled"); } });
    assert.deepEqual(readSamples(), []);
    saveSamples(records);
  } finally {
    if (original) Object.defineProperty(globalThis, "localStorage", original);
    else delete globalThis.localStorage;
  }
});
