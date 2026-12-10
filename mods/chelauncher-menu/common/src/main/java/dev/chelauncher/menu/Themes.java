package dev.chelauncher.menu;

import java.util.List;
import java.util.Optional;
import java.util.function.Predicate;

import dev.chelauncher.menu.Theme.Drift;
import dev.chelauncher.menu.Theme.Motes;
import dev.chelauncher.menu.Theme.Palette;
import dev.chelauncher.menu.Theme.Shape;
import net.minecraft.util.Mth;

/** Every theme, each named after a kind of modpack rather than a vanilla biome. */
public final class Themes {
    /** The choice that follows the pack's mods instead of naming a theme. */
    public static final String AUTO = "auto";

    private static final int GEARS_SKY = 0x2A1E14;
    private static final int REACTOR_SKY = 0x0B1216;
    private static final int ARCANUM_SKY = 0x1A0E2E;
    private static final int ORBIT_SKY = 0x060A18;
    private static final int TWILIGHT_SKY = 0x121C26;
    private static final int SKY_ISLAND_SKY = 0xA8D8F5;
    private static final int DUNGEON_MORTAR = 0x232327;
    private static final int WASTELAND_SKY = 0x1C1414;
    private static final int FARM_SKY = 0xF4C98A;

    public static final List<Theme> ALL = List.of(
        new Theme("gears",
            new Palette(GEARS_SKY, 0x7A5428, 0xC9A05A, 0xFFF1D6), Shape.DOUBLE, false,
            new Motes(Drift.RISE, 3, 3, 0.45f, 0xD9D2C5, 0xB8B0A2),
            Themes::gears,
            List.of("create", "immersiveengineering", "createaddition", "steampowered")),
        new Theme("reactor",
            new Palette(REACTOR_SKY, 0x0F2A30, 0x3FE0E6, 0xBFF7FA), Shape.CUT, true,
            new Motes(Drift.RISE, 1, 2, 1, 0x3FE0E6, 0x1E9AA0),
            Themes::reactor,
            List.of("mekanism", "ae2", "thermal", "industrialforegoing", "techreborn", "powah", "refinedstorage")),
        new Theme("arcanum",
            new Palette(ARCANUM_SKY, 0x2E1A4D, 0xD9B45A, 0xF2E6FF), Shape.DOUBLE, true,
            new Motes(Drift.FLOAT, 2, 2, 1, 0xB48CFF, 0xD9B45A),
            Themes::arcanum,
            List.of("botania", "ars_nouveau", "irons_spellbooks", "bloodmagic", "occultism", "forbidden_arcanus", "malum")),
        new Theme("orbit",
            new Palette(ORBIT_SKY, 0x121C3A, 0x9FB8E8, 0xE6EEFF), Shape.CUT, true,
            new Motes(Drift.TWINKLE, 1, 1, 1, 0xFFFFFF, 0x9FB8E8),
            Themes::orbit,
            List.of("ad_astra", "stellaris", "northstar")),
        new Theme("twilight",
            new Palette(TWILIGHT_SKY, 0x1F3A2A, 0x0A140E, 0xE6F5D6), Shape.SQUARE, false,
            new Motes(Drift.FIREFLY, 2, 2, 1, 0xE8F57A, 0xB8F06A),
            Themes::twilight,
            List.of("twilightforest")),
        new Theme("skyisland",
            new Palette(SKY_ISLAND_SKY, 0xF5EBD2, 0xC9A040, 0x4A3414), Shape.SQUARE, false,
            new Motes(Drift.WIND, 3, 1, 0.8f, 0xFFFFFF),
            Themes::skyIslands,
            List.of("aether", "deep_aether")),
        new Theme("dungeon",
            new Palette(DUNGEON_MORTAR, 0x4A4A50, 0x1C1C20, 0xF0F0F0), Shape.SQUARE, false,
            new Motes(Drift.RISE, 1, 1, 1, 0xFF9A3C, 0xFFCF5A),
            Themes::dungeon,
            List.of("dungeons_arise", "betterdungeons", "cataclysm", "bosses_of_mass_destruction", "dungeoncrawl")),
        new Theme("wasteland",
            new Palette(WASTELAND_SKY, 0x2A1616, 0x8C2A24, 0xE8D6D6), Shape.SQUARE, false,
            new Motes(Drift.FALL, 2, 2, 0.8f, 0x7A7070, 0x5A5050),
            Themes::wasteland,
            List.of("toughasnails", "spore", "sculkhorde")),
        new Theme("farm",
            new Palette(FARM_SKY, 0x9A6B3E, 0x4A2E16, 0xFFF4E0), Shape.DOUBLE, false,
            new Motes(Drift.FLOAT, 2, 2, 0.9f, 0xFFF2B0),
            Themes::farm,
            List.of("farmersdelight", "croptopia", "pamhc2crops")));

