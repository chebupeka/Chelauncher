package dev.chelauncher.menu;

import java.io.IOException;
import java.io.Reader;
import java.util.List;
import java.util.Map;

import com.google.gson.Gson;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.Mth;

/** Art-directed tracks, authored in the pixel coordinates of the original illustrations. */
record Storyboard(Map<String, int[]> sheets, Map<String, List<Cue>> scenes) {
    static Storyboard read() throws IOException {
        try (Reader input = ModResources.json("animation")) {
            return new Gson().fromJson(input, Storyboard.class);
        }
    }

    // 'at' = centre x, centre y, width, opacity. Path keys add the time in seconds at the front.
    // The flipbook and the path have independent periods so the wings can beat during a long flight.
    record Cue(String sheet, float loop, float offset, String tint, float[] at, float[][] path) {
        String image() {
            return "motion/" + sheet;
        }
    }

    static final class Actor {
        private final Cue cue;
        private final ResourceLocation texture;
        private final int width, height, columns, rows;
        private final float red, green, blue;

        Actor(Cue cue, ResourceLocation texture, int sheetWidth, int sheetHeight, int[] grid) {
            this.cue = cue;
            this.texture = texture;
            columns = grid[0];
            rows = grid[1];
            width = sheetWidth / columns;
            height = sheetHeight / rows;
            int rgb = cue.tint == null ? 0xFFFFFF : Integer.parseInt(cue.tint, 16);
            red = (rgb >> 16 & 255) / 255f;
            green = (rgb >> 8 & 255) / 255f;
            blue = (rgb & 255) / 255f;
        }

        // Shape-preserving Hermite tangents let a moving light ease through its keys
        // without overshooting an opacity peak or stopping at a waypoint.
        private static float tangent(float[][] path, int i, int axis) {
            int last = path.length - 1;
            if (i == last) i = 0;
            int before = i == 0 ? last - 1 : i - 1;
            float a = (path[before + 1][axis] - path[before][axis]) / (path[before + 1][0] - path[before][0]);
            float b = (path[i+1][axis] - path[i][axis]) / (path[i+1][0] - path[i][0]);
            return a * b <= 0 ? 0 : 2 * a * b / (a + b);
        }

        private static float sample(float[][] path, int next, int axis, float f) {
            float[] a = path[next - 1], b = path[next];
            float slope = f * (1 - f) * (b[0] - a[0]);
            return Mth.lerp(f * f * (3 - 2 * f), a[axis], b[axis])
                + slope * ((1-f) * tangent(path, next-1, axis) - f * tangent(path, next, axis));
        }

        void draw(GuiGraphics graphics, float seconds, float alpha) {
            float time = seconds + cue.offset;
            float x, y, size, opacity;
            if (cue.at != null) {
                x = cue.at[0];
                y = cue.at[1];
                size = cue.at[2];
                opacity = cue.at.length == 4 ? cue.at[3] : 1;
            } else {
                float[][] keys = cue.path;
                float position = time % keys[keys.length - 1][0];
                int right = 1;
                while (keys[right][0] < position) {
                    right++;
                }
                float[] a = keys[right - 1];
                float[] b = keys[right];
                float f = (position - a[0]) / (b[0] - a[0]);
                x = sample(keys, right, 1, f);
                y = sample(keys, right, 2, f);
                size = sample(keys, right, 3, f);
                opacity = sample(keys, right, 4, f);
            }
            if (alpha * opacity < .004f) {
                return;
            }
            int count = columns * rows;
            float phase = cue.loop == 0 ? 0 : time / cue.loop * count;
            int index = Mth.floor(phase);
            int frame = Math.floorMod(index, count);
            float scale = size / width;
            float weight = count > 1 ? phase - index : 0;
            graphics.pose().pushPose();
            graphics.pose().translate(x, y, 0);
            graphics.pose().scale(scale, scale, 1);
            drawPose(graphics, frame, alpha * opacity * (1 - weight));
            if (weight > .001f) drawPose(graphics, (frame + 1) % count, alpha * opacity * weight);
            graphics.pose().popPose();
        }

        private void drawPose(GuiGraphics graphics, int frame, float opacity) {
            graphics.setColor(red, green, blue, opacity);
            graphics.blit(texture, -width / 2, -height / 2, width, height,
                (frame % columns) * width, (frame / columns) * height, width, height,
                width * columns, height * rows);
        }
    }
}
