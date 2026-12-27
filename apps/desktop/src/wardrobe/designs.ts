/**
 * Original 64x64 skin designs drawn on the UV nets of six cuboids.
 * The catalogue is a mixed-radix index. Only the visible page becomes pixels.
 */
import { outfit } from "./outfits.ts";

export const styles = [
  "Путник",
  "Астроном",
  "Самурай",
  "Механик",
  "Полярник",
  "Скейтбордист",
  "Алхимик",
  "Пилот",
  "Рыцарь",
  "Садовник",
  "Диджей",
  "Мореплаватель",
];
// One embroidered emblem per outfit. No downloaded base textures.
const crests = [
  ["..A...", ".AAA..", "A.A.A.", "..A...", "..A..."],
  ["..A...", "A.A.A.", ".ABA..", "A.A.A.", "..A..."],
  ["A...A.", ".ABA..", "..B...", ".ABA..", "A...A."],
  ["A...A.", "AA.AA.", ".ABA..", "..AA..", "...AA."],
  ["A.A.A.", ".AAA..", "AABAA.", ".AAA..", "A.A.A."],
  ["..AAA.", ".AA...", "AAAAA.", "..AA..", ".A...."],
  ["..AA..", "..BB..", ".A..A.", "AABBBA", ".AAAA."],
  ["A....A", "AA..AA", ".ABBA.", "..AA..", "......"],
  [".AAAA.", ".ABBA.", ".ABBA.", "..AA..", "......"],
  ["..AAA.", ".ABAA.", ".AAA..", "..A...", ".A...."],
  [".AAAA.", ".A..A.", ".A..A.", "AA.BA.", "AA.BB."],
  ["..AA..", "A.AA.A", "..AA..", "A.AA.A", ".AAAA."],
];
const jacket = [
  0xce344a, 0xd95634, 0xe29d26, 0xdbbc48, 0x899f36, 0x409a61, 0x27745b, 0x218a8d, 0x3da5cf, 0x426bab, 0x283e74,
  0x493fa6, 0x8654c1, 0x9b5099, 0xc55890, 0x712e57, 0x985032, 0x634534, 0xc29976, 0xe0d5be, 0xcbd3e1, 0x7d8b94,
  0x484458, 0x282837,
];
const skin = [0xffe2c6, 0xf2bd94, 0xe8a575, 0xd88c62, 0xbb7353, 0x975638, 0x754532, 0x4c3029];
const hair = [
  0x302536, 0x5b3930, 0x84512e, 0xb14f2d, 0xd99a51, 0xf6d385, 0xebe4d9, 0x906ac7, 0xcc6090, 0x477ac4, 0x389d98,
  0x888889,
];
const trim = [
  0xffd85c, 0xff8844, 0xff6475, 0xf2a4d5, 0xbc8df4, 0x799afa, 0x59d3ff, 0x65efda, 0x9adb75, 0xf3edda, 0xb6bacb,
  0x242135,
];
const eyes = [0x84442a, 0x404052, 0x4084ca, 0x398063, 0xb87333, 0x7755aa, 0x2d99a2, 0xa44258];
const pants = [0x40394c, 0x425979, 0x304966, 0x72594d, 0x3a584f, 0x40415e, 0x754f65, 0x82858b];
const cuts = 8;
export const palettes = { base: jacket, accent: trim, jeans: pants, face: skin, locks: hair, iris: eyes };
export type AppearanceColors = keyof typeof palettes;
const stride = 4829717,
  inverse = 2067773,
  styleOffset = 123457;
export const variantsPerStyle =
  jacket.length * skin.length * hair.length * trim.length * eyes.length * pants.length * cuts;
