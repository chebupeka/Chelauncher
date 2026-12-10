package dev.chelauncher.menu;

import java.util.List;

import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;

/** One look of the main menu: background scene, buttons, drifting motes and the mods it suits. */
public record Theme(
    String id,
    Palette palette,
    Shape shape,
    boolean leftLayout,
    Motes motes,
    Scenery scenery,
    List<String> mods
) {
    /** Colours as 0xRRGGBB. */
    public record Palette(int sky, int button, int border, int text) {}

    public enum Shape {
        SQUARE,
        /** Two thin frames, for brass, wood and magic. */
        DOUBLE,
        /** Cut top-left and bottom-right corners, for machines and space. */
        CUT
    }

    public record Motes(Drift drift, int width, int height, float opacity, int... colors) {}

    public enum Drift { FALL, RISE, WIND, FLOAT, TWINKLE, FIREFLY }

    @FunctionalInterface
    public interface Scenery {
        void draw(Canvas canvas);
    }

    public ResourceLocation icon() {
        return icon(id);
    }

    public Component title() {
        return title(id);
    }

    public static ResourceLocation icon(String choice) {
        return ModResources.icon(choice);
    }

    public static Component title(String choice) {
        return Component.literal(ModResources.text(ChelauncherMenu.MOD_ID + ".theme." + choice));
    }
}
