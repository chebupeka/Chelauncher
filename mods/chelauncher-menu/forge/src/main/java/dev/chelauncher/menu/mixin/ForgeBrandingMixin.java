package dev.chelauncher.menu.mixin;

import java.util.function.BiConsumer;

import dev.chelauncher.menu.MenuFooter;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyArg;

@Mixin(TitleScreen.class)
public abstract class ForgeBrandingMixin extends Screen {
    private ForgeBrandingMixin(Component title) {
        super(title);
    }

    @Unique
    private MenuFooter chelauncher$caption() {
        for (var child : children()) {
            if (child instanceof MenuFooter footer) return footer;
        }
        return null;
    }

    @ModifyArg(method = "render", index = 2, require = 0, at = @At(value = "INVOKE", remap = false,
        target = "Lnet/minecraftforge/internal/BrandingControl;forEachLine(ZZLjava/util/function/BiConsumer;)V"))
    private BiConsumer<Integer, String> chelauncher$branding(BiConsumer<Integer, String> original) {
        MenuFooter chelauncher$footer = chelauncher$caption();
        return chelauncher$footer == null ? original : chelauncher$footer::line;
    }

    @ModifyArg(method = "render", index = 0, require = 0, at = @At(value = "INVOKE", remap = false,
        target = "Lnet/minecraftforge/internal/BrandingControl;forEachAboveCopyrightLine(Ljava/util/function/BiConsumer;)V"))
    private BiConsumer<Integer, String> chelauncher$updates(BiConsumer<Integer, String> original) {
        MenuFooter chelauncher$footer = chelauncher$caption();
        return chelauncher$footer == null ? original : chelauncher$footer::notice;
    }
}
