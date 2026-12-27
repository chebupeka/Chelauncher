package dev.chelauncher.menu;

import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.logging.LogUtils;
import net.minecraft.client.Minecraft;
import org.slf4j.Logger;

/** Read the jar directly so a plain Fabric installation doesn't need Fabric API. */
public final class ModResources {
    private static final Logger LOGGER = LogUtils.getLogger();
    private static final String ROOT = "/assets/" + ChelauncherMenu.MOD_ID + "/";
    private static final Map<String, Map<String, String>> LANGUAGES = new HashMap<>();

    private ModResources() {}

    static Reader json(String name) throws IOException {
        return new InputStreamReader(open(name + ".json"), StandardCharsets.UTF_8);
    }

    static NativeImage image(String name) throws IOException {
        try (InputStream stream = open("textures/gui/" + name + ".png")) {
            return NativeImage.read(stream);
        }
    }

    static boolean exists(String path) {
        return ModResources.class.getResource(ROOT + path) != null;
    }

    static InputStream open(String path) throws IOException {
        InputStream stream = ModResources.class.getResourceAsStream(ROOT + path);
        if (stream == null) {
            throw new IOException("Missing Chelauncher Menu resource " + path);
        }
        return stream;
    }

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
        try (Reader reader = json("lang/" + code)) {
            for (Map.Entry<String, JsonElement> entry : JsonParser.parseReader(reader).getAsJsonObject().entrySet()) {
                texts.put(entry.getKey(), entry.getValue().getAsString());
            }
        } catch (IOException | RuntimeException error) {
            if ("en_us".equals(code) || "ru_ru".equals(code)) {
                LOGGER.warn("Could not read the menu texts for {}", code, error);
            }
        }
        return texts;
    }
}
