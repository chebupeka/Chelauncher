package dev.chelauncher.menu;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.math.Axis;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.util.Mth;

/**
 * Flat pixel shapes for a theme's scene, in GUI coordinates. Every colour is 0xRRGGBB and
 * fades with the menu's own fade-in.
 */
public final class Canvas {
    private final GuiGraphics graphics;
    private final int width;
    private final int height;
    private final float seconds;
    private final float alpha;

    Canvas(GuiGraphics graphics, int width, int height, float seconds, float alpha) {
        this.graphics = graphics;
        this.width = width;
        this.height = height;
        this.seconds = seconds;
        this.alpha = alpha;
    }

    public int width() {
        return width;
    }

    public int height() {
        return height;
    }

    /** Seconds since the menu opened; drives every animation. */
    public float time() {
        return seconds;
    }

    public void fill(float x1, float y1, float x2, float y2, int rgb) {
        fill(x1, y1, x2, y2, rgb, 1);
    }

    public void fill(float x1, float y1, float x2, float y2, int rgb, float opacity) {
        graphics.fill(Math.round(x1), Math.round(y1), Math.round(x2), Math.round(y2), color(rgb, opacity));
    }

    public void disc(float cx, float cy, float radius, int rgb) {
        disc(cx, cy, radius, rgb, 1);
    }

    public void disc(float cx, float cy, float radius, int rgb, float opacity) {
        int rows = Mth.ceil(radius);
        for (int dy = -rows; dy < rows; dy++) {
            float half = halfChord(radius, dy + 0.5f);
            if (half > 0) {
                fill(cx - half, cy + dy, cx + half, cy + dy + 1, rgb, opacity);
            }
        }
    }

    /** Half the width of a disc of this radius at a row this far from its centre. */
    public static float halfChord(float radius, float offset) {
        float squared = radius * radius - offset * offset;
        return squared > 0 ? Mth.sqrt(squared) : 0;
    }

    /** Runs {@code body} with the origin moved to (cx, cy) and turned by {@code degrees}. */
    public void spin(float cx, float cy, float degrees, Runnable body) {
        PoseStack pose = graphics.pose();
        pose.pushPose();
        pose.translate(cx, cy, 0);
        pose.mulPose(Axis.ZP.rotationDegrees(degrees));
        body.run();
        pose.popPose();
    }

    /** A circle line made of short straight pieces; {@code dash} below 1 leaves gaps. */
    public void ring(float cx, float cy, float radius, float thickness, int rgb, int pieces, float dash, float degrees) {
        float length = Mth.TWO_PI * radius / pieces * dash + (dash >= 1 ? 1 : 0);
        for (int piece = 0; piece < pieces; piece++) {
            spin(cx, cy, degrees + piece * 360f / pieces,
                () -> fill(-length / 2, -radius - thickness / 2, length / 2, -radius + thickness / 2, rgb));
        }
    }

    public void gear(float cx, float cy, float radius, int teeth, int rgb, int hole, float degrees) {
        float root = radius * 0.8f;
        float tooth = Mth.TWO_PI * root / teeth * 0.5f;
        spin(cx, cy, degrees, () -> {
            disc(0, 0, root, rgb);
            for (int index = 0; index < teeth; index++) {
                spin(0, 0, index * 360f / teeth, () -> fill(-tooth / 2, -radius, tooth / 2, -root + 1, rgb));
            }
            disc(0, 0, radius * 0.3f, hole);
        });
    }

    /** The outline of a regular polygon whose corners lie on a circle of this radius. */
    public void polygon(float cx, float cy, float radius, int sides, float thickness, int rgb, float degrees) {
        float apothem = radius * Mth.cos(Mth.PI / sides);
        float side = 2 * radius * Mth.sin(Mth.PI / sides) + thickness;
        for (int index = 0; index < sides; index++) {
            spin(cx, cy, degrees + index * 360f / sides,
                () -> fill(-side / 2, -apothem - thickness / 2, side / 2, -apothem + thickness / 2, rgb));
        }
    }

    /** A filled regular hexagon whose corners lie on a circle of this radius. */
    public void hexagon(float cx, float cy, float radius, int rgb, float degrees) {
        float apothem = radius * Mth.cos(Mth.PI / 6);
        for (int index = 0; index < 3; index++) {
            spin(cx, cy, degrees + index * 60, () -> fill(-radius / 2, -apothem, radius / 2, apothem, rgb));
        }
    }

    private int color(int rgb, float opacity) {
        int a = Math.round(Mth.clamp(alpha * opacity, 0, 1) * 255);
        return a << 24 | rgb & 0xFFFFFF;
    }

    /** A steady pseudo-random number in [0, 1) for scenery that must not jump between frames. */
    public static float noise(int seed, int index) {
        float value = Mth.sin(seed * 99.1f + index * 12.9f) * 43758.5f;
        return value - Mth.floor(value);
    }
}
