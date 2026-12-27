package dev.chelauncher.menu.fabric;

import java.nio.file.Path;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.Platform;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.loader.api.FabricLoader;

public final class ChelauncherMenuFabric implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        ChelauncherMenu.init(new Platform() {
            @Override
            public boolean isModLoaded(String id) {
                return FabricLoader.getInstance().isModLoaded(id);
            }

            @Override
            public String loader() {
                return isModLoaded("quilt_loader") ? "Quilt" : "Fabric";
            }

            @Override
            public int modCount() {
                return FabricLoader.getInstance().getAllMods().size();
            }

            @Override
            public Path configDirectory() {
                return FabricLoader.getInstance().getConfigDir();
            }
        });
    }
}
