package dev.chelauncher.menu.mixin;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.MenuTour;
import dev.chelauncher.menu.ThemedButton;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractButton;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.network.chat.Component;
import net.minecraft.util.Mth;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

@Mixin(AbstractButton.class)
public abstract class AbstractButtonMixin extends AbstractWidget implements ThemedButton {
    @Unique private int chelauncher$role;
    @Unique private float chelauncher$scale;
    @Unique private long chelauncher$lastFrame;
    @Unique private float chelauncher$heat;

    private AbstractButtonMixin(int x, int y, int width, int height, Component message) {
        super(x, y, width, height, message);
    }

    @Override
    public void chelauncher$style(int role, int h, float scale) {
        chelauncher$role = role;
        chelauncher$scale = scale;
        height = h;
    }

    @Override
    public boolean chelauncher$render(GuiGraphics graphics) {
        if (chelauncher$role == 0 || ChelauncherMenu.theme() == null) return false;
        long now = MenuTour.now();
        boolean hot = active && (isHovered() || isFocused() && Minecraft.getInstance().getLastInputType().isKeyboard());
        float speed = Mth.clamp((now - chelauncher$lastFrame) / 148f, 0, 1);
        chelauncher$lastFrame = now;
        chelauncher$heat = Mth.clamp(chelauncher$heat + (hot ? speed : -speed), 0, 1);
        float hover = chelauncher$heat * chelauncher$heat * (3 - 2 * chelauncher$heat);
        int accent = ChelauncherMenu.theme().accent();
        int w = getWidth(), h = getHeight();
        graphics.pose().pushPose();
        graphics.pose().translate(getX(), getY(), 0);
        if (chelauncher$role == CREDITS) {
            ThemedButton.text(graphics, getMessage(), w * .5f, h * .5f, chelauncher$scale,
                w, hot ? accent : 0xDEE6F1, alpha * (hot ? 1 : .86f), false);
        } else {
            graphics.pose().translate(0, -hover * .46f, 0);
            ThemedButton.SKIN.draw(graphics, chelauncher$role, w, h, accent, active ? alpha : alpha * .79f, hover);
            if (chelauncher$role == KEY) {
                int color = !active ? 0x9295A1 : hot ? accent : 0xFFF9F2;
                ThemedButton.text(graphics, getMessage(), w * .5f, h * .5f, chelauncher$scale,
                    w - 6, color, alpha, false);
            }
        }
        graphics.pose().popPose();
        return true;
    }

    @Inject(method = "renderWidget", at = @At("HEAD"), cancellable = true)
    private void chelauncher$drawLabel(GuiGraphics graphics, int mouseX, int mouseY, float partialTick, CallbackInfo info) {
        if (chelauncher$render(graphics)) info.cancel();
    }
}
