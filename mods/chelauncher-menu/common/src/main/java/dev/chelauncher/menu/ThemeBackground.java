package dev.chelauncher.menu;

import java.util.Random;

import dev.chelauncher.menu.Theme.Motes;
import net.minecraft.Util;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.util.Mth;

/** Draws a theme's sky, scene and motes where the vanilla panorama would be. */
public final class ThemeBackground {
    private static final int MOTE_COUNT = 40;
    private static final long START = Util.getMillis();

    private static final float[] x = new float[MOTE_COUNT];
    private static final float[] y = new float[MOTE_COUNT];
    private static final float[] speed = new float[MOTE_COUNT];
    private static final float[] phase = new float[MOTE_COUNT];
    private static String motesTheme = "";
    private static int motesWidth;
    private static int motesHeight;
    private static long lastFrame;

    private ThemeBackground() {}

    public static void render(GuiGraphics graphics, Theme theme, int width, int height, float alpha) {
        long now = Util.getMillis();
        Canvas canvas = new Canvas(graphics, width, height, (now - START) / 1000f, alpha);
        canvas.fill(0, 0, width, height, theme.palette().sky());
        theme.scenery().draw(canvas);
        drawMotes(canvas, theme, now);
    }

    private static void drawMotes(Canvas canvas, Theme theme, long now) {
        int width = canvas.width();
        int height = canvas.height();
        if (!motesTheme.equals(theme.id()) || motesWidth != width || motesHeight != height) {
            scatter(theme.id(), width, height);
            lastFrame = now;
        }
        float seconds = Math.min((now - lastFrame) / 1000f, 0.1f);
        lastFrame = now;
        Motes motes = theme.motes();
        for (int index = 0; index < MOTE_COUNT; index++) {
            phase[index] += seconds * 1.8f;
            float opacity = motes.opacity();
            switch (motes.drift()) {
                case FALL -> {
                    y[index] += speed[index] * seconds;
                    x[index] += Mth.sin(phase[index]) * 12 * seconds;
                }
                case RISE -> {
                    y[index] -= speed[index] * seconds;
                    x[index] += Mth.sin(phase[index]) * 6 * seconds;
                }
                case WIND -> {
                    x[index] += speed[index] * 2 * seconds;
                    y[index] += Mth.sin(phase[index]) * 4 * seconds;
                }
                case FLOAT -> {
                    x[index] += Mth.sin(phase[index]) * 8 * seconds;
                    y[index] += Mth.cos(phase[index] * 0.7f) * 8 * seconds;
                }
                case TWINKLE -> opacity *= 0.5f + 0.5f * Mth.sin(phase[index] * 2);
                case FIREFLY -> {
                    x[index] += Mth.sin(phase[index]) * 8 * seconds;
                    y[index] += Mth.cos(phase[index] * 0.7f) * 8 * seconds;
                    opacity *= 0.5f + 0.5f * Mth.sin(phase[index] * 1.5f);
                }
            }
            x[index] = wrap(x[index], width);
            y[index] = wrap(y[index], height);
            int rgb = motes.colors()[index % motes.colors().length];
            canvas.fill(x[index], y[index], x[index] + motes.width(), y[index] + motes.height(), rgb, opacity);
        }
    }

    private static void scatter(String themeId, int width, int height) {
        Random random = new Random(themeId.hashCode());
        for (int index = 0; index < MOTE_COUNT; index++) {
            x[index] = random.nextFloat() * width;
            y[index] = random.nextFloat() * height;
            speed[index] = 8 + random.nextFloat() * 14;
            phase[index] = random.nextFloat() * Mth.TWO_PI;
        }
        motesTheme = themeId;
        motesWidth = width;
        motesHeight = height;
    }

    private static float wrap(float value, int size) {
        if (value > size + 4) {
            return -4;
        }
        return value < -4 ? size + 4 : value;
    }
}
