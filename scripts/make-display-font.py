"""Rebuild Chelauncher Block with Python and fonttools[woff]. Not needed for app builds."""
from pathlib import Path
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

# Original ten-unit grid. Rows in hexadecimal, top to bottom. Descenders
# use rows eight and nine; the extra rows of accents rise above the cap line.
LETTERS = r"""
AА 0e11111f111111
BВ 1e11111e11111e
CС 0f10101010100f
D 1e11111111111e
EЕ 0f08080e08080f
F 0f08080e080808
G 0f10101711110f
HН 1111111f111111
IІ 07020202020207
J 0701010101110e
KК 11121418141211
L 0808080808080f
MМ 111b1515111111
N 11191515131111
OО 0e11111111110e
PР 1e11111e101010
Q 0e11111115120d
R 1e11111e141211
S 0f10100e01011e
TТ 1f040404040404
U 1111111111110e
V 111111110a0a04
W 11111115151b11
XХ 11110a040a1111
Y 11110a04040404
Z 1f01020408101f
Б 1f10101e11111e
Г 0f080808080808
Ґ 010f0808080808
Д 0f09090909113f21
Ж 49492a1c2a4949
З 1e01010e01011e
И 11111315191111
Л 0f090909090911
П 1f111111111111
У 1111110f01011e
Ф 043e4545453e04
Ц 2222222222223f01
Ч 1111110f010101
Ш 1515151515151f
Щ 2a2a2a2a2a2a3f01
Ъ 3010101e11111e
Ы 41414179454579
Ь 1010101e11111e
Э 1e01010f01011e
Ю 4e51517151514e
Я 0f11110f050911
Є 0f10101e10100f
aа 00000e010f110f
b 10101e1111111e
cс 00000708080807
d 01010f1111110f
eе 00000e111f100f
f 0304040e040404
g 00000f1111110f010e
h 10101e11111111
iі 01000101010101
j 010003010101010106
k 0808090a0c0a09
l 02020202020201
m 00001a15151515
n 00001e11111111
oо 00000e1111110e
pр 00001e1111111e1010
q 00000f1111110f0101
r 00000b0c080808
s 0000070806010e
t 00040e04040403
u 0000111111110f
v 00001111110a04
w 0000111115150a
xх 0000110a040a11
yу 0000111111110f010e
z 00001f0204081f
б 030c101e11110e
в 00000e090e090e
г 00000f08080808
ґ 00010f08080808
д 00000f0909113f21
ж 0000492a1c2a49
з 00000e0106010e
и 00001113151911
к 0000090a0c0a09
л 00000f09090911
м 0000111b151111
н 000011111f1111
п 00001f11111111
т 00001f04040404
ф 04043e4545453e0404
ц 0000222222223f01
ч 00000909070101
ш 0000151515151f
щ 00002a2a2a2a3f01
ъ 000018080e090e
ы 00002121392d39
ь 000008080e090e
э 00000e0107010e
ю 00002629293926
я 00000709070305
є 000007080e0807
0 0e11131519110e
1 02060202020207
2 1e01010e10101f
3 1e01010e01011e
4 02060a121f0202
5 1f10101e01011e
6 0e10101e11110e
7 1f010202040408
8 0e11110e11110e
9 0e11110f01010e
. 00000000000001
, 0000000000000102
: 00000100000100
; 0000010000010102
! 01010101010001
? 0e110102040004
@ 1e212d35372a1e
# 000a1f0a1f0a00
% 19190204081313
+ 000004041f0404
- 000000000f0000
– 000000003f0000
— 00000000ff0000
= 00000f000f0000
* 00040e150a0000
/ 01010204081010
\ 10100804020101
| 01010101010101
( 01020202020201
) 02010101010102
[ 03020202020203
] 03010101010103
< 00010204020100
> 00040201020400
« 0000050a140a05
» 0000140a050a14
' 01010000000000
" 05050000000000
_ 00000000000000001f
… 00000000000015
· 00000001000000
& 0c12140815120d
№ 21292a25222127
"""


def symbol(rows):
    # Cancel shared sides so adjacent pixels have no antialiased seams.
    edges = {}
    for y, row in enumerate(rows):
        for x in range(row.bit_length()):
            if row & (1 << x):
                square = [(-x, y), (1-x, y), (1-x, y+1), (-x, y+1)]
                for a, b in zip(square, square[1:] + square[:1]):
                    if (b, a) in edges:
                        del edges[b, a]
                    else:
                        edges[a, b] = None
    pen = TTGlyphPen(None)
    width = max(r.bit_length() for r in rows)
    while edges:
        a, b = next(iter(edges))
        start = a
        pen.moveTo(((width - 1 + a[0]) * 100, (7 - a[1]) * 100))
        while True:
            del edges[a, b]
            if b == start:
                break
            dx, dy = b[0] - a[0], b[1] - a[1]
            for u, v in ((-dy, dx), (dx, dy), (dy, -dx)):
                c = b[0] + u, b[1] + v
                if (b, c) in edges:
                    if (dx, dy) != (u, v):
                        pen.lineTo(((width - 1 + b[0]) * 100, (7 - b[1]) * 100))
                    a, b = b, c
                    break
        pen.closePath()
    return pen.glyph(), ((width + 1) * 100, 0)


def build():
    cmap, glyphs, metrics = {}, {}, {}

    def add(chars, rows):
        name = f"uni{ord(chars[0]):04X}" if chars else ".notdef"
        glyphs[name], metrics[name] = symbol(rows)
        cmap.update({ord(c): name for c in chars})

    add("", [31, 17, 17, 17, 17, 17, 31])
    add(" \u00a0", [0])
    metrics["uni0020"] = (300, 0)
    for line in LETTERS.strip().splitlines():
        chars, data = line.split()
        add(chars, list(bytes.fromhex(data)))
    add("ё", [10, 0, 14, 17, 31, 16, 15])
    add("й", [10, 4, 17, 19, 21, 25, 17])
    add("ї", [5, 0, 6, 2, 2, 2, 2])
    add("Ё", [10, 0, 15, 8, 8, 14, 8, 8, 15])
    add("Й", [10, 4, 17, 17, 19, 21, 25, 17, 17])
    add("Ї", [5, 0, 7, 2, 2, 2, 2, 2, 7])
    for c in "ЁЙЇ":
        glyphs[cmap[ord(c)]].coordinates.translate((0, 200))
    fb = FontBuilder(1000, isTTF=True)
    fb.font.recalcTimestamp = False
    fb.font["head"].created = fb.font["head"].modified = 3850070400
    fb.setupGlyphOrder(list(glyphs))
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics(metrics)
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "Chelauncher Block", "styleName": "Regular",
                       "fullName": "Chelauncher Block", "psName": "ChelauncherBlock-Regular"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=900, usWinDescent=200,
                sxHeight=500, sCapHeight=700, fsSelection=0xc0, version=4)
    fb.setupPost()
    fb.font.flavor = "woff2"
    fb.save(Path(__file__).resolve().parents[1] / "apps/desktop/src/assets/fonts/chelauncher-block.woff2")


if __name__ == "__main__":
    build()
