package dev.chelauncher.menu;

import java.io.IOException;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.logging.LogUtils;
import net.minecraft.Util;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.util.Mth;
import org.slf4j.Logger;

/** One in-flight decode, and at most two scenes on the GPU during a dissolve. */
public final class ThemeBackground {
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final int FADE_MS = 720;
    private final StageSurface surface = new StageSurface();

    private Scene current;
    private Scene previous;
    private CompletableFuture<Scene> loading;
    private Theme failed;
    private long opened;
    private long swapped;
    private float blend;

    public void prepare(Theme wanted) {
        if (loading == null && wanted != failed && (current == null || current.theme() != wanted)
                && (previous == null || previous.theme() != wanted)) {
            loading = CompletableFuture.supplyAsync(() -> {
                try {
                    return Scene.load(wanted);
                } catch (IOException error) {
                    throw new CompletionException(error);
                }
            }, Util.backgroundExecutor());
        }
    }

    private void update(Theme wanted, long now) {
        if (previous != null && now - swapped >= FADE_MS) {
            previous.close();
            previous = null;
        }
        // A quick click back can reverse a dissolve in place. Smoothstep is symmetric.
        if (previous != null && previous.theme() == wanted) {
            Scene old = current;
            current = previous;
            previous = old;
            swapped = now - (FADE_MS - Math.max(0, now - swapped));
        }
        if (loading != null && loading.isDone() && previous == null) {
            Scene ready = null;
            try {
                ready = loading.join();
                if (ready.theme() != wanted) {
                    ready.close();
                } else {
                    // Keep the current landscape alive while warming up the next one.
                    if (!ready.upload(current != null)) return;
                    previous = current;
                    current = ready;
                    swapped = now;
                    failed = null;
                }
            } catch (RuntimeException error) {
                if (ready != null) {
                    ready.close();
                }
                if (MenuTour.ENABLED) throw error;
                failed = wanted;
                LOGGER.warn("Could not display menu theme {}", wanted.id(), error);
            }
            loading = null;
        }
        prepare(wanted);
    }

    boolean loaded() {
        return current != null && current.theme() == ChelauncherMenu.theme() && loading == null;
    }

    boolean settled() {
        return loaded() && previous == null;
    }

    public boolean render(GuiGraphics graphics, Theme theme, int width, int height, float alpha) {
        long now = MenuTour.now();
        if (opened == 0) {
            opened = now;
        }
        update(theme, now);
        if (current == null) {
            return false;
        }
        float seconds = MenuTour.seconds(now - opened);
        RenderSystem.enableBlend();
        RenderSystem.defaultBlendFunc();
        float amount = 1;
        if (previous != null) {
            previous.draw(graphics, surface, width, height, alpha, seconds);
            float progress = Mth.clamp((now - swapped) / (float) FADE_MS, 0, 1);
            amount = progress * progress * (3 - 2 * progress);
        }
        blend = amount;
        current.draw(graphics, surface, width, height, alpha * amount, seconds);
        graphics.setColor(1, 1, 1, 1);
        // Gentle contrast just behind the shared footer.
        if (theme != Themes.PRISM) {
            graphics.fillGradient(0, height - Math.max(35, height / 6), width, height, 0x00050815, 0xCD050815);
        }
        return true;
    }

    private Scene heading() {
        return previous != null && blend < .5f ? previous : current;
    }

    private float headingOpacity(float rate) {
        if (previous == null) return 1;
        float t = Math.min(1, Math.abs(blend * 2 - 1) * rate);
        return t * t * (3 - 2 * t);
    }

    /** The wordmarks have different silhouettes. Only one should ever be legible. */
    public boolean drawTitle(GuiGraphics graphics, int width, int height, float alpha) {
        Scene visible = heading();
        return visible != null && visible.drawTitle(graphics, width, height, alpha * headingOpacity(1.35f));
    }

    /** The short caption starts fading just before the title and returns a little later. */
    public void drawSplash(GuiGraphics graphics, Theme selected, int width, int height, int color) {
        Theme visible = current != null ? heading().theme() : selected;
        MenuLayout.splash(graphics, visible, width, height, (color >>> 24) / 255f * headingOpacity(1));
    }

    public void clear() {
        opened = 0;
        surface.close();
        if (loading != null) {
            loading.thenAccept(Scene::close);
            loading = null;
        }
        if (previous != null) {
            previous.close();
            previous = null;
        }
        if (current != null) {
            current.close();
            current = null;
        }
        failed = null;
    }
}
