import test from "node:test";
import assert from "node:assert/strict";
import { timePlayed, readCards, toggleCard, pinnedOrder, palette, themes } from "../src/personalization.ts";
test("last played uses calendar dates and ignores future or corrupt values", () => {
  const now = new Date(2026, 1, 1, 0, 10).getTime();
  assert.match(timePlayed(now - 1200000, now), /^Вчера/);
  assert.match(timePlayed(now, now), /^Сегодня/);
  for (const t of [NaN, undefined, -1, now + 120000]) assert.equal(timePlayed(t, now), "");
});
test("pins only affect visible packs and unpin restores stable library order", () => {
  const cards = readCards("broken");
  const items = ["a", "b", "c", "d"].map((id) => ({ id }));
  const current = toggleCard(toggleCard(cards, "c"), "b");
  assert.deepEqual(
    pinnedOrder(items, current.pins).map((e) => e.id),
    ["b", "c", "a", "d"],
  );
  assert.deepEqual(
    pinnedOrder(items.slice(2), current.pins).map((e) => e.id),
    ["c", "d"],
  );
  assert.deepEqual(toggleCard(current, "b").pins, ["c"]);
  assert.deepEqual(
    items.map((e) => e.id),
    ["a", "b", "c", "d"],
  );
});
test("all custom themes keep dark labels readable", () => {
  for (const value of [...themes.map((t) => t[2]), "#000000", "#0000ff", "#ff0000", "#fff555", "bad"]) {
    const color = palette(value)["--accent"];
    const rgb = color
      .slice(1)
      .match(/../g)
      .map((v) => parseInt(v, 16) / 255);
    const Y = rgb.map((n) => (n < 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4));
    assert.ok(Y[0] * 0.2126 + Y[1] * 0.7152 + Y[2] * 0.0722 >= 0.39, color);
  }
});
