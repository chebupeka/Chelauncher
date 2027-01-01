package dev.chelauncher.menu.mixin;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.MenuTour;
import dev.chelauncher.menu.PrismIntro;
import dev.chelauncher.menu.Themes;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.LoadingOverlay;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.ModifyArg;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Only decorate the initial, non-reload overlay. Leave its render method running. */
@Mixin(LoadingOverlay.class)
public abstract class LoadingOverlayMixin {
    @Shadow @Final private boolean fadeIn;
    @Shadow private float currentProgress;
    @Shadow private long fadeOutStart;
    @Unique private PrismIntro chelauncher$intro;
    @Unique private boolean chelauncher$placed;

    @Unique
    private boolean chelauncher$prism() {
        return !fadeIn && ChelauncherMenu.theme() == Themes.PRISM;
    }

    @ModifyArg(method = "render", index = 5, require = 0, at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/gui/GuiGraphics;fill(Lnet/minecraft/client/renderer/RenderType;IIIII)V"))
    private int chelauncher$fadeColor(int color) {
        if (!chelauncher$prism()) return color;
        return chelauncher$intro == null ? (color & 0xFF000000) | 0x030303 : chelauncher$intro.backdrop(color);
    }

    @ModifyArg(method = "render", index = 3, require = 0, at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/gui/GuiGraphics;setColor(FFFF)V", ordinal = 0))
    private float chelauncher$mark(float alpha) {
        return chelauncher$intro != null && chelauncher$prism() ? chelauncher$intro.markOpacity(alpha) : alpha;
    }

    @Inject(method = "render", require = 0, at = @At(value = "INVOKE", remap = false,
        target = "Lcom/mojang/blaze3d/systems/RenderSystem;disableDepthTest()V"))
    private void chelauncher$drawSky(GuiGraphics graphics, int x, int y, float ticks, CallbackInfo info) {
        if (!chelauncher$prism()) return;
        if (chelauncher$intro == null) chelauncher$intro = new PrismIntro();
        chelauncher$intro.background(graphics, fadeOutStart);
    }

    // Bracket each original logo blit individually. No changes to the
    // image, blend mode, resource reloads or screens underneath the mark.
    @Inject(method = "render", require = 0, at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/gui/GuiGraphics;blit(Lnet/minecraft/resources/ResourceLocation;IIIIFFIIII)V"))
    private void chelauncher$placeMark(GuiGraphics graphics, int x, int y, float ticks, CallbackInfo info) {
        chelauncher$placed = chelauncher$intro != null && chelauncher$prism() && chelauncher$intro.placeMark(graphics);
    }

    @Inject(method = "render", require = 0, at = @At(value = "INVOKE", shift = At.Shift.AFTER,
        target = "Lnet/minecraft/client/gui/GuiGraphics;blit(Lnet/minecraft/resources/ResourceLocation;IIIIFFIIII)V"))
    private void chelauncher$restoreMark(GuiGraphics graphics, int x, int y, float ticks, CallbackInfo info) {
        if (chelauncher$placed) graphics.pose().popPose();
        chelauncher$placed = false;
    }

    @Inject(method = "drawProgressBar", at = @At("HEAD"), require = 0, cancellable = true)
    private void chelauncher$drawSpectrum(GuiGraphics graphics, int left, int top, int right, int bottom,
                                          float opacity, CallbackInfo info) {
        if (chelauncher$intro == null || !chelauncher$prism()) return;
        chelauncher$intro.progress(graphics, opacity, currentProgress);
        MenuTour.loadingFrame(graphics, currentProgress);
        info.cancel();
    }
}
