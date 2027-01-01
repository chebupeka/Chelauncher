package dev.chelauncher.menu;

import java.io.IOException;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.logging.LogUtils;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.client.renderer.texture.TextureManager;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.Mth;

/** Only the existing controls of the title screen opt in. Their callbacks and narration stay intact. */
public interface ThemedButton {
    int KEY = 1;
    int LANGUAGE = 2;
    int ACCESSIBILITY = 3;
    int CREDITS = 4;
    Skin SKIN = new Skin();

    void chelauncher$style(int role, int height, float scale);

    boolean chelauncher$render(GuiGraphics graphics);

    static float snap(float scale) {
        double grid = Minecraft.getInstance().getWindow().getGuiScale();
        return grid < 1 ? scale : (float) Math.max(1 / grid, Math.round(scale * grid) / grid);
    }

    static void label(GuiGraphics graphics, Component text, float cx, float cy, float scale,
                      int maxWidth, int color, float alpha) {
        text(graphics, text, cx, cy, scale, maxWidth, color, alpha, true);
    }

    static void text(GuiGraphics graphics, Component text, float cx, float cy, float scale,
                     int maxWidth, int color, float alpha, boolean outline) {
        if (alpha < .02f) return;
        Font font = Minecraft.getInstance().font;
        int length = font.width(text);
        if (length == 0) return;
        float size = Math.min(outline ? scale : snap(scale), maxWidth / (float) length);
        int opacity = Mth.ceil(alpha * 255) << 24;
        graphics.pose().pushPose();
        graphics.pose().translate(cx, cy, 0);
        graphics.pose().scale(size, size, 1);
        if (outline) {
            font.drawInBatch8xOutline(text.getVisualOrderText(), -length * .5f, -4,
                opacity | color, opacity | 0x100F19, graphics.pose().last().pose(),
                graphics.bufferSource(), LightTexture.FULL_BRIGHT);
        } else {
            graphics.drawString(font, text, -length / 2, -4, opacity | color, true);
        }
        graphics.pose().popPose();
    }

    /** Three Blender renders in one texture. The bevel never stretches at the corners. */
    final class Skin {
        private static final int[] SPECTRUM = {
            0xFF3757, 0xFF8A40, 0xFFDB64, 0x71F2AE, 0x2AD9EF, 0x5365FF, 0xAB57FD, 0xFF64B8
        };
        private ResourceLocation location;

        public void load() {
            if (location != null) return;
            TextureManager manager = Minecraft.getInstance().getTextureManager();
            try {
                DynamicTexture texture = new DynamicTexture(ModResources.image("motion/controls"));
                texture.setFilter(true, false);
                location = manager.register("chelauncher_controls", texture);
            } catch (IOException error) {
                LogUtils.getLogger().warn("Could not load the menu keys", error);
            }
        }

        public void release() {
            if (location != null) {
                Minecraft.getInstance().getTextureManager().release(location);
                location = null;
            }
        }

        public void draw(GuiGraphics g, int role, int w, int h, int accent, float alpha, float hover) {
            RenderSystem.enableBlend();
            RenderSystem.defaultBlendFunc();
            boolean prism = ChelauncherMenu.theme() == Themes.PRISM;
            if (prism) {
                g.setColor(1, 1, 1, 1);
                int shade = Math.round(19 + 21 * hover);
                g.fill(0, 0, w, h, Mth.ceil(alpha * 252) << 24 | shade * 0x010101);
                if (hover > .005f) {
                    int opacity = Mth.ceil(alpha * hover * 255) << 24;
                    int end = Math.round(hover * w);
                    for (int i = 0; i < SPECTRUM.length; ++i) {
                        int left = w * i / SPECTRUM.length;
                        if (left >= end) break;
                        int right = Math.min(end, w * (i + 1) / SPECTRUM.length);
                        g.fill(left, h - 1, right, h, opacity | SPECTRUM[i]);
                    }
                }
            } else if (location != null) {
                drawBevel(g, w, h, accent, alpha, hover);
            }
            if (location != null && alpha >= .02f && (role == LANGUAGE || role == ACCESSIBILITY)) {
                // GuiGraphics.fill ends its blend pass. Restore it for the
                // textured keys so they fade in at the same rate as labels.
                RenderSystem.enableBlend();
                RenderSystem.defaultBlendFunc();
                g.setColor(1, prism ? .976f : 1, prism ? .92f : 1, alpha);
                g.blit(location, 0, 0, w, h, role == LANGUAGE ? 0f : 96f, 96f, 96, 96, 896, 288);
            }
            g.setColor(1, 1, 1, 1);
        }

        private void drawBevel(GuiGraphics g, int w, int h, int accent, float alpha, float hover) {
            float light = 1 + .26f * hover;
            g.setColor(light, light, light, alpha * (.90f + .10f * hover));
            strip(g, w, h, 0);
            if (hover > .005f) {
                g.setColor((accent >> 16 & 255) / 255f, (accent >> 8 & 255) / 255f, (accent & 255) / 255f,
                    alpha * hover);
                strip(g, w, h, 192);
            }
        }

        public void flourish(GuiGraphics g, float cx, float cy, float half, int color, float alpha, float scale) {
            if (location == null) return;
            float pulse = .9f + .085f * Mth.sin((MenuTour.now() % 6700L) * Mth.TWO_PI / 6700f);
            int length = Math.round(25 * scale);
            int h = Math.round(12 * scale);
            int gap = Math.round(half + 5 * scale);
            RenderSystem.enableBlend();
            RenderSystem.defaultBlendFunc();
            g.setColor((color >> 16 & 255) / 255f, (color >> 8 & 255) / 255f, (color & 255) / 255f, pulse * alpha);
            int y = Math.round(cy - h*.5f);
            g.blit(location, Math.round(cx) - gap - length, y, length, h, 204f, 96f, 183, 96, 896, 288);
            g.blit(location, Math.round(cx) + gap, y, length, h, 503f, 96f, 183, 96, 896, 288);
            g.setColor(1, 1, 1, 1);
        }

        private void strip(GuiGraphics g, int w, int h, float v) {
            int side = Math.max(4, Math.round(h * .29f));
            g.blit(location, 0, 0, side, h, 0f, v, 28, 96, 896, 288);
            g.blit(location, side, 0, w - side * 2, h, 28f, v, 840, 96, 896, 288);
            g.blit(location, w - side, 0, side, h, 868f, v, 28, 96, 896, 288);
        }
    }
}
