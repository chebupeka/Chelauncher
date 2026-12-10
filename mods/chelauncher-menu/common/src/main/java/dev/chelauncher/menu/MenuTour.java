package dev.chelauncher.menu;

import net.minecraft.Util;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;

/**
 * A check for the mod itself, run with -Dchelauncher.menu.tour=true: shows every theme in turn,
 * saves a screenshot of each and of the open picker to screenshots/, then quits the game.
 */
public final class MenuTour {
    private static final boolean ENABLED = Boolean.getBoolean("chelauncher.menu.tour");
    private static final long FIRST_WAIT = 8000;
    private static final long STEP_WAIT = 2500;

    private static int step = -1;
    private static long next;

    private MenuTour() {}

    public static void frame(Screen screen, GuiGraphics graphics) {
        if (!ENABLED) {
            return;
        }
        long now = Util.getMillis();
        if (step < 0) {
            step = 0;
            next = now + FIRST_WAIT;
            return;
        }
        if (now < next) {
            return;
        }
        next = now + STEP_WAIT;
        int themes = Themes.ALL.size();
        if (step > 0 && step <= themes + 1) {
            graphics.flush();
            String name = step <= themes ? Themes.ALL.get(step - 1).id() : "picker";
            Minecraft minecraft = Minecraft.getInstance();
            Screenshot.grab(minecraft.gameDirectory, "chelauncher-menu-" + name + ".png", minecraft.getMainRenderTarget(), message -> {});
        }
        if (step < themes) {
            ChelauncherMenu.choose(Themes.ALL.get(step).id());
            ThemeSwitcher.rebuild(screen);
        } else if (step == themes) {
            ChelauncherMenu.setPickerOpen(true);
            ThemeSwitcher.rebuild(screen);
        } else if (step == themes + 2) {
            ChelauncherMenu.choose(Themes.AUTO);
            ChelauncherMenu.setPickerOpen(false);
            Minecraft.getInstance().stop();
        }
        step++;
    }
}
