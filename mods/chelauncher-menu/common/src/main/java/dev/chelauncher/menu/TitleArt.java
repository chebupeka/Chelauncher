package dev.chelauncher.menu;

import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.blaze3d.systems.RenderSystem;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.resources.ResourceLocation;

/** Frame each supplied title by its visible silhouette, preserving the original PNG and alpha. */
record TitleArt(int left, int top, int width, int height, int textureWidth, int textureHeight) {
    static TitleArt measure(NativeImage image) {
        int w = image.getWidth(), h = image.getHeight();
        int left = w, top = h, right = 0, bottom = 0;
        for (int y = 0; y < h; y += 3) {
            for (int x = 0; x < w; x += 3) {
                if ((image.getPixelRGBA(x, y) >>> 24) > 85) {
                    left = Math.min(left, x);
                    right = Math.max(right, x);
                    top = Math.min(top, y);
                    bottom = Math.max(bottom, y);
                }
            }
        }
        left = Math.max(0, left-6);
        top = Math.max(0, top-6);
        return new TitleArt(left, top, Math.min(w, right+7)-left, Math.min(h, bottom+7)-top,w,h);
    }

    void draw(GuiGraphics g, ResourceLocation location, int w, int h, float alpha) {
        float size = Math.min(MenuLayout.panel(w, h) / (float) width, .229f * h / height);
        g.pose().pushPose();
        g.pose().translate(MenuLayout.center(w, h) - size * width / 2, h * .151f - size * height / 2, 0);
        g.pose().scale(size, size, 1);
        RenderSystem.enableBlend();
        RenderSystem.defaultBlendFunc();
        g.setColor(1, 1, 1, alpha);
        g.blit(location, 0, 0, left, top, width, height, textureWidth, textureHeight);
        g.setColor(1, 1, 1, 1);
        g.pose().popPose();
    }
}
