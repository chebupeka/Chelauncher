package dev.chelauncher.menu;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Comparator;

import net.minecraft.Util;
import net.minecraft.client.Minecraft;
import net.minecraft.client.Screenshot;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.ImageButton;
import net.minecraft.client.gui.components.PlainTextButton;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
import org.lwjgl.glfw.GLFW;
import org.lwjgl.opengl.GL11C;
import org.lwjgl.system.MemoryUtil;

/** Opt-in test run in Gradle's separate game directory. Never writes the player's choice. */
public final class MenuTour {
    static final boolean ENABLED = Boolean.getBoolean("chelauncher.menu.tour");
    private static final int FRAMES = ENABLED ? Integer.getInteger("chelauncher.menu.frames", 0) : 0;
    private static final int FPS = Math.max(1, Integer.getInteger("chelauncher.menu.fps", 60));
    private static final int COUNT = Integer.getInteger("chelauncher.menu.count", Themes.ALL.size());
    private static final String START = System.getProperty("chelauncher.menu.start", Themes.ALL.get(0).id());
    private static boolean inputsChecked;
    private static boolean loadingCaptured;
    private static int stressStep;
    private static int dissolveFrames;
    private static Theme original;
    private static int first;
    private static int step = -1;
    private static long next;
    private static long deadline;
    private static long epoch;
    private static int frames;
    private static FileChannel film;
    private static ByteBuffer pixels;

    private MenuTour() {}

    public static void loadingFrame(GuiGraphics graphics, float progress) {
        if (!ENABLED || loadingCaptured || progress < .45f) return;
        loadingCaptured = true;
        graphics.flush();
        Minecraft game = Minecraft.getInstance();
        Screenshot.grab(game.gameDirectory, "chelauncher-loading.png", game.getMainRenderTarget(), message -> {});
    }

    public static long now() {
        return epoch == 0 ? Util.getMillis() : epoch + frames * 1000L / FPS;
    }

    static float seconds(long elapsed) {
        return epoch == 0 ? elapsed / 1000f : frames / (float) FPS;
    }

