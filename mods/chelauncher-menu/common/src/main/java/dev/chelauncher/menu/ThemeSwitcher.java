package dev.chelauncher.menu;

import java.util.ArrayList;
import java.util.List;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.narration.NarrationElementOutput;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;

/**
 * The square in the menu's bottom-right corner showing the current theme. A click opens a grid
 * of every theme above it, clear of the vanilla buttons; a click on one switches the menu at
 * once, so themes can be tried in turn.
 */
public final class ThemeSwitcher extends AbstractWidget {
    private static final int TILE = 20;
    private static final int GAP = 2;
    private static final int ICON = 16;
    private static final int COLUMNS = 2;
    private static final int EDGE = 4;

    private final Screen screen;
    private final List<String> choices = new ArrayList<>();

    public ThemeSwitcher(Screen screen) {
        super(0, 0, TILE, TILE, Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".switch")));
        this.screen = screen;
        choices.add(Themes.AUTO);
        Themes.ALL.forEach(theme -> choices.add(theme.id()));
        layout();
    }

    private int rows() {
        return (choices.size() + COLUMNS - 1) / COLUMNS;
    }

    /** The widget covers the toggle and, while open, the grid above it. */
    private void layout() {
        if (ChelauncherMenu.pickerOpen()) {
            setWidth(COLUMNS * (TILE + GAP) - GAP);
            height = rows() * (TILE + GAP) + TILE;
        } else {
            setWidth(TILE);
            height = TILE;
        }
        setX(screen.width - EDGE - getWidth());
        setY(toggleY() + TILE - height);
    }

    private int toggleX() {
        return screen.width - EDGE - TILE;
    }

    private int toggleY() {
        return screen.height - TILE - 14;
    }

    private int tileX(int index) {
        return getX() + index % COLUMNS * (TILE + GAP);
    }

    private int tileY(int index) {
        return getY() + index / COLUMNS * (TILE + GAP);
    }

    @Override
    protected void renderWidget(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        Theme theme = ChelauncherMenu.theme();
        if (theme == null) {
            return;
        }
        boolean open = ChelauncherMenu.pickerOpen();
        int hovered = isHovered() ? tileAt(mouseX, mouseY) : -1;
        if (open) {
            for (int index = 0; index < choices.size(); index++) {
                String choice = choices.get(index);
                boolean lit = index == hovered || choice.equals(ChelauncherMenu.choice());
                tile(graphics, tileX(index), tileY(index), theme, choice, lit);
            }
        }
        tile(graphics, toggleX(), toggleY(), theme, ChelauncherMenu.choice(), open || hovered == choices.size());
        if (hovered >= 0) {
            graphics.renderTooltip(Minecraft.getInstance().font, tooltip(hovered), mouseX, mouseY);
        }
    }

    private void tile(GuiGraphics graphics, int x, int y, Theme theme, String choice, boolean lit) {
        ThemedButton.frame(graphics, x, y, TILE, TILE, theme, lit, true, alpha);
        graphics.setColor(1, 1, 1, alpha);
        int inset = (TILE - ICON) / 2;
        graphics.blit(Theme.icon(choice), x + inset, y + inset, ICON, ICON, 0f, 0f, 32, 32, 32, 32);
        graphics.setColor(1, 1, 1, 1);
    }

    private Component tooltip(int tile) {
        if (tile == choices.size()) {
            return getMessage();
        }
        String choice = choices.get(tile);
        if (choice.equals(Themes.AUTO)) {
            String detected = ChelauncherMenu.detected().title().getString();
            return Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".theme.auto.picked", detected));
        }
        return Theme.title(choice);
    }

    /** The tile under the pointer: a choice's index, the toggle as choices.size(), or -1. */
    private int tileAt(double mouseX, double mouseY) {
        if (inside(mouseX, mouseY, toggleX(), toggleY())) {
            return choices.size();
        }
        if (!ChelauncherMenu.pickerOpen()) {
            return -1;
        }
        for (int index = 0; index < choices.size(); index++) {
            if (inside(mouseX, mouseY, tileX(index), tileY(index))) {
                return index;
            }
        }
        return -1;
    }

    private static boolean inside(double mouseX, double mouseY, int x, int y) {
        return mouseX >= x && mouseX < x + TILE && mouseY >= y && mouseY < y + TILE;
    }

    @Override
    protected boolean clicked(double mouseX, double mouseY) {
        return active && visible && tileAt(mouseX, mouseY) >= 0;
    }

    @Override
    public void onClick(double mouseX, double mouseY) {
        int tile = tileAt(mouseX, mouseY);
        if (tile == choices.size()) {
            ChelauncherMenu.setPickerOpen(!ChelauncherMenu.pickerOpen());
            layout();
        } else if (tile >= 0) {
            ChelauncherMenu.choose(choices.get(tile));
            rebuild(screen);
        }
    }

    @Override
    public boolean mouseClicked(double mouseX, double mouseY, int button) {
        if (super.mouseClicked(mouseX, mouseY, button)) {
            return true;
        }
        // A click anywhere else on the menu folds the grid away.
        if (ChelauncherMenu.pickerOpen()) {
            ChelauncherMenu.setPickerOpen(false);
            layout();
        }
        return false;
    }

    /** Lays the menu out again for the new theme, after the click that asked for it is handled. */
    static void rebuild(Screen screen) {
        Minecraft minecraft = Minecraft.getInstance();
        minecraft.tell(() -> {
            if (minecraft.screen == screen) {
                screen.resize(minecraft, screen.width, screen.height);
            }
        });
    }

    @Override
    protected void updateWidgetNarration(NarrationElementOutput output) {
        defaultButtonNarrationText(output);
    }
}