    private Themes() {}

    public static Optional<Theme> byId(String id) {
        return ALL.stream().filter(theme -> theme.id().equals(id)).findFirst();
    }

    /** The theme whose mods the pack has most of; a pack with none of them gets the first. */
    static Theme detect(Predicate<String> loaded) {
        Theme best = ALL.get(0);
        long bestCount = 0;
        for (Theme theme : ALL) {
            long count = theme.mods().stream().filter(loaded).count();
            if (count > bestCount) {
                best = theme;
                bestCount = count;
            }
        }
        return best;
    }

    private static void gears(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        float turn = canvas.time() * 12;
        canvas.fill(0, h * 0.2f, w, h * 0.2f + 5, 0x5A4026);
        canvas.fill(w * 0.63f, h * 0.2f, w * 0.63f + 5, h, 0x5A4026);
        canvas.fill(w * 0.63f - 2, h * 0.2f - 2, w * 0.63f + 7, h * 0.2f + 7, 0x6E4E2E);
        canvas.gear(w * 0.18f, h * 0.72f, h * 0.3f, 12, 0x6B4F2A, GEARS_SKY, turn);
        canvas.gear(w * 0.35f, h * 0.43f, h * 0.18f, 9, 0x8A6A3A, GEARS_SKY, -turn * 12 / 9 + 10);
        canvas.gear(w * 0.86f, h * 0.74f, h * 0.38f, 14, 0x5A4224, GEARS_SKY, -turn * 12 / 14);
    }

    private static void reactor(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        for (int x = 0; x < w; x += 12) {
            canvas.fill(x, 0, x + 1, h, 0x16323A);
        }
        for (int y = 0; y < h; y += 12) {
            canvas.fill(0, y, w, y + 1, 0x16323A);
        }
        float cx = w * 0.76f;
        float cy = h * 0.5f;
        float radius = h * 0.27f;
        float pulse = 0.55f + 0.45f * Mth.sin(canvas.time() * 2.2f);
        canvas.polygon(cx, cy, radius, 6, 2, 0x3FE0E6, canvas.time() * 7);
        canvas.hexagon(cx, cy, radius * 0.62f, 0x12343A, 30);
        canvas.ring(cx, cy, radius * 0.45f, 1, 0x1E9AA0, 12, 0.5f, -canvas.time() * 30);
        canvas.disc(cx, cy, radius * 0.25f, 0x3FE0E6, pulse);
    }

    private static void arcanum(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        float cx = w * 0.76f;
        float cy = h * 0.5f;
        float radius = h * 0.4f;
        float turn = canvas.time() * 6;
        canvas.ring(cx, cy, radius, 1, 0x7B55C9, 96, 1, 0);
        canvas.ring(cx, cy, radius * 0.8f, 2, 0xB48CFF, 80, 1, turn);
        canvas.polygon(cx, cy, radius * 0.8f, 4, 1, 0xB48CFF, turn);
        canvas.polygon(cx, cy, radius * 0.8f, 4, 1, 0xB48CFF, turn + 45);
        for (int index = 0; index < 8; index++) {
            float angle = (turn + index * 45 + 22.5f) * Mth.DEG_TO_RAD;
            float x = cx + Mth.sin(angle) * radius * 0.9f;
            float y = cy - Mth.cos(angle) * radius * 0.9f;
            canvas.fill(x - 2, y - 2, x + 2, y + 2, 0xD9B45A);
        }
        canvas.ring(cx, cy, radius * 0.33f, 2, 0xD9B45A, 16, 0.6f, -canvas.time() * 18);
    }

