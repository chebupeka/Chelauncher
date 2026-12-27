package dev.chelauncher.menu.mixin;

import dev.chelauncher.menu.ThemedButton;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.ImageButton;
import net.minecraft.client.gui.components.PlainTextButton;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** These two vanilla subclasses override the normal AbstractButton renderer. */
@Mixin({ImageButton.class, PlainTextButton.class})
public abstract class ExtraButtonMixin {
    @Inject(method = "renderWidget", at = @At("HEAD"), cancellable = true)
    private void chelauncher$extra(GuiGraphics graphics, int mouseX, int mouseY, float delta, CallbackInfo info) {
        if (((ThemedButton) this).chelauncher$render(graphics)) info.cancel();
    }
}
