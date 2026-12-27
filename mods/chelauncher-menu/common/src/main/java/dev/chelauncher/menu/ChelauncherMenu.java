package dev.chelauncher.menu;

/** The pack's detected theme and the player's per-instance override. */
public final class ChelauncherMenu {
    public static final String MOD_ID = "chelauncher_menu";

    private static ThemeSettings settings;
    private static Platform loader;
    private static Theme detected = Themes.ALL.get(0);
    private static Theme current;

    private ChelauncherMenu() {}

    public static void init(Platform platform) {
        loader = platform;
        detected = Themes.detect(platform::isModLoaded);
        settings = ThemeSettings.load(platform.configDirectory().resolve("chelauncher-menu.json"));
        current = Themes.byId(settings.choice()).orElse(detected);
    }

    static Platform platform() {
        return loader;
    }

    /** The theme the menu shows, or null before the loader has set the mod up. */
    public static Theme theme() {
        return current;
    }

    /** A theme id, or {@link Themes#AUTO} for the theme picked from the pack's mods. */
    public static String choice() {
        return settings == null ? Themes.AUTO : settings.choice();
    }

    public static void choose(String choice) {
        if (settings != null && !settings.choice().equals(choice)) {
            settings = settings.withChoice(choice);
            current = Themes.byId(settings.choice()).orElse(detected);
            if (!MenuTour.ENABLED) {
                settings.save();
            }
        }
    }

}