export const designCount = styles.length * variantsPerStyle;
export function designAt(index: number, style?: number) {
  const limit = style === undefined ? designCount : variantsPerStyle;
  if (!Number.isSafeInteger(index) || index < 0 || index >= limit || (style !== undefined && !styles[style]))
    throw new RangeError("Номер образа за пределами каталога");
  return style === undefined ? index : index * styles.length + style;
}
export function designName(id: number) {
  return styles[id % styles.length] + " №" + (id + 1);
}
export function parameters(id: number) {
  const style = designAt(id) % styles.length;
  // A stride coprime to the product (whose only factors are 2 and 3) is a permutation.
  let n = (Math.floor(id / styles.length) * stride + style * styleOffset) % variantsPerStyle;
  const pick = (count: number) => {
    const index = n % count;
    n = Math.floor(n / count);
    return index;
  };
  return {
    style,
    base: jacket[pick(jacket.length)],
    face: skin[pick(skin.length)],
    locks: hair[pick(hair.length)],
    accent: trim[pick(trim.length)],
    iris: eyes[pick(eyes.length)],
    jeans: pants[pick(pants.length)],
    cut: pick(cuts),
  };
}
export type Design = ReturnType<typeof parameters>;
// Reverse the catalogue permutation after changing any part, keeping a single
// stable shareable number, without searching through millions of images.
export function designId(choice: Design): number {
  const { style, base, face, locks, accent, iris, jeans, cut } = choice;
  if (!Number.isInteger(cut) || cut < 0 || cut >= cuts || !Number.isInteger(style) || !styles[style]) {
    throw new RangeError("Некорректный стиль или причёска");
  }
  let n = cut;
  for (const [colors, value] of [
    [pants, jeans],
    [eyes, iris],
    [trim, accent],
    [hair, locks],
    [skin, face],
    [jacket, base],
  ] as const) {
    const index = colors.indexOf(value);
    if (index < 0) throw new RangeError("Цвет не из палитры");
    n = n * colors.length + index;
  }
  return designAt(((n + variantsPerStyle - style * styleOffset) * inverse) % variantsPerStyle, style);
}
export function designPixels(id: number, slim = false) {
  const { style, base, face, locks, accent, iris, jeans, cut } = parameters(id);
  const bytes = new Uint8ClampedArray(64 * 64 * 4);
  const ink = 0x221f2b,
    ivory = 0xfff2d9;
  const rect = (x: number, y: number, w: number, h: number, color: number, light = 0) => {
    for (let v = y; v < y + h; v++)
      for (let u = x; u < x + w; u++) {
        const i = 4 * (u + 64 * v);
        bytes[i] = (color >> 16) + light;
        bytes[i + 1] = ((color >> 8) & 255) + light;
        bytes[i + 2] = (color & 255) + light;
        bytes[i + 3] = 255;
      }
  };
  const box = (x: number, y: number, w: number, h: number, d: number, c: number) => {
    rect(x + d, y, w, d, c, 17);
    rect(x + d + w, y, w, d, c, -29);
    rect(x, y + d, d, h, c, -12);
    rect(x + d, y + d, w, h, c);
    rect(x + d + w, y + d, d, h, c, -24);
    rect(x + d + w + d, y + d, w, h, c, -9);
  };
  // Hair wraps under the head overlay. Keep the face visible under every hat.
  box(0, 0, 8, 8, 8, locks);
  rect(16, 0, 8, 8, face, -21);
  rect(6, 11, 12, 5, face, -15);
  rect(8, 10, 8, 6, face);
  rect(7, 12, 1, 2, face, 8);
  rect(16, 12, 1, 2, face, 8);
  rect(8, 9, 8, 2, locks, -14);
  rect(8, 10, 1, 2, locks);
  rect(15, 10, 1, 2, locks);
  for (let i = 0; i < 8; i++) {
    const length = [1, 2, 1, 3, 2, 1, 2, 1][(i + cut) % 8];
    rect(40 + i, 8, 1, length, locks, i % 2 ? 7 : -7);
    if (i === cut) rect(40 + i, 10, 1, 1, locks, 27);
  }
  rect(40, 0, 8, 8, locks, 15);
  rect(32, 8, 8, 2 + (cut % 4), locks, -10);
  rect(48, 8, 8, 2 + (cut % 4), locks, -22);
  rect(56, 8, 8, 3 + (cut % 6), locks, 3);
  rect(33, 8, 2, 3 + (cut % 4), locks, 8);
  rect(53, 8, 2, 3 + (cut % 4), locks, -6);
  for (let x of [9, 13]) {
    rect(x, 11, 2, 1, locks, -18);
    rect(x, 12, 2, 2, ivory);
    rect(x === 9 ? 10 : 13, 12, 1, 2, iris);
    rect(x === 9 ? 10 : 13, 12, 1, 1, iris, -41);
    rect(x, 14, 2, 1, face, -12);
  }
  rect(11, 14, 2, 1, face, -26);
  if ([1, 4, 8].includes(style)) {
    rect(32, 8, 32, 2, base);
    rect(40, 0, 8, 8, base, 15);
    rect(32, 9, 32, 1, accent);
    rect(43, 8, 2, 2, ivory);
  }
  if ([3, 7, 10].includes(style)) {
    rect(35, 10, 4, 4, ink);
    rect(49, 10, 4, 4, ink);
    rect(36, 11, 2, 2, accent);
    rect(50, 11, 2, 2, accent);
    rect(42, 0, 4, 8, base, 13);
  }
  if ([2, 5, 11].includes(style)) {
    rect(32, 8, 32, 1, accent);
    rect(56, 9, 2, 5, accent, -20);
  }
  if (style === 6 || style === 9) {
    rect(46, 8, 2, 2, accent);
    rect(46, 8, 1, 1, ivory);
  }
  // Jacket seams, lapels, belt, insignia and a distinct back.
  box(16, 16, 8, 12, 4, base);
  rect(23, 20, 2, 2, face, -21);
  rect(16, 30, 24, 2, jeans, -22);
  rect(23, 30, 2, 1, accent);
  rect(20, 21, 1, 9, base, 15);
  rect(27, 21, 1, 9, base, -17);
  rect(33, 22, 6, 6, base, -25);
  rect(34, 23, 4, 4, base, 12);
  rect(32, 20, 8, 1, accent);
  rect(35, 24, 2, 1, accent);
  if ([0, 2, 6, 9].includes(style)) {
    rect(16, 36, 24, 2, accent, -9);
    rect(21, 37, 2, 4, accent);
    rect(22, 40, 1, 2, accent, -21);
    rect(33, 38, 1, 7, accent, -16);
    rect(38, 38, 1, 7, accent, -16);
  } else if ([3, 5, 7, 10].includes(style)) {
    rect(23, 37, 2, 9, base, -35);
    rect(19, 36, 3, 1, accent);
    rect(26, 36, 3, 1, accent);
    rect(21, 44, 2, 1, accent);
    rect(25, 44, 2, 1, accent);
  } else {
    rect(20, 36, 8, 1, ivory);
    rect(20, 45, 8, 1, accent);
    rect(20, 37, 1, 2, accent);
    rect(27, 37, 1, 2, accent);
  }
  crests[style].forEach((row, v) =>
    Array.from(row).forEach((p, u) => {
      if (p !== ".") rect(21 + u, 38 + v, 1, 1, p === "A" ? accent : ivory);
    }),
  );
  const arm = slim ? 3 : 4;
  for (const [x, y, ox, oy] of [
    [40, 16, 40, 32],
    [32, 48, 48, 48],
  ]) {
    const span = 2 * (arm + 4);
    box(x, y, arm, 12, 4, base);
    rect(x, y + 13, span, 3, face, -13);
    rect(x + 4, y + 13, arm, 3, face);
    rect(x + 4 + arm, y, arm, 4, face, -26);
    rect(x, y + 12, span, 1, accent);
    rect(x, y + 11, span, 1, base, -26);
    rect(x + 4, y + 5, 1, 6, base, 16);
    rect(ox, oy + 4, span, 1, accent);
    rect(ox, oy + 5, span, 1, base, 15);
    if (style % 3 === 0) {
      rect(ox + 4, oy + 12, arm, 2, jeans);
      rect(ox + 5, oy + 12, 1, 1, accent);
    }
    if (style % 3 === 1) rect(ox, oy + 9, span, 1, accent, -18);
    if (style % 3 === 2) {
      rect(ox, oy + 6, span, 2, base, 11);
      rect(ox + 5, oy + 6, 1, 1, accent);
    }
  }
  for (const [x, y, ox, oy] of [
    [0, 16, 0, 32],
    [16, 48, 0, 48],
  ]) {
    box(x, y, 4, 12, 4, jeans);
    rect(x + 4, y + 4, 1, 8, jeans, 12);
    rect(x, y + 12, 16, 4, ink);
    rect(x + 8, y, 4, 4, ink);
    rect(x, y + 15, 16, 1, jeans, -15);
    rect(x + 5, y + 13, 2, 1, ivory);
    rect(ox, oy + 12, 16, 1, accent);
    rect(x + 4, y + 9, 4, 2, jeans, 10);
    rect(x + 4, y + 11, 4, 1, jeans, -16);
    if (style % 2 === 0) {
      rect(ox, oy + 5, 16, 1, jeans, 21);
      rect(ox + 1, oy + 6, 2, 2, base);
    } else {
      rect(ox + 4, oy + 9, 4, 1, base, 12);
      rect(ox + 5, oy + 10, 2, 1, accent);
    }
  }
  outfit({ style, base, face, locks, accent, iris, jeans, cut }, arm, rect);
  return bytes;
}
