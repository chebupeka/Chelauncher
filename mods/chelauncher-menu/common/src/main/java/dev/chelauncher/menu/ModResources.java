package dev.chelauncher.menu;

import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.logging.LogUtils;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.ResourceLocation;
import org.slf4j.Logger;

/**
 * The mod's texts and icons, read straight from its own jar: Fabric without Fabric API never
 * adds a mod's assets to the game's resources, and the menu must look the same either way.
 */
public final class ModResources {
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final String ROOT = "/assets/" + ChelauncherMenu.MOD_ID + "/";
    private static final Map<String, Map<String, String>> LANGUAGES = new HashMap<>();
    private static final Set<String> LOADED_ICONS = new HashSet<>();

    private ModResources() {}

    /** The text for a key in the game's language, falling back to English, then to the key. */
    public static String text(String key, Object... arguments) {
        String code = Minecraft.getInstance().getLanguageManager().getSelected();
        String value = language(code).getOrDefault(key, language("en_us").getOrDefault(key, key));
        return arguments.length == 0 ? value : String.format(value, arguments);
    }

    private static Map<String, String> language(String code) {
        return LANGUAGES.computeIfAbsent(code, ModResources::readLanguage);
    }

    private static Map<String, String> readLanguage(String code) {
        Map<String, String> texts = new HashMap<>();
        try (InputStream stream = ModResources.class.getResourceAsStream(ROOT + "lang/" + code + ".json")) {
            if (stream != null) {
                for (Map.Entry<String, JsonElement> entry : JsonParser.parseReader(new InputStreamReader(stream, StandardCharsets.UTF_8)).getAsJsonObject().entrySet()) {
                    texts.put(entry.getKey(), entry.getValue().getAsString());
                }
            }
        } catch (IOException | RuntimeException error) {
            LOGGER.warn("Could not read the menu texts for {}", code, error);
        }
        return texts;
    }

    /** A theme's 32x32 icon, uploaded the first time the menu draws it. */
    public static ResourceLocation icon(String choice) {
        ResourceLocation location = new ResourceLocation(ChelauncherMenu.MOD_ID, "theme_icon/" + choice);
        if (LOADED_ICONS.add(choice)) {
            try (InputStream stream = ModResources.class.getResourceAsStream(ROOT + "textures/gui/theme/" + choice + ".png")) {
                if (stream != null) {
                    Minecraft.getInstance().getTextureManager().register(location, new DynamicTexture(NativeImage.read(stream)));
                }
            } catch (IOException error) {
                LOGGER.warn("Could not read the menu icon {}", choice, error);
            }
        }
        return location;
    }
}