    private static void orbit(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        for (int index = 0; index < 70; index++) {
            float x = Canvas.noise(4, index) * w;
            float y = Canvas.noise(7, index) * h;
            float shine = 0.4f + 0.6f * Math.abs(Mth.sin(canvas.time() * 1.3f + index));
            canvas.fill(x, y, x + 1, y + 1, 0xC9D6FF, shine);
        }
        float cx = w * 0.73f;
        float cy = h * 0.57f;
        float radius = h * 0.23f;
        float moonAngle = canvas.time() * 0.35f;
        float moonX = cx + Mth.cos(moonAngle) * radius * 2.1f;
        float moonY = cy + Mth.sin(moonAngle) * radius * 0.55f;
        boolean moonBehind = Mth.sin(moonAngle) < 0;
        float moon = radius * 0.09f;
        if (moonBehind) {
            canvas.fill(moonX - moon, moonY - moon, moonX + moon, moonY + moon, 0xC8C8C8);
        }
        planetRing(canvas, cx, cy, radius, false);
        int rows = Mth.ceil(radius);
        for (int dy = -rows; dy < rows; dy++) {
            float half = Canvas.halfChord(radius, dy + 0.5f);
            float band = dy / radius;
            int rgb = band > -0.45f && band < -0.3f ? 0x3E63B8 : band > 0.1f && band < 0.22f ? 0x253F80 : 0x2F4F9E;
            canvas.fill(cx - half, cy + dy, cx + half, cy + dy + 1, rgb);
        }
        planetRing(canvas, cx, cy, radius, true);
        if (!moonBehind) {
            canvas.fill(moonX - moon, moonY - moon, moonX + moon, moonY + moon, 0xC8C8C8);
        }
    }

    /** The planet's tilted ring: the back half before the planet, the front half after it. */
    private static void planetRing(Canvas canvas, float cx, float cy, float radius, boolean front) {
        float tilt = -15 * Mth.DEG_TO_RAD;
        float cos = Mth.cos(tilt);
        float sin = Mth.sin(tilt);
        for (int index = 0; index < 120; index++) {
            float angle = index / 120f * Mth.TWO_PI;
            if (Mth.sin(angle) > 0 != front) {
                continue;
            }
            float x = Mth.cos(angle) * radius * 1.7f;
            float y = Mth.sin(angle) * radius * 0.32f;
            float px = cx + x * cos - y * sin;
            float py = cy + x * sin + y * cos;
            canvas.fill(px - 1, py - 1, px + 1, py + 1, 0x9FB8E8);
        }
    }

    private static void twilight(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        float moon = h * 0.17f;
        canvas.fill(w * 0.82f, h * 0.12f, w * 0.82f + moon, h * 0.12f + moon, 0xDDE6C8);
        float far = h * 0.03f;
        for (float x = -far; x < w; x += far * 5.8f) {
            tree(canvas, x, h * 0.9f, far, 0x1B3024);
        }
        float near = h * 0.047f;
        for (float x = -near * 2; x < w; x += near * 7) {
            tree(canvas, x, h, near, 0x0E1A13);
        }
        canvas.fill(0, h * 0.9f, w, h, 0x0E1A13);
    }

    private static void tree(Canvas canvas, float x, float base, float size, int rgb) {
        canvas.fill(x + size * 1.5f, base - size * 4, x + size * 2.5f, base, rgb);
        canvas.fill(x, base - size * 7, x + size * 4, base - size * 3.8f, rgb);
        canvas.fill(x + size * 0.7f, base - size * 9, x + size * 3.3f, base - size * 6.8f, rgb);
    }

    private static void skyIslands(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        float bob = Mth.sin(canvas.time() * 0.8f) * 2;
        island(canvas, w * 0.06f, h * 0.4f + bob, w * 0.22f);
        island(canvas, w * 0.72f, h * 0.23f - bob, w * 0.25f);
        island(canvas, w * 0.59f, h * 0.67f + bob / 2, w * 0.13f);
        float drift = canvas.time() * 6 % (w + 120);
        for (int index = 0; index < 3; index++) {
            float x = (index * (w + 120) / 3 + drift) % (w + 120) - 120;
            canvas.fill(x, h * 0.79f, x + w * 0.24f, h * 0.83f, 0xFFFFFF);
        }
        canvas.fill(0, h * 0.83f, w, h - 13, 0xFFFFFF);
        // Sky below the clouds keeps the white version and copyright lines readable.
        canvas.fill(0, h - 13, w, h, 0x7FB7E0);
    }

