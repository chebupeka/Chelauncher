package dev.chelauncher.menu;

import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.logging.LogUtils;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.client.renderer.texture.TextureManager;
import net.minecraft.resources.ResourceLocation;

/** The painted environment, Blender mesh and animated actors visible in this theme. */
final class Scene implements AutoCloseable {
    /** Project the whole scene through one camera, preserving the model-to-plate alignment.
     * On cinema-width displays a slow pan reveals the part of the landscape outside the crop.
     * The opening and turning points are fractions of the available overscan, not of UI height.
     */
    private record Camera(float left, float opening, float turn, float seconds, boolean trackSatellite) {
        Camera(float left, float opening, float turn, float seconds) {
            this(left, opening, turn, seconds, false);
        }

        static Camera forTheme(String id) {
            return switch (id) {
                case "gears" -> new Camera(.46f, .60f, .954f, 68);
                case "reactor" -> new Camera(.523f, .742f, .237f, 74);
                case "arcanum" -> new Camera(.909f, .633f, .014f, 78);
                case "orbit" -> new Camera(.466f, .055f, .974f, 43.7f, true);
                case "prism" -> new Camera(.5f, .5f, .5f, 1);
                case "twilight" -> new Camera(.638f, .157f, .793f, 98);
                case "skyisland" -> new Camera(.466f, .074f, .383f, 83);
                case "dungeon" -> new Camera(.791f, .606f, .203f, 74);
                case "wasteland" -> new Camera(.638f, .034f, .832f, 81);
                case "farm" -> new Camera(.638f, .873f, .032f, 95);
                default -> new Camera(.5f, .5f, .5f, 1);
            };
        }

        float top(float elapsed) {
            double phase = elapsed * Math.PI * 2 / seconds;
            float t = (float) (.5 - .5 * Math.cos(phase));
            // Hold the view high until the satellite has cleared the top edge of the frame.
            if (trackSatellite) t *= t * t;
            return opening + (turn - opening) * t;
        }
    }

    private final Theme theme;
    private final Camera camera;
    private final Storyboard board;
    private final Map<String, NativeImage> images = new LinkedHashMap<>();
    private final Map<String, ResourceLocation> textures = new LinkedHashMap<>();
    private final List<Storyboard.Actor> actors = new ArrayList<>();
    private final String backdrop;
    private Stage stage;
    private PrismMatter matter;
    private TitleArt title;
    private final String heading;
    private int sky;
    private float entered = Float.NaN;

    private Scene(Theme theme, Storyboard board) {
        this.theme = theme;
        camera = Camera.forTheme(theme.id());
        this.board = board;
        backdrop = theme == Themes.PRISM ? PrismLayers.SKY : "scenes/" + theme.id();
        heading = "titles/" + theme.id();
    }

    /** Decode off the render thread. A discarded request never creates any GPU resources. */
    static Scene load(Theme theme) throws IOException {
        Scene scene = new Scene(theme, Storyboard.read());
        try {
            scene.images.put(scene.backdrop, ModResources.image(scene.backdrop));
            if (theme == Themes.PRISM) {
                scene.matter = new PrismMatter();
                for (String layer : PrismLayers.DISK) scene.images.put(layer, ModResources.image(layer));
            }
            if (ModResources.exists("textures/gui/" + scene.heading + ".png")) {
                NativeImage logo = ModResources.image(scene.heading);
                scene.images.put(scene.heading, logo);
                scene.title = TitleArt.measure(logo);
            }
            scene.stage = Stage.read(theme.id());
            if (scene.stage != null) {
                scene.images.put(scene.stage.flowMaterial(), ModResources.image(scene.stage.flowMaterial()));
                scene.images.put(scene.stage.surfaceMaterial(), ModResources.image(scene.stage.surfaceMaterial()));
                if (scene.stage.hasWaterSurface()) {
                    scene.images.put(Stage.WAVE, ModResources.image(Stage.WAVE));
                }
            }
            for (Storyboard.Cue cue : scene.board.scenes().get(theme.id())) {
                if (!scene.images.containsKey(cue.image())) {
                    scene.images.put(cue.image(), ModResources.image(cue.image()));
                }
            }
            return scene;
        } catch (IOException | RuntimeException error) {
            scene.close();
            throw error;
        }
    }

