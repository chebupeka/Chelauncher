import test from "node:test";
import { skinDimensions } from "../src/wardrobe/png.ts";

test("reject oversized or malformed PNGs before decoding pixels", () => {
  const view = Buffer.alloc(33);
  view.set([137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82]);
  view.writeUInt32BE(64, 16);
  view.writeUInt32BE(32, 20);
  assert.deepEqual(skinDimensions(view), { width: 64, height: 32 });
  view.writeUInt32BE(1024, 16);
  view.writeUInt32BE(1024, 20);
  assert.equal(skinDimensions(view).height, 1024);
  view.writeUInt32BE(20_000, 20);
  assert.throws(() => skinDimensions(view));
  assert.throws(() => skinDimensions(Buffer.alloc(2)));
  assert.throws(() => skinDimensions(Buffer.alloc(1024 * 1024 + 1)));
});
import assert from "node:assert/strict";
import {
  designId,
  palettes,
  designCount,
  designAt,
  designPixels,
  parameters,
  styles,
  variantsPerStyle,
} from "../src/wardrobe/designs.ts";
import { dataUrl, pngBytes, historyExpiry } from "../src/wardrobe/library.ts";

test("the catalogue uses an invertible palette stride and valid filtered IDs", () => {
  assert.equal(variantsPerStyle * styles.length, designCount);
  let a = variantsPerStyle,
    b = 4829717;
  while (b) {
    [a, b] = [b, a % b];
  }
  assert.equal(a, 1);
  assert.throws(() => designAt(-1));
  assert.throws(() => designAt(variantsPerStyle, 0));
  for (let i = 0; i < styles.length; i++) {
    assert.equal(parameters(designAt(variantsPerStyle - 1, i)).style, i);
  }
  assert.equal(designAt(variantsPerStyle - 1, styles.length - 1), designCount - 1);
});
test("specific outfit choices can be shared by number without changing other details", () => {
  for (const style of styles.keys()) {
    for (const n of [0, 1, 7, 128, 1340, 40960, variantsPerStyle - 1]) {
      const index = designAt(n, style),
        base = parameters(index);
      assert.equal(designId(base), index);
      for (const [part, colors] of Object.entries(palettes)) {
        for (const color of colors) {
          const changed = { ...base, [part]: color };
          const next = designId(changed);
          assert.deepEqual(parameters(next), changed);
        }
      }
      for (const alt of styles.keys()) {
        const next = { ...base, style: alt };
        assert.deepEqual(parameters(designId(next)), next);
      }
    }
  }
  assert.throws(() => designId({ ...parameters(1), cut: 8 }));
  assert.throws(() => designId({ ...parameters(2), iris: -42 }));
});
test("each outfit has both eyes visible and no paint on the unused narrow arm UVs", () => {
  for (const style of styles.keys()) {
    for (let cut = 0; cut < 8; cut++) {
      const recipe = { ...parameters(style), cut };
      const image = designPixels(designId(recipe), true);
      const pixel = (u, v) => image.slice((u + 64 * v) * 4, (u + 64 * v + 1) * 4);
      for (const x of [42, 45]) {
        assert.equal(pixel(x, 12)[3], 0);
        const [r, g, b] = pixel(x - 32, 13);
        assert.equal((r << 16) + (g << 8) + b, recipe.iris);
      }
      for (let y = 36; y < 48; y++) for (let x = 54; x < 56; x++) assert.equal(pixel(x, y)[3], 0);
      for (let y = 52; y < 64; y++) for (let x = 62; x < 64; x++) assert.equal(pixel(x, y)[3], 0);
    }
  }
});
test("classic and slim UV maps cover all base faces and leave slim arm margins transparent", () => {
  for (let i = 0; i < styles.length; i++)
    for (const slim of [true, false]) {
      const pixels = designPixels(designAt(276, i), slim);
      assert.equal(pixels.length, 64 * 64 * 4);
      const alpha = (x, y) => pixels[(y * 64 + x) * 4 + 3];
      for (const [x, y, w, h, d] of [
        [0, 0, 8, 8, 8],
        [16, 16, 8, 12, 4],
        [0, 16, 4, 12, 4],
        [16, 48, 4, 12, 4],
        [40, 16, slim ? 3 : 4, 12, 4],
        [32, 48, slim ? 3 : 4, 12, 4],
      ]) {
        for (let v = y; v < y + d + h; v++)
          for (let u = v < y + d ? x + d : x; u < (v < y + d ? x + d + 2 * w : x + 2 * (w + d)); u++)
            assert.equal(alpha(u, v), 255);
      }
      assert.equal(alpha(54, 22), slim ? 0 : 255);
      assert.equal(alpha(46, 57), slim ? 0 : 255);
      assert.equal(alpha(0, 0), 0);
    }
  assert.deepEqual(designPixels(0), designPixels(0));
  assert.notDeepEqual(designPixels(0), designPixels(designCount - 1));
});
test("skin bytes round trip without dropping large blocks, history capped per record", () => {
  const data = Uint8Array.from({ length: 500000 }, (_, i) => i % 256);
  assert.deepEqual(pngBytes(dataUrl(data)), data);
  const items = Array.from({ length: 67 }, (_, i) => ({ used: i }));
  assert.deepEqual(
    historyExpiry(items).map((e) => e.used),
    [6, 5, 4, 3, 2, 1],
  );
  assert.throws(() => pngBytes("https://example.invalid/skin"));
});
