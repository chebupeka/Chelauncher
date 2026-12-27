package dev.chelauncher.menu;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.logging.LogUtils;
import org.slf4j.Logger;

/** The player's choice, kept in config/chelauncher-menu.json; the launcher may write it too. */
record ThemeSettings(Path file, String choice) {
    private static final Logger LOGGER = LogUtils.getLogger();

    ThemeSettings {
        // Never pass a removed or malformed theme id to the texture manager.
        if (!Themes.AUTO.equals(choice) && Themes.byId(choice).isEmpty()) {
            choice = Themes.AUTO;
        }
    }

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
            Path pending = Files.createTempFile(file.getParent(), file.getFileName().toString(), ".tmp");
            try {
                Files.writeString(pending, json + "\n", StandardCharsets.UTF_8);
                try {
                    Files.move(pending, file, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
                } catch (AtomicMoveNotSupportedException unsupported) {
                    Files.move(pending, file, StandardCopyOption.REPLACE_EXISTING);
                }
            } finally {
                Files.deleteIfExists(pending);
            }
        } catch (IOException error) {
            LOGGER.warn("Could not save the menu theme to {}", file, error);
        }
    }
}
