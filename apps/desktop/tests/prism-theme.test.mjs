import test from "node:test";
import assert from "node:assert/strict";
import { readTheme, themes, themeIds } from "../src/prism/theme.ts";

test("the first launch and the previous preference format use C", () => {
  for (const value of [undefined, null, {}, [], "unknown", "c", 1, "__proto__"]) {
    assert.equal(readTheme(value), "C");
  }
  assert.deepEqual(themeIds.map(readTheme), ["A", "B", "C"]);
});

test("every theme has an independent flight and a matching cutout", () => {
  for (const key of ["sky", "tunnel", "dawn", "stamp", "route"]) {
    assert.equal(new Set(themeIds.map(id => themes[id][key])).size, themeIds.length);
  }
  assert.ok(themes.A.radius < themes.C.radius);
});
