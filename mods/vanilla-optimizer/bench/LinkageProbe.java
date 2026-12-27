package dev.chelauncher.lab;

import dev.chelauncher.vanilla.FrameWriterTest;

/** Resolve class signatures without running the game or its initializers. */
public final class LinkageProbe {
    private LinkageProbe() {}

    public static void main(String[] args) throws Exception {
        for (String name : args) {
            Class<?> type = Class.forName(name.replace('/', '.'), false, ClassLoader.getSystemClassLoader());
            type.getDeclaredMethods();
            type.getDeclaredConstructors();
        }
        FrameWriterTest.main(new String[0]);
    }
}
