package dev.chelauncher.menu;

import java.util.List;

/** A bundled illustration, its highlight colour and the pack mods it matches. */
public record Theme(String id, int accent, List<String> mods) {
    public String title() {
        return ModResources.text(ChelauncherMenu.MOD_ID + ".theme." + id);
    }
}
