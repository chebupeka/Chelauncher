import assert from "node:assert/strict";
import test from "node:test";
import { blockedReason, effectiveBoostOptions, installedEngine } from "../src/boostRules.ts";
import { RequestCache } from "../src/requestCache.ts";

const ids = ["c2me", "dynamic-fps", "scalablelux", "cull-leaves", "badoptimizations", "memoryleakfix", "lmd", "exordium", "voxy", "engine-extra"];
const extras = ids.map(id => ({ id, slugs: [id], coreBuild: id === "voxy" ? "Sodium" : null, vulkanIncompatible: id === "exordium" }));

test("every checkbox combination yields the same renderer and available extras as the controls", () => {
  for (const loader of ["FABRIC", "QUILT", "FORGE", "NEO_FORGE"]) {
    const engines = loader === "FORGE" ? [{ id: "AUTO" }] : [{ id: "AUTO" }, { id: "VULKAN" }];
    for (const engine of ["AUTO", "VULKAN"]) {
      const expected = loader === "FORGE" ? "AUTO" : engine;
      for (let mask = 0; mask < 2 ** ids.length; ++mask) {
        const picked = ids.filter((_, n) => mask & (1 << n));
        const input = { engine, extras: [...picked, ...picked, "retired"] };
        const options = effectiveBoostOptions(input, { engines, extras }, loader, "1.21.1");
        assert.equal(options.engine, expected);
        assert.deepEqual(options.extras, picked.filter(id =>
          !(expected === "VULKAN" && ["voxy", "exordium"].includes(id)) &&
          !(["FORGE", "NEO_FORGE"].includes(loader) && ["c2me", "voxy"].includes(id))));
      }
    }
  }
});

test("incomplete metadata never rejects an unknown build, alternatives remain eligible", () => {
  const support = new Map([
    ["voxy", { game_versions: ["1.21.11"], loaders: ["fabric"] }],
    ["sodium-extra", { game_versions: ["1.21.1"], loaders: ["fabric"] }],
    ["vulkanmod-extra", { game_versions: ["1.21.1"], loaders: ["fabric"] }],
  ]);
  assert.ok(blockedReason(extras[8], "AUTO", "FABRIC", "1.21.1", support));
  assert.equal(blockedReason(extras[8], "AUTO", "QUILT", "1.21.11", support), "");
  assert.equal(blockedReason(extras[9], "AUTO", "NEO_FORGE", "1.21.1", support), "");
  assert.ok(blockedReason(extras[9], "VULKAN", "NEO_FORGE", "1.21.1", support));
  assert.equal(blockedReason(extras[8], "AUTO", "FABRIC", "1.21.1"), "");
  assert.ok(blockedReason({ id: "asyncparticles" }, "VULKAN", "NEO_FORGE", "1.21.1"));
  assert.equal(blockedReason({ id: "asyncparticles" }, "VULKAN", "FABRIC", "1.21.1"), "");
});

test("an inactive renderer cannot override the active one", () => {
  const disabled = { enabled: false, projectName: "Sodium" };
  assert.equal(installedEngine({ managedMods: [disabled] }), undefined);
  assert.equal(installedEngine({ managedMods: [disabled, { enabled: true, modrinthProjectId: "JYQhtZtO" }] }), "VULKAN");
  assert.equal(installedEngine({ managedMods: [{ enabled: true, projectName: "Sodium Extra" }] }), undefined);
});

test("duplicate searches share work, failures retry, and late errors cannot remove a refreshed result", async () => {
  const cache = new RequestCache(2, 60_000);
  let rejectOld;
  const old = cache.get("key", () => new Promise((_, reject) => { rejectOld = reject; }));
  assert.equal(old, cache.get("key", () => assert.fail()));
  const fresh = cache.get("key", async () => 1, true);
  rejectOld(new Error("network"));
  await assert.rejects(old);
  assert.equal(fresh, cache.get("key", () => assert.fail()));
  await assert.rejects(cache.get("retry", async () => { throw Error("offline"); }));
  assert.equal(await cache.get("retry", async () => 2), 2);
  assert.equal(await cache.get("third", async () => 3), 3);
  assert.equal(await cache.get("key", async () => 4), 4);
});
