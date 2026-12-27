package dev.chelauncher.menu;

import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Tooltip;
import net.minecraft.client.gui.narration.NarrationElementOutput;
import net.minecraft.network.chat.Component;
import net.minecraft.util.Mth;
import org.lwjgl.glfw.GLFW;

/** One borderless text control at the foot of the screen. A swap never rebuilds the menu. */
public final class ThemeSwitcher extends AbstractWidget {
    private final Component action;
    private final float scale;
    private Component title;
    private long lastFrame;
    private float hover;

    public ThemeSwitcher(int screenWidth, int screenHeight) {
        super(0, 0, 0, 0, Component.empty());
        scale = MenuLayout.footerScale(screenWidth);
        setWidth(MenuLayout.switchWidth(screenWidth));
        height = 18;
        setX((screenWidth - getWidth()) / 2);
        setY(screenHeight - height);
        action = Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".switch"));
        setTooltip(Tooltip.create(Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".switch.help"))));
        setTooltipDelay(1400);
        refresh();
    }

    private void refresh() {
        String name = ChelauncherMenu.theme().title();
        title = Component.literal(Themes.AUTO.equals(ChelauncherMenu.choice())
            ? ModResources.text(ChelauncherMenu.MOD_ID + ".theme.auto", name) : name);
        setMessage(action.copy().append(" · ").append(title));
    }

    @Override
    protected void renderWidget(GuiGraphics graphics, int mouseX, int mouseY, float partialTick) {
        float mid = getX() + getWidth() / 2f;
        boolean hot = isHovered() || isFocused() && Minecraft.getInstance().getLastInputType().isKeyboard();
        long now = MenuTour.now();
        float speed = Mth.clamp((now - lastFrame) / 190f, 0, 1);
        lastFrame = now;
        hover = Mth.clamp(hover + (hot ? speed : -speed), 0, 1);
        float heat = hover * hover * (3 - 2 * hover);
        int accent = ChelauncherMenu.theme().accent();
        ThemedButton.text(graphics, getMessage(), mid, getY() + 10, scale, getWidth() - 6,
            mix(heat, 0xDCE2E9, accent), alpha * (.83f + .17f * heat), false);
    }

    private static int mix(float t, int a, int b) {
        return Math.round(Mth.lerp(t, a >> 16 & 255, b >> 16 & 255)) << 16
            | Math.round(Mth.lerp(t, a >> 8 & 255, b >> 8 & 255)) << 8
            | Math.round(Mth.lerp(t, a & 255, b & 255));
    }

    void select(String choice) {
        ChelauncherMenu.choose(choice);
        refresh();
    }

    private boolean swap(int direction) {
        select(direction == 0 ? Themes.AUTO : Themes.adjacent(ChelauncherMenu.theme(), direction));
        playDownSound(Minecraft.getInstance().getSoundManager());
        return true;
    }

    @Override
    public boolean mouseClicked(double x, double y, int button) {
        if (!active || !visible || !clicked(x, y)) {
            return false;
        }
        return switch (button) {
            case GLFW.GLFW_MOUSE_BUTTON_LEFT -> swap(1);
            case GLFW.GLFW_MOUSE_BUTTON_RIGHT -> swap(-1);
            case GLFW.GLFW_MOUSE_BUTTON_MIDDLE -> swap(0);
            default -> false;
        };
    }

    @Override
    public boolean mouseScrolled(double x, double y, double distance) {
        return active && visible && clicked(x, y) && distance != 0 && swap(distance > 0 ? -1 : 1);
    }

    @Override
    public boolean keyPressed(int key, int scanCode, int modifiers) {
        if (!active || !visible || !isFocused()) {
            return false;
        }
        return switch (key) {
            case GLFW.GLFW_KEY_ENTER, GLFW.GLFW_KEY_KP_ENTER, GLFW.GLFW_KEY_SPACE, GLFW.GLFW_KEY_RIGHT -> swap(1);
            case GLFW.GLFW_KEY_LEFT -> swap(-1);
            case GLFW.GLFW_KEY_HOME -> swap(0);
            default -> false;
        };
    }

    @Override
    protected void updateWidgetNarration(NarrationElementOutput output) {
        defaultButtonNarrationText(output);
    }
}
