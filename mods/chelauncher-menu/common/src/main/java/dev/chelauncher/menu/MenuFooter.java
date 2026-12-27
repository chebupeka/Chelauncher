package dev.chelauncher.menu;

import java.util.ArrayList;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Tooltip;
import net.minecraft.client.gui.narration.NarrationElementOutput;
import net.minecraft.network.chat.Component;

/** Fold the actual loader branding into a focusable caption. Keep the credits button separate. */
public final class MenuFooter extends AbstractWidget {
    private final List<String> details = new ArrayList<>();
    private final float scale;
    private final Component caption;
    private final int baseWidth;
    private String update;
    private boolean refresh = true;

    public MenuFooter(int screenWidth, int screenHeight) {
        super(6, screenHeight - 14, 0, 12, Component.empty());
        scale = MenuLayout.footerScale(screenWidth);
        Platform platform = ChelauncherMenu.platform();
        int count = platform.modCount();
        String key = "other";
        if (Minecraft.getInstance().getLanguageManager().getSelected().equals("ru_ru")) {
            int n = count % 100;
            if (n < 11 || n > 14) {
                if (count % 10 == 1) key = "one";
                else if (count % 10 >= 2 && count % 10 <= 4) key = "few";
            }
        } else if (count == 1) {
            key = "one";
        }
        String mods = ModResources.text(ChelauncherMenu.MOD_ID + ".mods." + key, count);
        String version = SharedConstants.getCurrentVersion().getName();
        String platformInfo = version + " · " + platform.loader();
        var font = Minecraft.getInstance().font;
        int available = MenuLayout.sideWidth(screenWidth) - 10;
        String full = platformInfo + " · " + mods;
        boolean compact = font.width(full) * scale > available;
        caption = Component.literal(compact ? platformInfo : full);
        if (compact) details.add(mods);
        baseWidth = Math.min(Math.round(font.width(caption) * scale), available);
        setWidth(baseWidth + 10);
        setMessage(caption);
        setTooltipDelay(260);
    }

    public void line(int index, String text) {
        if (text != null && !text.isBlank() && !details.contains(text)) {
            details.add(text);
            refresh = true;
        }
    }

    public void notice(int index, String text) {
        if (text != null && !text.isBlank() && !text.equals(update)) {
            update = text;
            refresh = true;
        }
    }

    @Override
    protected void renderWidget(GuiGraphics graphics, int mouseX, int mouseY, float delta) {
        if (refresh) {
            String message = String.join("\n", details);
            if (update != null) message += "\n\n" + update;
            if (!message.isBlank()) setTooltip(Tooltip.create(Component.literal(message)));
            refresh = false;
        }
        boolean hot = isHoveredOrFocused();
        int accent = ChelauncherMenu.theme().accent();
        ThemedButton.text(graphics, caption, getX() + baseWidth * .5f, getY() + 6, scale, baseWidth,
            hot ? accent : 0xDEE6F1, alpha * (hot ? 1 : .86f), false);
        if (update != null) {
            ThemedButton.text(graphics, Component.literal("↑"), getX() + baseWidth + 5, getY() + 6, 1, 9,
                0xFFDD86, alpha, false);
        }
    }

    @Override
    protected void updateWidgetNarration(NarrationElementOutput output) {
        defaultButtonNarrationText(output);
    }
}
