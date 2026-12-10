package dev.chelauncher.menu.mixin;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.Theme;
import dev.chelauncher.menu.ThemedButton;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractButton;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** Only the main menu's buttons take the theme; every other screen keeps the stone ones. */
@Mixin(AbstractButton.class)
public abstract class AbstractButtonMixin extends AbstractWidget {
    private AbstractButtonMixin(int x, int y, int width, int height, Component message) {
        super(x, y, width, height, message);
    }

    @Inject(method = "renderWidget", at = @At("HEAD"), cancellable = true)
    private void chelauncher$drawThemed(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null || !(Minecraft.getInstance().screen instanceof TitleScreen)) {
            return;
        }
        ThemedButton.draw(graphics, (AbstractButton) (Object) this, theme, alpha);
        info.cancel();
    }
}