    public static void frame(Screen screen, ThemeSwitcher button, ThemeBackground background, GuiGraphics graphics) {
        if (!ENABLED) {
            return;
        }
        long now = Util.getMillis();
        if (step < 0) {
            if (Boolean.getBoolean("chelauncher.menu.hidden")) {
                GLFW.glfwHideWindow(Minecraft.getInstance().getWindow().getWindow());
            }
            step = 0;
            next = now + 3900;
            deadline = now + 60000;
            return;
        }
        if (now > deadline) {
            throw new IllegalStateException("Menu theme did not finish loading: " + ChelauncherMenu.choice());
        }
        if (now < next || !background.loaded()) {
            return;
        }
        if (step == 0 && Boolean.getBoolean("chelauncher.menu.stress") && stressStep < 4
                && stress(button, background)) return;
        if ((step == 0 || step > COUNT || epoch == 0) && !background.settled()) {
            return;
        }
        Minecraft game = Minecraft.getInstance();
        int count = Themes.ALL.size();
        double x = button.getX() + button.getWidth() / 2.0;
        double y = button.getY() + button.getHeight() / 2.0;
        if (step == 0) {
            if (Boolean.getBoolean("chelauncher.menu.inputs") && !inputsChecked) {
                inputsChecked = true;
                graphics.flush();
                testChoices(game);
                testLayout(game, screen);
                next = now + 800;
                return;
            }
            // Validate reverse wrap, keyboard focus, scroll and return to pack detection.
            screen.mouseClicked(x, y, GLFW.GLFW_MOUSE_BUTTON_MIDDLE);
            Theme detected = ChelauncherMenu.theme();
            screen.mouseClicked(x, y, GLFW.GLFW_MOUSE_BUTTON_RIGHT);
            require(Themes.adjacent(detected, -1));
            screen.keyPressed(GLFW.GLFW_KEY_RIGHT, 0, 0);
            require(detected.id());
            screen.mouseScrolled(x, y, -1);
            require(Themes.adjacent(detected, 1));
            screen.keyPressed(GLFW.GLFW_KEY_HOME, 0, 0);
            require(Themes.AUTO);
            first = Themes.ALL.indexOf(Themes.byId(START).orElseThrow());
            button.select(START);
            require(START);
            System.out.println("Menu test: first scene " + START);
            screen.setFocused(null);
        } else if (step <= COUNT) {
            int index = (first + step - 1) % count;
            String id = Themes.ALL.get(index).id();
            require(id);
            if (FRAMES > 0 && epoch == 0) {
                epoch = now;
                return;
            }
            graphics.flush();
            if (FRAMES == 0 || frames % FRAMES == Math.min(FPS * 2, FRAMES / 2)) {
                System.out.println("Menu test: screenshot " + id);
                Screenshot.grab(game.gameDirectory, "chelauncher-menu-" + id + ".png",
                    game.getMainRenderTarget(), message -> {});
            }
            if (FRAMES > 0) {
                capture(game);
                deadline = now + 60000;
                if (++frames % FRAMES != 0) {
                    return;
                }
            }
            if (step < COUNT || FRAMES == 0) {
                screen.mouseClicked(x, y, GLFW.GLFW_MOUSE_BUTTON_LEFT);
                screen.mouseReleased(x, y, GLFW.GLFW_MOUSE_BUTTON_LEFT);
                require(Themes.ALL.get((index + 1) % count).id());
                screen.setFocused(null);
            }
        } else {
            if (film != null) {
                MemoryUtil.memFree(pixels);
                try {
                    film.close();
                } catch (IOException error) {
                    throw new UncheckedIOException(error);
                }
                film = null;
            }
            game.stop();
        }
        step++;
        next = now + (FRAMES == 0 ? 1900 : 0);
        deadline = now + 60000;
    }

