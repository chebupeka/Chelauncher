package dev.chelauncher.menu;

/** Which theme the player chose, which one the menu shows, and whether the picker is open. */
public final class ChelauncherMenu {
    public static final String MOD_ID = "chelauncher_menu";

    private static ThemeSettings settings;
    private static Theme detected = Themes.ALL.get(0);
    /** Kept across menu rebuilds, so the picker stays open while the player tries themes. */
    private static boolean pickerOpen;

    private ChelauncherMenu() {}

    public static void init(Platform platform) {
        detected = Themes.detect(platform::isModLoaded);
        settings = ThemeSettings.load(platform.configDirectory().resolve("chelauncher-menu.json"));
    }

    /** The theme the menu shows, or null before the loader has set the mod up. */
    public static Theme theme() {
        if (settings == null) {
            return null;
        }
        return Themes.byId(settings.choice()).orElse(detected);
    }

    /** A theme id, or {@link Themes#AUTO} for the theme picked from the pack's mods. */
    public static String choice() {
        return settings == null ? Themes.AUTO : settings.choice();
    }

    public static void choose(String choice) {
        if (settings != null) {
            settings = settings.withChoice(choice);
            settings.save();
        }
    }

    public static Theme detected() {
        return detected;
    }

    public static boolean pickerOpen() {
        return pickerOpen;
    }

    public static void setPickerOpen(boolean open) {
        pickerOpen = open;
    }
}
