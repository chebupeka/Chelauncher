import test from "node:test";
import assert from "node:assert/strict";
import { filterLibrary, installedIndex, libraryMods, projectNameKey, projectTitle } from "../src/modIndex.ts";

function record(id, projectName, extra = {}) {
  return { id, filename: id + ".jar", enabled: true, projectName, displayName: projectName, ...extra };
}
function preview(id, name, extra = {}) {
  return { filename: id + ".jar", enabled: true, name, modIds: [id], provides: [], requires: [], ...extra };
}

test("A site-specific loader list does not hide a mod already in this pack", () => {
  const mods = libraryMods([record("lib", "Cloth Config API", { modrinthProjectId: "9s6osm5g" })], []);
  const find = installedIndex(mods);
  const cf = { provider: "curseforge", projectId: "348521", name: "Cloth Config API (Fabric/Forge/NeoForge)" };
  assert.equal(find(cf), mods[0]);
  assert.equal(find({ ...cf, provider: "modrinth", projectId: "9s6osm5g", name: "Renamed" }), mods[0]);
  assert.equal(find({ ...cf, name: "Cloth Config API Extra" }), undefined);
  assert.equal(find({ ...cf, name: "Cloth" }), undefined);
  assert.equal(installedIndex([])(cf), undefined);
});

test("Clean project titles keep meaningful suffixes and non-English text", () => {
  assert.equal(projectTitle(" Main [Fabric and Forge] (NeoForge) "), "Main");
  assert.equal(projectTitle("Just Enough Items (JEI) [Fabric]"), "Just Enough Items (JEI)");
  assert.equal(projectTitle("Quilted (Fabric API)"), "Quilted (Fabric API)");
  assert.equal(projectTitle("Fabric API"), "Fabric API");
  assert.equal(projectNameKey("Лучший-мод! (Quilt)"), "лучшиймод");
  assert.equal(projectNameKey("Мод 2 [Forge]"), "мод2");
});

test("JAR metadata is matched case-insensitively without losing icons or duplicating a record", () => {
  const [managed, manual, extra] = libraryMods([
    record("core", "Mod Core", { filename: "CORE.jar", projectId: 456, enabled: false }),
  ], [
    preview("core", "Core lib", { iconUrl: "logo", version: "3.2.1" }),
    preview("tree_feller", "Tree Feller", { enabled: false }),
  ]);
  assert.equal(extra, undefined);
  assert.equal(managed.icon, "logo");
  assert.equal(managed.version, "3.2.1");
  assert.equal(managed.enabled, false);
  assert.equal(managed.source, "CurseForge");
  assert.equal(manual.source, "Локальный");
  assert.equal(manual.record, undefined);
  const find = installedIndex([managed, manual]);
  assert.equal(find({ provider: "curseforge", projectId: "456", name: "New name" }), managed);
  assert.equal(find({ name: "Tree Feller [Fabric]" }), manual);
  assert.equal(find({ name: "Fancy tree mod", projectUrl: "https://modrinth.com/mod/tree-feller/" }), manual);
  assert.equal(find({ name: "Tree" }), undefined);
});

test("Links deduplicate provider edges and declared requirements in both directions", () => {
  const [root, lib, independent] = libraryMods([
    record("root", "Top", { requiredDependencies: ["lib", "lib", "missing"] }),
    record("lib", "Base"), record("independent", "No links"),
  ], [
    preview("root", "Top", { requires: ["root", "lib", "alias", "minecraft", "java"] }),
    preview("lib", "Base", { provides: ["alias"] }),
  ]);
  assert.deepEqual(root.dependencies, ["lib"]);
  assert.deepEqual(lib.dependants, ["root"]);
  assert.deepEqual(independent.dependants, []);
  assert.deepEqual(filterLibrary([root, lib, independent], "", "libraries", "name"), [lib]);
});

test("Search combines tokens across names, source, versions, file names and mod identifiers", () => {
  const mods = libraryMods([
    record("a", "Pack 12", { enabled: false, projectId: 42 }),
    record("b", "Pack 2", { filename: "more-lights-1.21.1.jar", modrinthProjectId: "12a" }),
  ], [preview("brightness", "Light", { filename: "more-lights-1.21.1.jar", version: "2.0.5" })]);
  const keys = (q, f = "all", order = "name") => filterLibrary(mods, q, f, order).map(m => m.key);
  assert.deepEqual(keys(""), ["b", "a"]);
  assert.deepEqual(keys("Pack", "disabled"), ["a"]);
  assert.deepEqual(keys("  modRINTH  brightness 2.0.5  ", "active"), ["b"]);
  assert.deepEqual(keys("More lights 1.21.1.jar"), ["b"]);
  assert.deepEqual(keys("curseforge", "active"), []);
  assert.deepEqual(keys("  ", "all", "newest"), ["b", "a"]);
  assert.deepEqual(mods.map(m => m.key), ["a", "b"]);
});