    // Only the test run can opt into a fixed-rate capture. FFmpeg reads these frames bottom to top.
    private static void capture(Minecraft game) {
        int width = game.getMainRenderTarget().width;
        int height = game.getMainRenderTarget().height;
        try {
            if (film == null) {
                Path directory = Path.of(System.getProperty("chelauncher.menu.recording", game.gameDirectory.getAbsolutePath()));
                Files.createDirectories(directory);
                film = FileChannel.open(directory.resolve("menu-" + width + "x" + height + ".rgba"),
                    StandardOpenOption.CREATE, StandardOpenOption.WRITE, StandardOpenOption.TRUNCATE_EXISTING);
                pixels = MemoryUtil.memAlloc(width * height * 4);
            }
            pixels.clear();
            GL11C.glReadPixels(0, 0, width, height, GL11C.GL_RGBA, GL11C.GL_UNSIGNED_BYTE, pixels);
            while (pixels.hasRemaining()) film.write(pixels);
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
    }

    private static void testChoices(Minecraft game) {
        for (Theme theme : Themes.ALL) {
            if (Themes.detect(theme.mods()::contains) != theme) {
                throw new IllegalStateException("Could not detect " + theme.id());
            }
        }
        try {
            Path file = Files.createTempFile(game.gameDirectory.toPath(), "menu-check-", ".json");
            try {
                for (String invalid : new String[] { "{}", "bad", "{\"theme\":\"old\"}" }) {
                    Files.writeString(file, invalid);
                    if (!ThemeSettings.load(file).choice().equals(Themes.AUTO)) {
                        throw new IllegalStateException("Failed to recover a missing theme");
                    }
                }
                for (Theme theme : Themes.ALL) {
                    new ThemeSettings(file, theme.id()).save();
                    if (!ThemeSettings.load(file).choice().equals(theme.id())) {
                        throw new IllegalStateException("Failed to restore " + theme.id());
                    }
                }
            } finally {
                Files.deleteIfExists(file);
            }
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
        System.out.println("Menu test: detected and restored all themes, including recovery.");
    }

    /** Exercise repeated input during decoding and a reversal mid-transition. */
    private static boolean stress(ThemeSwitcher button, ThemeBackground background) {
        if (stressStep == 0) {
            original = ChelauncherMenu.theme();
            for (int i = 1; i < Themes.ALL.size(); i++) button.select(Themes.adjacent(original, i));
            stressStep++;
        } else if (stressStep == 1 && background.loaded()) {
            if (background.settled()) throw new IllegalStateException("Missing first dissolve");
            if (++dissolveFrames < 3) return true;
            button.select(original.id());
            stressStep++;
        } else if (stressStep == 2 && background.settled()) {
            require(original.id());
            System.out.println("Menu test: reversed a running transition.");
            stressStep++;
            for (int i = 0; i < Themes.ALL.size() * 2; i++) {
                button.select(Themes.adjacent(ChelauncherMenu.theme(), 1));
                background.prepare(ChelauncherMenu.theme());
            }
        } else if (stressStep == 3 && background.settled()) {
            require(original.id());
            stressStep++;
            System.out.println("Menu test: rapid input during loading passed.");
            return false;
        }
        return true;
    }

    private static void testLayout(Minecraft game, Screen title) {
        var controls = title.children().stream().filter(AbstractWidget.class::isInstance)
            .map(AbstractWidget.class::cast).filter(w -> w.visible).toList();
        for (AbstractWidget key : controls) {
            if (key.getX() < 0 || key.getY() < 0 || (key.getX() + key.getWidth()) > title.width
                    || key.getY() + key.getHeight() > title.height) {
                throw new IllegalStateException("Off screen: " + key.getMessage().getString());
            }
            if (key.active && title.getChildAt(key.getX() + key.getWidth() * .5, key.getY() + key.getHeight() * .5)
                    .orElse(null) != key) {
                throw new IllegalStateException("Obscured hit area: " + key.getMessage().getString());
            }
            for (AbstractWidget other : controls) {
                if (key != other && key.getX() < (other.getX() + other.getWidth()) && (key.getX() + key.getWidth()) > other.getX()
                        && key.getY() < other.getY() + other.getHeight()
                        && key.getY() + key.getHeight() > other.getY()) {
                    throw new IllegalStateException("Overlapping controls: " + key.getMessage().getString()
                        + ", " + other.getMessage().getString());
                }
            }
        }
        MenuFooter footer = (MenuFooter) controls.stream().filter(MenuFooter.class::isInstance).findFirst().orElseThrow();
        title.setFocused(footer);
        if (!footer.isFocused() || footer.getTooltip() == null) {
            throw new IllegalStateException("No loader details on keyboard focus");
        }
        title.setFocused(null);
        System.out.println("Menu test: bounds, hit areas and keyboard focus passed for " + controls.size() + " controls.");
        // Only run the following navigation check from the isolated developer profile.
        for (int i = 0; i < 4; i++) {
            int target = i;
            var choices = title.children().stream().filter(Button.class::isInstance).map(Button.class::cast)
                .filter(key -> switch (target) {
                    case 0, 1 -> key instanceof ImageButton;
                    case 2 -> key.getMessage().equals(Component.translatable("menu.options"));
                    default -> key instanceof PlainTextButton;
                }).sorted(Comparator.comparingInt(Button::getX)).toList();
            Button key = choices.get(target == 1 ? 1 : 0);
            title.mouseClicked(key.getX() + key.getWidth() * .5, key.getY() + key.getHeight() * .5, 0);
            if (game.screen == null || game.screen == title) {
                throw new IllegalStateException("Button failed: " + key.getMessage().getString());
            }
            System.out.println("Menu test: opened " + game.screen.getClass().getName());
            game.setScreen(title);
        }
    }

    private static void require(String id) {
        if (!ChelauncherMenu.choice().equals(id)) {
            throw new IllegalStateException("Expected " + id + ", got " + ChelauncherMenu.choice());
        }
    }
}
