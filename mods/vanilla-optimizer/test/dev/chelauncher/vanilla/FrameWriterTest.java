package dev.chelauncher.vanilla;

/** Runs in a separate JVM with only the packaged agent and this fixture. */
public final class FrameWriterTest {
    private FrameWriterTest() {}

    public static void main(String[] args) {
        Frames.sample(0L, 1, true);
        // The first complete frame after a long world load starts the sample.
        Frames.sample(20_000_000_000L, 1, true);
        for (int i = 1; i <= 600; i++) {
            Frames.sample(20_000_000_000L + i * 10_000_000L, 1, true);
        }
        Frames.sample(40_000_000_000L, 1, false);
        Frames.sample(80_000_000_000L, 2, true);
        // The agent's shutdown hook writes the result, if explicitly requested.
    }
}
