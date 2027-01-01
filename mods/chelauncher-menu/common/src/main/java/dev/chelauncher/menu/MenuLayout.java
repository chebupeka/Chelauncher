package dev.chelauncher.menu;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Random;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.ImageButton;
import net.minecraft.client.gui.components.PlainTextButton;
import net.minecraft.client.gui.components.Tooltip;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.network.chat.Component;
import net.minecraft.util.Mth;

/** Preserve vanilla's layout groups, including the split Mods / Realms row used by Forge. */
public final class MenuLayout {
    private static final int SPLASH = new Random().nextInt(3) + 1;

    private MenuLayout() {}

    static int center(int width, int height) {
        // Keep the title clear of the moon and the first pass of the airship on 4:3.
        float wide = Mth.clamp((width / (float) height - 1.33f) * 3, 0, 1);
        return Math.max(74, Math.round(width * Mth.lerp(wide, .232f, .248f)));
    }

    private static float unit(int height) {
        return Mth.clamp(height / 300f, .875f, 1.8f);
    }

    static int panel(int width, int height) {
        return 2 * Math.min(center(width, height) - 8, Math.round(111 * unit(height)));
    }

    public static float footerScale(int width) {
        return Math.min(ThemedButton.snap(.78f), width / 380f);
    }

    public static int switchWidth(int width) {
        return Math.min(205, Math.round(width * .46f));
    }

    public static int sideWidth(int width) {
        return (width - switchWidth(width)) / 2 - 12;
    }

    private static void place(Button key, int role, int x, int y, int w, int h, float scale) {
        key.setX(x);
        key.setY(y);
        key.setWidth(w);
        ((ThemedButton) key).chelauncher$style(role, h, scale);
    }

    public static void apply(List<? extends GuiEventListener> children, int width, int height) {
        ThemedButton.SKIN.load();
        int center = center(width, height);
        int span = panel(width, height);
        int left = center - span / 2;
        float unit = unit(height);
        int h = Math.round(22 * unit);
        int gap = Math.max(2, Math.round(3 * unit));
        int top = Math.round(height * .365f);
        int last = top + 3 * (h + gap) + Math.round(6 * unit);
        int sideWidth = (span - 2*h - gap*3) / 2;
        int originalTop = height / 4 + 48;
        List<Button> main = new ArrayList<>();
        for (GuiEventListener child : children) {
            if (!(child instanceof Button button)) continue;
            int dy = button.getY() - originalTop;
            int dx = button.getX() - width / 2;
            if (button instanceof PlainTextButton && button.getY() == height - 10) {
                float size = footerScale(width);
                button.setTooltip(Tooltip.create(button.getMessage()));
                button.setTooltipDelay(375);
                button.setMessage(Component.literal("© Mojang AB"));
                int w = Math.round(Minecraft.getInstance().font.width(button.getMessage()) * size);
                place(button, ThemedButton.CREDITS, width - w - 6, height - 14, w, 12, size);
            } else if (button instanceof ImageButton && dy == 84 && (dx == -124 || dx == 104)) {
                boolean lang = dx < 0;
                place(button, lang ? ThemedButton.LANGUAGE : ThemedButton.ACCESSIBILITY,
                    lang ? left : left + span - h, last, h, h, 1);
                button.setTooltip(Tooltip.create(Component.translatable(lang ? "options.language" : "options.accessibility")));
                button.setTooltipDelay(375);
            } else if ((dx == -100 || dx == 2) && (dy == 0 || dy == 24 || dy == 48 || dy == 84)
                    && (button.getWidth() == 200 || button.getWidth() == 98)) {
                main.add(button);
            }
        }
        main.sort(Comparator.comparingInt(Button::getY).thenComparingInt(Button::getX));
        for (Button button : main) {
            int dy = button.getY() - originalTop;
            boolean right = button.getX() > width / 2;
            boolean split = button.getWidth() == 98;
            int w = split ? (span - gap) / 2 : span;
            int x = right ? left + span - w : left;
            int y = top + dy / 24 * (h + gap);
            if (dy == 84) {
                w = sideWidth;
                x = right ? left + span - h - gap - w : left + h + gap;
                y = last;
                Minecraft game = Minecraft.getInstance();
                if (right && button.getMessage().equals(Component.translatable("menu.quit"))
                        && game.getLanguageManager().getSelected().equals("ru_ru")
                        && game.font.width(button.getMessage()) * ThemedButton.snap(unit) > w - 12) {
                    button.setTooltip(Tooltip.create(button.getMessage()));
                    button.setTooltipDelay(500);
                    button.setMessage(Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".quit")));
                }
            }
            place(button, ThemedButton.KEY, x, y, w, h, (dy == 84 ? 1f : 1.075f) * unit);
        }
    }

    public static void alignRealms(PoseStack pose, int width, int height) {
        float unit = unit(height);
        int h = Math.round(22 * unit);
        int y = Math.round(height * .365f) + 2 * (h + Math.max(2, Math.round(3 * unit)));
        pose.translate(center(width, height) + panel(width, height) / 2f + 32, y + h / 2f, 0);
        pose.scale(.8f, .8f, 1);
        pose.translate(-width / 2 - 90, -height / 4 - 106, 0);
    }

    public static void alignLogo(PoseStack pose, int width, int height) {
        float size = panel(width, height) * 1.035f / 274;
        int top = Math.round(height * .194f - 38 * size);
        pose.translate(center(width, height), top, 0);
        pose.scale(size, size, 1);
        pose.translate(-width / 2, -30, 0);
    }

    static void splash(GuiGraphics graphics, Theme theme, int width, int height, float opacity) {
        if (theme == Themes.PRISM) return;
        Component text = Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".splash." + theme.id() + "." + SPLASH));
        int span = panel(width, height);
        float cx = center(width, height);
        float cy = height * .305f;
        float size = Math.min(ThemedButton.snap(unit(height)), span * .645f / Minecraft.getInstance().font.width(text));
        float half = Minecraft.getInstance().font.width(text) * size / 2;
        ThemedButton.label(graphics, text, cx, cy, size, span, 0xFFF2D7, opacity);
        ThemedButton.SKIN.flourish(graphics, cx, cy, half, theme.accent(), opacity, unit(height));
    }
}
