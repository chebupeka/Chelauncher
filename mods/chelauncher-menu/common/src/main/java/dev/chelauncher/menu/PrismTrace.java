package dev.chelauncher.menu;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.BufferUploader;
import com.mojang.blaze3d.vertex.DefaultVertexFormat;
import com.mojang.blaze3d.vertex.Tesselator;
import com.mojang.blaze3d.vertex.VertexFormat;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.GameRenderer;
import net.minecraft.util.Mth;
import org.joml.Matrix4f;

/** The launcher progress stroke, in one draw with subpixel coordinates. */
final class PrismTrace {
    private static final int[] INKS = {
        0xFC567E, 0xFF9963, 0xFFE786, 0x6DF4CD, 0x6BCFFF, 0x8781FF, 0xECA4FF
    };
    private static final int PAPER = 0xFFFDF6;
    private static final int TRACK = 0xC6C5F2;
    private final BufferBuilder vertices;
    private final Matrix4f pose;
    private final float opacity;

    private PrismTrace(GuiGraphics g, float opacity) {
        this.opacity = opacity;
        this.pose = g.pose().last().pose();
        vertices = Tesselator.getInstance().getBuilder();
    }

    private void point(float x, float y, int color, float a) {
        vertices.vertex(pose, x, y, 0).color(color >> 16 & 255, color >> 8 & 255, color & 255,
            Math.round(255 * a * opacity)).endVertex();
    }

    private void strip(float left, float right, float height, int a, int b, float start, float end) {
        if (right <= left) return;
        point(left, -height, a, start);
        point(left, height, a, start);
        point(right, height, b, end);
        point(right, -height, b, end);
    }

    private void star(float x, float r) {
        // Four tapered rays share one centre. Only the leading edge carries a mark.
        for (int i = 0; i < 4; i++) {
            float dx = i == 0 ? 1 : i == 2 ? -1 : 0;
            float dy = i == 1 ? 1 : i == 3 ? -1 : 0;
            point(x, 0, PAPER, 1);
            point(x + (dx - dy) * r * .19f, (dy + dx) * r * .19f, PAPER, 1);
            point(x + dx * r, dy * r, PAPER, .74f);
            point(x + (dx + dy) * r * .19f, (dy - dx) * r * .19f, PAPER, 1);
        }
    }

    private void stroke(float width, float level, float time) {
        float head = width * level;
        strip(0, .13f * width, 1, TRACK, TRACK, 0, .36f);
        strip(.13f * width, .87f * width, 1, TRACK, TRACK, .36f, .36f);
        strip(.87f * width, width, 1, TRACK, TRACK, .36f, 0);
        float step = width / (INKS.length - 1);
        for (int i = 0; i + 1 < INKS.length && i * step < head; i++) {
            float part = Math.min(1, (head - i * step) / step);
            int next = net.minecraft.util.FastColor.ARGB32.lerp(part, INKS[i], INKS[i + 1]);
            strip(i * step, (i + part) * step, 1.5f, INKS[i], next, 1, 1);
        }

        // A reflection travels along the filled portion, never past the true progress.
        float light = ((time * .474f + .211f) % 1 * 1.56f - .025f) * width;
        float start = Math.max(0, light - .29f * width);
        float end = Math.min(head, light);
        if (end > start) {
            float k = .74f / (.29f * width);
            strip(start, end, 1.5f, PAPER, PAPER, k * (start - light + .29f * width),
                k * (end - light + .29f * width));
        }
        strip(Math.max(0, head - 62), head, 1.5f, 0x9CCFFF, PAPER, 0, .92f);
        star(head, 7.35f + .63f * Mth.sin(5.7f * time));
    }

    static void draw(GuiGraphics g, float opacity, float level, float time) {
        if (opacity <= 0) return;
        float scale = Math.min(g.guiWidth() / 1150f, g.guiHeight() / 744f);
        float width = PrismIntro.markWidth(g) / scale;
        float center = MenuLayout.center(g.guiWidth(), g.guiHeight());
        g.flush();
        g.pose().pushPose();
        g.pose().translate(center - width * scale * .5f, g.guiHeight() * .46f + scale * 106, 0);
        g.pose().scale(scale, scale, 1);
        RenderSystem.enableBlend();
        RenderSystem.defaultBlendFunc();
        RenderSystem.setShader(GameRenderer::getPositionColorShader);
        PrismTrace trace = new PrismTrace(g, opacity);
        trace.vertices.begin(VertexFormat.Mode.QUADS, DefaultVertexFormat.POSITION_COLOR);
        trace.stroke(width, level, time);
        BufferUploader.drawWithShader(trace.vertices.end());
        RenderSystem.disableBlend();
        g.pose().popPose();
    }
}
