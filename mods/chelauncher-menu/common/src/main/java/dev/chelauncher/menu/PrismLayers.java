package dev.chelauncher.menu;

import java.util.List;
import java.util.Map;

import com.mojang.math.Axis;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.Mth;

/** Both screens sample the same orbital clock, including when they overlap. */
final class PrismLayers {
    // Optical centres, shadow radii and camera angles from art.ts and landing.ts.
    enum Art {
        QUASAR("_a", 835, 425, 45, -.14f),
        WARM("_b", 836, 395, 143, -.195f),
        ARC("", 835, 391, 145, .244f);

        final String suffix;
        final int cx, cy;
        final float radius, menuAngle;

        Art(String suffix, int cx, int cy, int radius, float menuAngle) {
            this.suffix = suffix;
            this.cx = cx;
            this.cy = cy;
            this.radius = radius;
            this.menuAngle = menuAngle;
        }
    }

    private static final Art ART = switch (System.getProperty("chelauncher.menu.prism.theme", "C")) {
        case "A" -> Art.QUASAR;
        case "B" -> Art.WARM;
        default -> Art.ARC;
    };
    static final String SKY = "scenes/prism" + ART.suffix;
    private static final String FRONT = "motion/prism_crown" + ART.suffix;
    private static final String SHORE = "motion/prism_shore" + ART.suffix;
    private static final String PAINT = "motion/radiance";
    static final List<String> DISK = List.of(FRONT, SHORE, PAINT);
    static final List<String> INTRO = List.of(SKY, FRONT, SHORE, PAINT);

    private static long previous = -1;
    private static double interval = 1000.0 / 60;
    private static double visualMillis;
    private static boolean overlap, titleDrawn;

    private PrismLayers() {}

    // Asset reloads can block the render thread for seconds. A slow frame
    // must not skip an orbit. Both render passes sample this same timeline.
    private static float seconds() {
        long now = MenuTour.now();
        if (previous >= 0 && now > previous) {
            // Same filter as MotionClock in the launcher. One blocked frame
            // raises the step by at most 12%, even during a texture upload.
            double dt = Math.min(64, now - previous);
            interval += .2 * (Math.min(dt, interval * 1.6) - interval);
            visualMillis += interval;
        }
        previous = now;
        return time();
    }

    static float time() {
        return (float) (visualMillis * .001);
    }

    static boolean hasTitle() {
        return overlap && titleDrawn;
    }

    // Minecraft draws the title under its fading logo. Once the title has
    // painted this frame, keep that one copy of the sky at full brightness.
    static boolean handoff(float elapsed) {
        boolean painted = hasTitle();
        titleDrawn = false;
        overlap = elapsed < 2;
        return painted;
    }

    private static void sprite(GuiGraphics g, ResourceLocation image, int width, int height) {
        g.blit(image, -width / 2, -height / 2, 0, 0, width, height, width, height);
    }

    /** Mirrors destination() in landing.ts in logical GUI coordinates. */
    static void draw(GuiGraphics g, Map<String, ResourceLocation> textures, PrismMatter matter,
                     boolean intro, float alpha) {
        int w = g.guiWidth(), h = g.guiHeight();
        float cover = Math.max(w / 1920f, h / 1080f) * 1.024f;
        float fit = Math.min(w / 1150f, h / 744f);
        float age = seconds();
        float phase = (age % 48f) * (Mth.TWO_PI / 48);
        if (!intro && overlap) {
            alpha = 1;
            titleDrawn = true;
        }

        g.setColor(1, 1, 1, alpha);
        var pose = g.pose();
        pose.pushPose();
        pose.translate(w * .5f + fit * 10 * Mth.cos(phase * 2), h * .5f + fit * 6 * Mth.sin(phase * 3), 0);
        pose.scale(cover, cover, 1);
        sprite(g, textures.get(SKY), 1920, 1080);
        pose.popPose();

        // Keep the horizon fixed while Minecraft replaces its startup
        // overlay with the title. The gas keeps the same material clock.
        float scale = Math.min(w * .94f, h * 1.53f) / 1672f;
        pose.pushPose();
        pose.translate(w * .786f, h * .458f, 0);
        pose.mulPose(Axis.ZP.rotation(ART.menuAngle));
        pose.scale(scale, scale, 1);
        var manager = Minecraft.getInstance().getTextureManager();
        if (!matter.draw(g, ART, manager.getTexture(textures.get(FRONT)).getId(),
                manager.getTexture(textures.get(PAINT)).getId(), alpha, age)) {
            g.blit(textures.get(FRONT), -ART.cx, -ART.cy, 0, 0, 1672, 941, 1672, 941);
        }
        pose.popPose();

        pose.pushPose();
        float size = Math.max(w * .973f, h * 1.34f) / 768;
        pose.translate(w * .846f + fit * 13 * Mth.sin(phase * 2),
            h * 1.146f + fit * 7 * Mth.cos(phase * 3), 0);
        pose.mulPose(Axis.ZP.rotation(.222f + .024f * Mth.sin(phase * 2)));
        pose.scale(size, size, 1);
        g.setColor(1, 1, 1, alpha * .31f);
        sprite(g, textures.get(SHORE), 768, 512);
        pose.popPose();
        g.setColor(1, 1, 1, 1);
    }
}
