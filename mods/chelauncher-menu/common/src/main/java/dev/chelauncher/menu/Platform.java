package dev.chelauncher.menu;

import java.nio.file.Path;

/** What the menu needs from the loader it runs on. */
public interface Platform {
    boolean isModLoaded(String id);

    String loader();

    int modCount();

    Path configDirectory();
}