    Theme theme() {
        return theme;
    }

    boolean drawTitle(GuiGraphics g, int w, int h, float alpha) {
        if (title == null) return false;
        title.draw(g, textures.get(heading), w, h, alpha);
        return true;
    }

    /** Spread large image transfers over successive frames, keeping the previous scene moving. */
    boolean upload(boolean incremental) {
        TextureManager manager = Minecraft.getInstance().getTextureManager();
        for (var image : images.entrySet()) {
            if (textures.containsKey(image.getKey())) continue;
            ResourceLocation location = ResourceLocation.tryBuild(ChelauncherMenu.MOD_ID, theme.id() + "/" + image.getKey());
            DynamicTexture texture = new DynamicTexture(image.getValue());
            texture.setFilter(true, false);
            if (image.getKey().equals(heading)) Stage.antialiasTitle(texture.getId());
            manager.register(location, texture);
            textures.put(image.getKey(), location);
            if (incremental && !image.getKey().startsWith("motion/")) return false;
        }
        if (stage != null) {
            sky = manager.getTexture(textures.get(backdrop)).getId();
            try {
                stage.upload(manager.getTexture(textures.get(stage.flowMaterial())).getId(),
                    manager.getTexture(textures.get(stage.surfaceMaterial())).getId(),
                    stage.hasWaterSurface() ? manager.getTexture(textures.get(Stage.WAVE)).getId() : 0);
            } catch (RuntimeException error) {
                disableStage(error);
            }
        }
        for (Storyboard.Cue cue : board.scenes().get(theme.id())) {
            NativeImage atlas = images.get(cue.image());
            actors.add(new Storyboard.Actor(cue, textures.get(cue.image()), atlas.getWidth(),
                atlas.getHeight(), board.sheets().get(cue.sheet())));
        }
        return true;
    }

    // Drivers without a suitable framebuffer can still show the illustration and controls.
    private void disableStage(RuntimeException error) {
        stage.close();
        stage = null;
        if (MenuTour.ENABLED) throw error;
        LogUtils.getLogger().warn("Could not render 3D elements of theme {}", theme.id(), error);
    }

    void draw(GuiGraphics graphics, StageSurface surface, int width, int height, float alpha, float seconds) {
        // Start each scene at its own opening pose. Reversing the fade retains both clocks.
        if (Float.isNaN(entered) || seconds < entered) entered = seconds;
        seconds -= entered;
        NativeImage art = images.get(backdrop);
        int w = art.getWidth();
        int h = art.getHeight();
        float scale = Math.max(width / (float) w, height / (float) h);
        float left = (width - w * scale) * camera.left();
        float top = (height - h * scale) * camera.top(seconds);
        if (matter != null) PrismLayers.draw(graphics, textures, matter, false, alpha);
        graphics.pose().pushPose();
        graphics.pose().translate(left, top, 0);
        graphics.pose().scale(scale, scale, 1);
        graphics.setColor(1, 1, 1, alpha);
        if (stage != null) {
            graphics.flush();
            try {
                stage.draw(surface, sky, left / width, top / height, w * scale / width, h * scale / height,
                    w, h, seconds, alpha);
            } catch (RuntimeException error) {
                surface.close();
                disableStage(error);
            }
        }
        if (stage == null && theme != Themes.PRISM) {
            graphics.blit(textures.get(backdrop), 0, 0, 0, 0, w, h, w, h);
        }
        for (Storyboard.Actor actor : actors) {
            actor.draw(graphics, seconds, alpha);
        }
        graphics.pose().popPose();
    }

    @Override
    public void close() {
        if (matter != null) {
            matter.close();
            matter = null;
        }
        if (stage != null) {
            stage.close();
            stage = null;
        }
        for (var image : images.entrySet()) {
            ResourceLocation location = textures.get(image.getKey());
            if (location == null) {
                image.getValue().close();
            } else {
                // DynamicTexture owns the NativeImage once it has been registered.
                Minecraft.getInstance().getTextureManager().release(location);
            }
        }
        images.clear();
        textures.clear();
        actors.clear();
    }
}
