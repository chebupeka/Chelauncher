package dev.chelauncher.menu;

import java.util.List;
import java.util.Random;

import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.PlainTextButton;
import net.minecraft.client.gui.components.events.GuiEventListener;

/** Where a theme puts the menu's buttons and logo, and what its splash says. */
public final class MenuLayout {
    private static final int SPLASHES = 3;
    /** One splash per launch, so laying the menu out again keeps the same line. */
    private static final int SPLASH = new Random().nextInt(SPLASHES) + 1;
    private static final int VANILLA_BUTTON_WIDTH = 200;
    private static final int VANILLA_LOGO_WIDTH = 256;
    /** Forge writes four version lines in the bottom-left corner; the buttons rise above them. */
    private static final int LIFT = 16;

    private MenuLayout() {}

    /** Moves the vanilla buttons to the left edge for a theme with a scene on the right. */
    public static void apply(Theme theme, List<? extends GuiEventListener> children, int screenWidth) {
        if (!theme.leftLayout()) {
            return;
        }
        int shift = margin(screenWidth) - (screenWidth / 2 - VANILLA_BUTTON_WIDTH / 2);
        for (GuiEventListener child : children) {
            // The copyright line stays in the bottom-right corner.
            if (child instanceof AbstractWidget widget && !(child instanceof PlainTextButton)) {
                widget.setX(widget.getX() + shift);
                widget.setY(widget.getY() - LIFT);
            }
        }
    }

    /** How far the logo and splash move to stand above the buttons. */
    public static int logoShift(Theme theme, int screenWidth) {
        if (!theme.leftLayout()) {
            return 0;
        }
        return margin(screenWidth) - (VANILLA_LOGO_WIDTH - VANILLA_BUTTON_WIDTH) / 2 - (screenWidth / 2 - VANILLA_LOGO_WIDTH / 2);
    }

    public static String splash(Theme theme) {
        return ModResources.text(ChelauncherMenu.MOD_ID + ".splash." + theme.id() + "." + SPLASH);
    }

    private static int margin(int screenWidth) {
        return Math.max(32, screenWidth / 14);
    }
}