    private static void island(Canvas canvas, float x, float y, float width) {
        float block = width / 10;
        canvas.fill(x, y, x + width, y + block * 0.7f, 0x7CC35A);
        canvas.fill(x, y + block * 0.7f, x + width, y + block * 1.7f, 0x8A6A45);
        canvas.fill(x + width * 0.15f, y + block * 1.7f, x + width * 0.85f, y + block * 2.7f, 0x755838);
        canvas.fill(x + width * 0.35f, y + block * 2.7f, x + width * 0.65f, y + block * 3.7f, 0x5E4630);
    }

    private static void dungeon(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        int brickWidth = 16;
        int brickHeight = 8;
        int[] shades = {0x34343A, 0x36363C, 0x38383E};
        for (int row = 0; row * brickHeight < h; row++) {
            int y = row * brickHeight;
            for (int column = 0, x = row % 2 == 0 ? 0 : -brickWidth / 2; x < w; column++, x += brickWidth) {
                int shade = shades[(int) (Canvas.noise(row, column) * shades.length)];
                canvas.fill(x + 1, y + 1, x + brickWidth - 1, y + brickHeight - 1, shade);
            }
        }
        chain(canvas, w * 0.06f, h * 0.43f);
        chain(canvas, w * 0.94f, h * 0.43f);
        torch(canvas, w * 0.19f, h * 0.4f, 0);
        torch(canvas, w * 0.81f, h * 0.4f, 1);
    }

    private static void chain(Canvas canvas, float x, float length) {
        for (int link = 0; link * 7 < length; link++) {
            float half = link % 2 == 0 ? 1 : 2;
            canvas.fill(x - half, link * 7, x + half, link * 7 + 6, 0x55555C);
        }
    }

    private static void torch(Canvas canvas, float x, float y, int phase) {
        int flicker = ((int) (canvas.time() * 8) + phase) % 2;
        canvas.disc(x, y - 3, 22, 0xFFB040, 0.06f);
        canvas.fill(x - 1.5f, y, x + 1.5f, y + 13, 0x6B4A2A);
        canvas.fill(x - 2.5f, y - 6 - flicker, x + 2.5f, y, 0xFFB040);
        canvas.fill(x - 1, y - 4, x + 1, y - 1, 0xFFF0A0);
    }

    private static void wasteland(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        canvas.disc(w * 0.8f, h * 0.3f, h * 0.15f, 0xA3241F);
        canvas.fill(0, h * 0.72f, w, h, 0x3A2C2C, 0.5f);
        deadTree(canvas, w * 0.16f, h * 0.9f, h * 0.012f);
        deadTree(canvas, w * 0.87f, h * 0.9f, h * 0.009f);
        canvas.fill(0, h * 0.9f, w, h, 0x0C0808);
    }

    private static void deadTree(Canvas canvas, float x, float base, float size) {
        int bark = 0x0C0808;
        canvas.fill(x - size, base - size * 12, x + size, base, bark);
        canvas.spin(x, base - size * 8, -35, () -> canvas.fill(-size * 0.7f, -size * 6, size * 0.7f, 0, bark));
        canvas.spin(x, base - size * 10, 30, () -> canvas.fill(-size * 0.7f, -size * 5, size * 0.7f, 0, bark));
        canvas.spin(x, base - size * 5, 55, () -> canvas.fill(-size * 0.6f, -size * 4, size * 0.6f, 0, bark));
    }

    private static void farm(Canvas canvas) {
        float w = canvas.width();
        float h = canvas.height();
        float sun = h * 0.19f;
        canvas.fill(w * 0.8f, h * 0.12f, w * 0.8f + sun, h * 0.12f + sun, 0xFFE7A0);
        canvas.fill(0, h * 0.72f, w, h, 0x8CB04A);
        for (int stripe = 0; stripe < 5; stripe++) {
            float y = h * 0.76f + stripe * h * 0.05f;
            canvas.fill(0, y, w, y + h * 0.022f, 0xC9A84A);
        }
        float x = w * 0.14f;
        float y = h * 0.5f;
        float width = w * 0.19f;
        float height = h * 0.23f;
        float roof = width * 0.32f;
        canvas.fill(x, y, x + width, y + height, 0xA8432F);
        for (int step = 0; step < 6; step++) {
            float inset = step * width * 0.55f / 6;
            canvas.fill(x - width * 0.06f + inset, y - (step + 1) * roof / 6, x + width * 1.06f - inset, y - step * roof / 6, 0x7A2E20);
        }
        canvas.fill(x + width * 0.35f, y + height * 0.43f, x + width * 0.65f, y + height, 0x6A2418);
    }
}
