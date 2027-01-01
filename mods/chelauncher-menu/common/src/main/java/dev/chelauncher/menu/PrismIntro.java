package dev.chelauncher.menu;

import java.io.IOException;
import java.util.HashMap;
import java.util.Map;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.logging.LogUtils;
import net.minecraft.Util;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.Mth;

/** Artwork only. Minecraft owns its logo, loading tasks, errors and fade clock. */
public final class PrismIntro {
    private final Map<String, ResourceLocation> textures = new HashMap<>();
    private final PrismMatter matter = new PrismMatter();
    private boolean tried;
    private float previous = -1;
    private float age, delta, shown;

    private void release() {
        matter.close();
        var manager = Minecraft.getInstance().getTextureManager();
        textures.values().forEach(manager::release);
        textures.clear();
    }

    private void prepare() {
        tried = true;
        var manager = Minecraft.getInstance().getTextureManager();
        try {
            for (String layer : PrismLayers.INTRO) {
                DynamicTexture texture = new DynamicTexture(ModResources.image(layer));
                try {
                    texture.setFilter(true, false);
                    textures.put(layer, manager.register("chelauncher_intro", texture));
                } catch (RuntimeException error) {
                    texture.close();
                    throw error;
                }
            }
        } catch (IOException | RuntimeException error) {
            release();
            LogUtils.getLogger().warn("Could not read the intro scene", error);
        }
    }

    public int backdrop(int color) {
        return PrismLayers.hasTitle() ? 0 : (color & 0xFF000000) | 0x030303;
    }

    private static float smooth(float fraction) {
        float t = Mth.clamp(fraction, 0, 1);
        return t * t * (3 - 2 * t);
    }

    static float markWidth(GuiGraphics g) {
        return Math.min(g.guiWidth() * .377f, g.guiHeight() * .607f);
    }

    /** Put the game's two logo halves in the same column as the title controls. */
    public boolean placeMark(GuiGraphics g) {
        if (textures.isEmpty()) return false;
        int w = g.guiWidth(), h = g.guiHeight();
        float scale = markWidth(g) / Math.max(1, Math.min(w * .75f, h));
        var pose = g.pose();
        pose.pushPose();
        pose.translate(MenuLayout.center(w, h), h * .46f, 0);
        pose.scale(scale, scale, 1);
        // Match the integer centre used for the two blit calls.
        pose.translate(-(w / 2), -(h / 2), 0);
        return true;
    }

    public float markOpacity(float original) {
        if (textures.isEmpty()) return original;
        return smooth(age / .58f) * smooth(original);
    }

    public void background(GuiGraphics graphics, long fadeOutStart) {
        float elapsed = fadeOutStart < 0 ? 0 : (Util.getMillis() - fadeOutStart) / 1000f;
        if (!tried) prepare();
        if (textures.isEmpty()) return;
        boolean painted = PrismLayers.handoff(elapsed);
        if (elapsed >= 2) {
            release();
            return;
        }
        if (!painted) {
            // A modded client can open a different screen first. Let it through
            // using the game's own fade when the matching title isn't underneath.
            float alpha = 1 - smooth((elapsed - 1.4f) / .6f);
            if (alpha >= 1) graphics.fill(0, 0, graphics.guiWidth(), graphics.guiHeight(), 0xFF030303);
            RenderSystem.enableBlend();
            RenderSystem.defaultBlendFunc();
            PrismLayers.draw(graphics, textures, matter, true, alpha);
        }
        float now = PrismLayers.time();
        delta = previous < 0 ? 0 : now - previous;
        age += delta;
        previous = now;
    }

    public void progress(GuiGraphics graphics, float opacity, float progress) {
        float target = Mth.clamp(progress, 0, 1);
        shown = Mth.lerp((float) -Math.expm1(-delta / .075f), shown, target);
        if (Math.abs(shown - target) < .001f) shown = target;
        PrismTrace.draw(graphics, markOpacity(opacity), shown, age);
    }
}
