package dev.chelauncher.menu;

import dev.chelauncher.menu.Theme.Palette;
import dev.chelauncher.menu.Theme.Shape;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractButton;
import net.minecraft.util.Mth;

/** A main menu button drawn in the theme's colours and frame instead of the stone texture. */
public final class ThemedButton {
    private ThemedButton() {}

    public static void draw(GuiGraphics graphics, AbstractButton button, Theme theme, float alpha) {
        boolean hot = button.active && button.isHoveredOrFocused();
        frame(graphics, button.getX(), button.getY(), button.getWidth(), button.getHeight(), theme, hot, button.active, alpha);
        Palette palette = theme.palette();
        int text = button.active ? palette.text() : mix(palette.text(), palette.button(), 0.5f);
        button.renderString(graphics, Minecraft.getInstance().font, withAlpha(text, alpha));
    }

    /** The button's body and frame; the theme picker draws its tiles with it too. */
    public static void frame(GuiGraphics graphics, int x, int y, int width, int height, Theme theme, boolean hot, boolean active, float alpha) {
        Palette palette = theme.palette();
        int body = active ? palette.button() : mix(palette.button(), 0x000000, 0.35f);
        int border = palette.border();
        if (hot) {
            body = mix(body, 0xFFFFFF, 0.18f);
            border = mix(border, 0xFFFFFF, 0.25f);
        }
        int shade = mix(body, 0x000000, 0.22f);
        switch (theme.shape()) {
            case SQUARE -> {
                graphics.fill(x, y, x + width, y + height, withAlpha(border, alpha));
                graphics.fill(x + 1, y + 1, x + width - 1, y + height - 1, withAlpha(body, alpha));
                graphics.fill(x + 1, y + height - 2, x + width - 1, y + height - 1, withAlpha(shade, alpha));
            }
            case DOUBLE -> {
                graphics.fill(x, y, x + width, y + height, withAlpha(border, alpha));
                graphics.fill(x + 1, y + 1, x + width - 1, y + height - 1, withAlpha(body, alpha));
                graphics.fill(x + 2, y + 2, x + width - 2, y + height - 2, withAlpha(border, alpha));
                graphics.fill(x + 3, y + 3, x + width - 3, y + height - 3, withAlpha(body, alpha));
            }
            case CUT -> {
                cut(graphics, x, y, width, height, 4, withAlpha(border, alpha));
                cut(graphics, x + 1, y + 1, width - 2, height - 2, 3, withAlpha(body, alpha));
            }
        }
    }

    /** A rectangle with its top-left and bottom-right corners cut off diagonally. */
    private static void cut(GuiGraphics graphics, int x, int y, int width, int height, int corner, int color) {
        for (int row = 0; row < height; row++) {
            int left = Math.max(0, corner - row);
            int right = Math.max(0, row - (height - 1 - corner));
            graphics.fill(x + left, y + row, x + width - right, y + row + 1, color);
        }
    }

    static int withAlpha(int rgb, float alpha) {
        return Mth.ceil(Mth.clamp(alpha, 0, 1) * 255) << 24 | rgb & 0xFFFFFF;
    }

    static int mix(int from, int to, float amount) {
        int r = Math.round(Mth.lerp(amount, from >> 16 & 0xFF, to >> 16 & 0xFF));
        int g = Math.round(Mth.lerp(amount, from >> 8 & 0xFF, to >> 8 & 0xFF));
        int b = Math.round(Mth.lerp(amount, from & 0xFF, to & 0xFF));
        return r << 16 | g << 8 | b;
    }
}
