package dev.chelauncher.menu;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.logging.LogUtils;
import org.slf4j.Logger;

/** The player's choice, kept in config/chelauncher-menu.json; the launcher may write it too. */
record ThemeSettings(Path file, String choice) {
    private static final Logger LOGGER = LogUtils.getLogger();

    static ThemeSettings load(Path file) {
        try {
            JsonObject json = JsonParser.parseString(Files.readString(file, StandardCharsets.UTF_8)).getAsJsonObject();
            return new ThemeSettings(file, json.get("theme").getAsString());
        } catch (IOException | RuntimeException error) {
            // No file yet or one we cannot read: the theme follows the pack's mods.
            return new ThemeSettings(file, Themes.AUTO);
        }
    }

    ThemeSettings withChoice(String choice) {
        return new ThemeSettings(file, choice);
    }

    void save() {
        JsonObject json = new JsonObject();
        json.addProperty("theme", choice);
        try {
            Files.createDirectories(file.getParent());
            Files.writeString(file, json + "\n", StandardCharsets.UTF_8);
        } catch (IOException error) {
            LOGGER.warn("Could not save the menu theme to {}", file, error);
        }
    }
}
