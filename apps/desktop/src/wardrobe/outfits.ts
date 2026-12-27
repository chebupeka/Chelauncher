import type { Design } from "./designs";

type Pen = (x: number, y: number, width: number, height: number, color: number, light?: number) => void;

// Accessories are painted on the outer UV layer. Each mask uses the same eight
// columns as the face or torso. Dots leave the underlying skin and seams intact.
const accessories = [
  ["BBbbbbBB", "b......b", "B......B", "D......D", "D......D", "d......d", "a......a", "Da....aD"],
  ["IIBBBBII", "IBBwaBBI", "..AaA...", ".....yy.", "....y..y", "....y..y", ".....yy.", "........"],
  ["Y.bb.bbY", "YDBBBBDY", "dyYAAYyd", "DD.dd.DD", "B......B", "D......D", "BBD..DBB", "dBBBBBBd"],
  ["LLLLLLLL", "LDDDDDDL", "DwwDDwwD", "DgcLLgcD", "D......D", "........", "........", "........"],
  ["WwWwwWwW", "wwaaAAww", "wA....aw", "W......w", "w......W", "w......w", "Wa....aW", "wWw..Www"],
  ["BBBBBBBB", "bBBBBBBb", "bBBAABBB", ".bbBBbbb", "........", "........", "........", "........"],
  ["DDbBBbDD", "DbBYYBbD", "bB.YY.Bb", "B......B", "d......d", "D......D", "D......D", "b......b"],
  ["LLLLLLLL", "LdddLLdL", "DwwDDwwD", "DcgLLcgD", "L......L", "L......L", "w......w", "l......l"],
  ["dSSwwSSd", "sSwYYwSs", "dssYYssd", "DDDDDDDD", "S......S", "S......S", "sDsDsDsD", "dsdsdsdd"],
  ["YyyyyyyY", "yyyyyyYy", "LLlLLrGL", "WWyyyyry", "........", "........", "........", "........"],
  ["dddaaddd", "d......d", "A......A", "B......B", "a......a", "A......A", "........", "........"],
  ["wwwwwwww", "wWWwwWWw", "IIiyyIiI", "..iiii..", "........", "........", "........", "........"],
] as const;
const costume = [
  [
    "AaAAAAaL",
    "aAAAAALl",
    ".aaaaLl.",
    "..A.Ll..",
    "..ALl...",
    "..Ll....",
    ".Ll..lLl",
    "Ll...lYl",
    "l.......",
    "LLLYYLLL",
    "BbbYYbbB",
    "B......B",
  ],
  [
    "I.IwwI.I",
    "I..yy..I",
    "i..yy..i",
    "I...W..I",
    "I..WaW.I",
    "I.WaaaWI",
    "i..WaW.i",
    "I...W..I",
    "I.Y..Y.I",
    "iyyAAyyi",
    "I...a..I",
    "..w...w.",
  ],
  [
    "dB....Bd",
    "DbB..BbD",
    "bbAAAAbb",
    "DDaYYaDD",
    "BBAYYABB",
    "DDaaaaDD",
    "BBBAABBB",
    "ddBBBBdd",
    "aaaaaaAa",
    "LLLYYLLL",
    "BB....BB",
    "dd....dd",
  ],
  [
    "lb....bl",
    "lB....Bl",
    "YB....BY",
    "bBBBBBBb",
    "bBLlllBb",
    "bBLLYLBb",
    "bBBBBBBb",
    "bBBBBBBb",
    "LLLYYLLL",
    "lLllllSs",
    "lL....sS",
    "BB....BB",
  ],
  [
    "wWwwwwWw",
    "WwWAaWwW",
    "a..DA..a",
    "a..Da..a",
    "...DA.w.",
    "...Da...",
    "...DA...",
    "BBBDAABB",
    "abBDABba",
    "bbbDAbbb",
    "bbbDAbbb",
    "WwwWWwwW",
  ],
  [
    "II....II",
    "iI.ww.Ii",
    ".i.ww.i.",
    ".w....w.",
    ".a.dd.a.",
    "..wDDw..",
    "..DwwD..",
    "...DD...",
    "b......b",
    "bBBBBBBb",
    "WWDDWWDD",
    "DDWWDDWW",
  ],
  [
    "YY....YY",
    "b.Y..Y.b",
    "b..YY..b",
    "D..ww..D",
    "D..ss..D",
    "D.w..w.D",
    "DwGGggwD",
    "DwGGggwD",
    "D.wwww.D",
    "lLLyyLLl",
    "b.l..l.b",
    "B......B",
  ],
  [
    "wWwAAwWw",
    "LwAAAawL",
    "BlwAawlB",
    "BBiwwiBB",
    "B..diYYY",
    "B..Id.Y.",
    "B..dI..B",
    "llldiLll",
    "lbldILbl",
    "llldilll",
    "LLLYYLLL",
    "bbbYYbbb",
  ],
  [
    "sSwwwwSs",
    "dsSwwSsd",
    "a.BYYB.a",
    "aBBYYBBa",
    "aYYYYYYa",
    "aBbYYbBa",
    "a.BYYB.a",
    "s.BYYB.s",
    "dsbBBbsd",
    "LLLYYLLL",
    "ds.BB.sd",
    "sS.BB.Ss",
  ],
  [
    "I.wwww.I",
    "I..ww..I",
    "YI....IY",
    "IiIIIIiI",
    "iIiiiiIi",
    "iIIGrrIi",
    "iIIgYYri",
    "iIIGrrIi",
    "iIIGgIIi",
    "IiiiiiiI",
    "iiI..Iii",
    "Ii....iI",
  ],
  [
    "D......D",
    "dAa..aAd",
    "BAa..aAB",
    "BDDDDDDB",
    "BDDaDDDB",
    "BDDAaDDB",
    "BaDAAaDB",
    "BaaAAAaB",
    "BAAaaAaB",
    "BDDdddDB",
    "BAAAAAAB",
    "b......b",
  ],
  [
    "Iww..wwI",
    "wIwwwwIw",
    "wwIrrIww",
    "IIIrrIII",
    "wwrRrwww",
    "IIrRIIII",
    "wwrrwwww",
    "IIIrIIII",
    "wwwwwwww",
    "IIiyyIII",
    "iiiiiiii",
    "I......I",
  ],
] as const;
const cloth = {
  D: 0x201e2e,
  d: 0x343448,
  W: 0xd9e4ed,
  w: 0xfff9e9,
  Y: 0xffdb77,
  y: 0xd89a3f,
  s: 0x71819b,
  S: 0xaebed2,
  L: 0x54323a,
  l: 0x976048,
  r: 0xe5474e,
  R: 0xa52b49,
  I: 0x233555,
  i: 0x374f80,
  G: 0xabe57e,
  g: 0x47a67c,
  c: 0x66ccdd,
};
const shade = (color: number) => (color & 0xfefefe) >> 1;
export function outfit({ style, base, accent, cut }: Design, arm: number, rect: Pen) {
  const tones: Record<string, number> = {
    ...cloth,
    B: base,
    b: shade(base) + 0x14131c,
    A: accent,
    a: shade(accent) + 0x29232a,
  };
  function stamp(x: number, y: number, rows: readonly string[]) {
    rows.forEach((row, v) => {
      for (let u = 0; u < row.length; u++) if (row[u] !== ".") rect(x + u, y + v, 1, 1, tones[row[u]]);
    });
  }
  const cap = [base, cloth.I, base, cloth.l, cloth.W, base, base, cloth.l, cloth.S, cloth.y, 0, cloth.w][style];
  if (cap) {
    rect(40, 0, 8, 8, cap, 14);
    rect(40, 0, 8, 1, cap, -12);
    const depth = [8, 2, 4, 3, 8, 3, 8, 3, 8, 3, 0, 3][style];
    rect(32, 8, 8, depth, cap, -22);
    rect(48, 8, 16, depth, cap, -22);
    rect(56, 8, 8, 1, cap);
    rect(32, 8, 8, 1, cap, -7);
  }
  if ([0, 2, 4, 6, 8].includes(style)) {
    rect(32, 11, 8, 5, cap, -26);
    rect(48, 11, 8, 5, cap, -35);
    rect(56, 10, 8, 6, cap, -15);
    const edge = [accent, 0, cloth.D, 0, cloth.w, 0, cloth.Y, 0, cloth.s][style];
    rect(32, 14, 8, 1, edge, -14);
    rect(48, 14, 16, 1, edge, -14);
    rect(39, 9, 1, 7, edge, -7);
    rect(48, 9, 1, 7, edge, -8);
    // Keep eyes, hair and mouth visible inside the hood.
    // The side and back trim above does not cover the front opening.
  }
  if ([2, 3, 7, 9, 11].includes(style)) {
    const band = style === 9 ? cloth.L : style === 11 ? cloth.I : cloth.D;
    rect(32, 10, 32, 1, band);
    rect(56, 11, 1, 3, band);
    if (style === 9) rect(32, 11, 32, 1, cloth.y);
  }
  if (style === 10) {
    rect(35, 9, 3, 6, cloth.D);
    rect(50, 9, 3, 6, cloth.D);
    rect(36, 11, 2, 3, accent);
    rect(50, 11, 2, 3, accent);
    rect(42, 0, 4, 8, cloth.D);
    rect(43, 0, 2, 8, accent);
  }
  stamp(40, 8, accessories[style]);
  stamp(20, 36, costume[style]);
  // The headgear ends above the hairline, with a different ornament per cut.
  if (cap) {
    rect(56 + (cut % 4), 9 + (cut >> 2), 1, 1, accent);
    rect(41 + (cut % 4), 2 + Math.floor(cut / 4), 2, 1, cap, 32);
  }
  const gloves = [cloth.L, 0, cloth.D, cloth.d, base, 0, 0, cloth.L, cloth.s, cloth.l, 0, 0][style];
  for (const [x, y] of [
    [40, 32],
    [48, 48],
  ]) {
    const n = 2 * (4 + arm);
    if (gloves) {
      rect(x, y + 13, n, 2, gloves, -13);
      rect(x + 4, y + 12, arm, 3, gloves);
      rect(x + 4 + arm, y, arm, 4, gloves, -20);
    }
    if (style === 8 || style === 2) {
      const metal = style === 8 ? cloth.S : base;
      rect(x + 4, y, arm, 4, metal, 20);
      rect(x, y + 4, n, 3, metal);
      rect(x, y + 5, n, 1, metal, -30);
      rect(x + 4, y + 4, arm, 1, metal, 35);
      rect(x, y + 7, n, 1, cloth.Y);
      rect(x, y + 8, n, 1, cloth.D);
      rect(x, y + 10, n, 2, metal, -28);
    } else if (style === 5 || style === 11) {
      for (let k = 0; k < 8; k++)
        for (let u = 0; u < n; u++) {
          const dark = style === 11 ? k % 2 === 1 : (Math.floor(u / 2) + Math.floor(k / 2)) % 2 === 1;
          rect(x + u, y + 4 + k, 1, 1, dark ? (style === 11 ? cloth.I : base) : cloth.w);
        }
    } else if (style === 4 || style === 9 || style === 3) {
      rect(x, y + 10, n, 2, cloth.W);
      rect(x, y + 11, n, 1, cloth.w);
      if (style !== 4) rect(x + 4, y + 6, arm, 4, base, 25);
    } else if (style === 1 || style === 6 || style === 10) {
      rect(x, y + 10, n, 2, style === 1 ? cloth.I : cloth.d);
      rect(x + 4, y + 10, arm, 1, accent);
    }
  }
  for (const [x, y] of [
    [0, 32],
    [0, 48],
  ]) {
    if (style === 8 || style === 2) {
      rect(x + 4, y + 8, 4, 3, style === 2 ? base : cloth.S);
      rect(x + 5, y + 8, 2, 1, cloth.w);
      rect(x, y + 11, 16, 1, cloth.d);
    }
    if (style === 5 || style === 10) {
      rect(x, y + 14, 16, 2, cloth.w);
      rect(x + 4, y + 13, 4, 1, base);
    }
    if (style === 0 || style === 3 || style === 9) {
      rect(x, y + 12, 16, 4, cloth.L);
      rect(x, y + 12, 16, 1, cloth.l);
      rect(x + 4, y + 12, 1, 1, cloth.Y);
    }
  }
  if (style === 0 || style === 7) {
    stamp(32, 37, [".LLLLLL.", "LllllllL", "LYllllYL", "LllllllL", "LLLYYLLL", "LllllllL", "LllllllL", ".LLLLLL."]);
  }
  if (style === 2)
    for (let i = 0; i < 8; i++) {
      rect(32 + i, 44 - i, 1, 2, i > 5 ? cloth.Y : cloth.D);
      rect(32 + i, 45 - i, 1, 1, i > 5 ? cloth.L : cloth.s);
    }
}
