package dev.chelauncher.menu.forge;

import java.nio.file.Path;

import dev.chelauncher.menu.ChelauncherMenu;
import dev.chelauncher.menu.Platform;
import net.minecraftforge.api.distmarker.Dist;
import net.minecraftforge.fml.ModList;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.loading.FMLEnvironment;
import net.minecraftforge.fml.loading.FMLPaths;

@Mod(ChelauncherMenu.MOD_ID)
public final class ChelauncherMenuForge {
    public ChelauncherMenuForge() {
        // The themes only exist in the client's menu; a server loads the mod and does nothing.
        if (FMLEnvironment.dist != Dist.CLIENT) {
            return;
        }
        ChelauncherMenu.init(new Platform() {
            @Override
            public boolean isModLoaded(String id) {
                return ModList.get().isLoaded(id);
            }

            @Override
            public String loader() {
                // In 1.20.1 both forks use the "forge" id. Their metadata has the correct name.
                if (isModLoaded("neoforge")) return "NeoForge";
                return ModList.get().getModContainerById("forge")
                    .map(container -> container.getModInfo().getDisplayName())
                    .orElse("Forge");
            }

            @Override
            public int modCount() {
                return ModList.get().size();
            }

            @Override
            public Path configDirectory() {
                return FMLPaths.CONFIGDIR.get();
            }
        });
    }
}
