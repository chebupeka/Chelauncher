package dev.chelauncher.menu.mixin;

import com.mojang.realmsclient.gui.screens.RealmsNotificationsScreen;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.MenuFooter;
import dev.chelauncher.menu.MenuLayout;
import dev.chelauncher.menu.MenuTour;
import dev.chelauncher.menu.Theme;
import dev.chelauncher.menu.ThemeBackground;
import dev.chelauncher.menu.ThemedButton;
import dev.chelauncher.menu.ThemeSwitcher;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.SplashRenderer;
import net.minecraft.client.gui.components.LogoRenderer;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.renderer.PanoramaRenderer;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(TitleScreen.class)
public abstract class TitleScreenMixin extends Screen {
    @Unique private GuiGraphics chelauncher$graphics;
    @Unique private ThemeSwitcher chelauncher$switcher;
    @Unique private MenuFooter chelauncher$footer;
    @Unique private final ThemeBackground chelauncher$background = new ThemeBackground();

    private TitleScreenMixin(Component title) {
        super(title);
    }

    @Inject(method = "init", at = @At("TAIL"))
    private void chelauncher$layOut(CallbackInfo info) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null) return;
        MenuLayout.apply(children(), width, height);
        chelauncher$background.prepare(theme);
        chelauncher$switcher = addRenderableWidget(new ThemeSwitcher(width, height));
        chelauncher$footer = addRenderableWidget(new MenuFooter(width, height));
    }

    @Inject(method = "render", at = @At("HEAD"))
    private void chelauncher$keepGraphics(GuiGraphics graphics, int mouseX, int mouseY, float delta, CallbackInfo info) {
        chelauncher$graphics = graphics;
    }

    @Redirect(method = "render", at = @At(value = "INVOKE", target = "Lnet/minecraft/client/renderer/PanoramaRenderer;render(FF)V"))
    private void chelauncher$drawBackground(PanoramaRenderer panorama, float delta, float alpha) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null || chelauncher$graphics == null
                || !chelauncher$background.render(chelauncher$graphics, theme, width, height, alpha)) {
            panorama.render(delta, alpha);
        }
    }

    @Redirect(method = "render", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/gui/components/LogoRenderer;renderLogo(Lnet/minecraft/client/gui/GuiGraphics;IF)V"))
    private void chelauncher$logo(LogoRenderer original, GuiGraphics graphics, int w, float alpha) {
        if (!chelauncher$background.drawTitle(graphics, width, height, alpha)) {
            graphics.pose().pushPose();
            if (ChelauncherMenu.theme() != null) MenuLayout.alignLogo(graphics.pose(), width, height);
            original.renderLogo(graphics, w, alpha);
            graphics.pose().popPose();
        }
    }

    @Redirect(method = "render", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/client/gui/components/SplashRenderer;render(Lnet/minecraft/client/gui/GuiGraphics;ILnet/minecraft/client/gui/Font;I)V"))
    private void chelauncher$splash(SplashRenderer original, GuiGraphics graphics, int w, Font font, int alpha) {
        if (ChelauncherMenu.theme() == null) original.render(graphics, w, font, alpha);
        else chelauncher$background.drawSplash(graphics, ChelauncherMenu.theme(), width, height, alpha);
    }

    // Vanilla and Fabric write the version directly, Forge supplies its own two lists of lines.
    @Redirect(method = "render", at = @At(value = "INVOKE", ordinal = 0,
        target = "Lnet/minecraft/client/gui/GuiGraphics;drawString(Lnet/minecraft/client/gui/Font;Ljava/lang/String;III)I"), require = 0)
    private int chelauncher$version(GuiGraphics graphics, Font font, String text, int x, int y, int color) {
        if (chelauncher$footer == null) return graphics.drawString(font, text, x, y, color);
        chelauncher$footer.line(0, text);
        return x + font.width(text);
    }

    @Inject(method = "render", at = @At("TAIL"))
    private void chelauncher$tour(GuiGraphics graphics, int mouseX, int mouseY, float delta, CallbackInfo info) {
        chelauncher$graphics = null;
        if (chelauncher$switcher != null) MenuTour.frame(this, chelauncher$switcher, chelauncher$background, graphics);
    }

    @Inject(method = "removed", at = @At("HEAD"))
    private void chelauncher$unload(CallbackInfo info) {
        chelauncher$background.clear();
        ThemedButton.SKIN.release();
    }

    // Realms must be initialised normally. Its added() callback reuses the data fetcher
    // when returning from Options, Language and other child screens.
    @Redirect(method = "render", require = 0, at = @At(value = "INVOKE",
        target = "Lcom/mojang/realmsclient/gui/screens/RealmsNotificationsScreen;render(Lnet/minecraft/client/gui/GuiGraphics;IIF)V"))
    private void chelauncher$realms(RealmsNotificationsScreen realms, GuiGraphics graphics, int x, int y, float delta) {
        graphics.pose().pushPose();
        if (ChelauncherMenu.theme() != null) MenuLayout.alignRealms(graphics.pose(), width, height);
        realms.render(graphics, x, y, delta);
        graphics.pose().popPose();
    }
}
