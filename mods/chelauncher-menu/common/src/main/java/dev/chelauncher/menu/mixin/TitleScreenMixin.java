package dev.chelauncher.menu.mixin;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.MenuLayout;
import dev.chelauncher.menu.MenuTour;
import dev.chelauncher.menu.Theme;
import dev.chelauncher.menu.ThemeBackground;
import dev.chelauncher.menu.ThemeSwitcher;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.SplashRenderer;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.renderer.PanoramaRenderer;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

@Mixin(TitleScreen.class)
public abstract class TitleScreenMixin extends Screen {
    @Shadow
    private SplashRenderer splash;

    @Unique
    private GuiGraphics chelauncher$graphics;

    private TitleScreenMixin(Component title) {
        super(title);
    }

    @Inject(method = "init", at = @At("TAIL"))
    private void chelauncher$layOut(CallbackInfo info) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null) {
            return;
        }
        MenuLayout.apply(theme, children(), width);
        splash = new SplashRenderer(MenuLayout.splash(theme));
        addRenderableWidget(new ThemeSwitcher(this));
    }

    @Inject(method = "render", at = @At("HEAD"))
    private void chelauncher$keepGraphics(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        chelauncher$graphics = graphics;
    }

    @Redirect(method = "render", at = @At(value = "INVOKE", target = "Lnet/minecraft/client/renderer/PanoramaRenderer;render(FF)V"))
    private void chelauncher$drawBackground(PanoramaRenderer panorama, float deltaTime, float alpha) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null || chelauncher$graphics == null) {
            panorama.render(deltaTime, alpha);
            return;
        }
        ThemeBackground.render(chelauncher$graphics, theme, width, height, alpha);
    }

    @Inject(method = "render", at = {
        @At(value = "INVOKE", target = "Lnet/minecraft/client/gui/components/LogoRenderer;renderLogo(Lnet/minecraft/client/gui/GuiGraphics;IF)V"),
        @At(value = "INVOKE", target = "Lnet/minecraft/client/gui/components/SplashRenderer;render(Lnet/minecraft/client/gui/GuiGraphics;ILnet/minecraft/client/gui/Font;I)V")
    })
    private void chelauncher$shiftLogo(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        Theme theme = ChelauncherMenu.theme();
        graphics.pose().pushPose();
        if (theme != null) {
            graphics.pose().translate(MenuLayout.logoShift(theme, width), 0, 0);
        }
    }

    @Inject(method = "render", at = {
        @At(value = "INVOKE", target = "Lnet/minecraft/client/gui/components/LogoRenderer;renderLogo(Lnet/minecraft/client/gui/GuiGraphics;IF)V", shift = At.Shift.AFTER),
        @At(value = "INVOKE", target = "Lnet/minecraft/client/gui/components/SplashRenderer;render(Lnet/minecraft/client/gui/GuiGraphics;ILnet/minecraft/client/gui/Font;I)V", shift = At.Shift.AFTER)
    })
    private void chelauncher$restoreLogo(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        graphics.pose().popPose();
    }

    @Inject(method = "render", at = @At("TAIL"))
    private void chelauncher$tour(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        MenuTour.frame(this, graphics);
    }

    /** Realms icons sit beside the centred Realms button, so a left-hand layout hides them. */
    @Inject(method = "realmsNotificationsEnabled", at = @At("HEAD"), cancellable = true, require = 0)
    private void chelauncher$hideRealmsIcons(CallbackInfoReturnable<Boolean> info) {
        Theme theme = ChelauncherMenu.theme();
        if (theme != null && theme.leftLayout()) {
            info.setReturnValue(false);
        }
    }
}
