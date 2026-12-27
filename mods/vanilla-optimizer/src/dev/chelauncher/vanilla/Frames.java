package dev.chelauncher.vanilla;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardOpenOption;
import java.util.Locale;

/** Optional local frame timing. No overlay, no log output or allocations per frame. */
public final class Frames {
    private static final long WARMUP_NS = 3_000_000_000L;
    private static final long[] histogram = new long[10001]; // 0.1 ms bins, last bin >= 1 s
    private static int world;
    private static long first, previous, count, elapsed, slow, stalled;
    private static boolean measuring;

    private Frames() {}

    static void install() {
        Path output = Paths.get(System.getenv("CHELAUNCHER_FRAME_FILE"));
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            try {
                String sample = report();
                if (sample != null) {
                    Files.write(output, sample.getBytes(StandardCharsets.UTF_8), StandardOpenOption.CREATE_NEW);
                }
            } catch (Exception error) {
                System.err.println("[Chelauncher] Frame statistics unavailable: " + error);
            }
        }, "Chelauncher frame statistics"));
    }

    public static void tick(Object level, boolean paused, boolean active) {
        sample(System.nanoTime(), System.identityHashCode(level), level != null && !paused && active);
    }

    static synchronized void sample(long now, int level, boolean active) {
        if (!active || !measuring || level != world) {
            first = previous = now;
            world = level;
            measuring = active;
            return;
        }
        long start = previous;
        long ns = now - start;
        previous = now;
        // A frame crossing the warm-up boundary may include loading the world.
        if (start - first < WARMUP_NS || ns <= 0) return;
        histogram[(int) Math.min((ns + 99999) / 100000, histogram.length - 1)]++;
        count++;
        elapsed += ns;
        if (ns >= 50_000_000L) slow++;
        if (ns >= 100_000_000L) stalled++;
    }

    private static double percentile(int pct) {
        long target = (count * pct + 99) / 100;
        long seen = 0;
        for (int i = 0; i < histogram.length; i++) {
            seen += histogram[i];
            if (seen >= target) return i / 10.0;
        }
        return 0;
    }

    static synchronized String report() {
        if (elapsed < 5_000_000_000L || count < 30) return null;
        return String.format(Locale.ROOT,
                "{\"frameCount\":%d,\"durationMs\":%d,\"averageFps\":%.1f,\"p95Ms\":%.1f,"
                        + "\"p99Ms\":%.1f,\"over50Ms\":%d,\"over100Ms\":%d}",
                count, elapsed / 1_000_000, count * 1.0e9 / elapsed,
                percentile(95), percentile(99), slow, stalled);
    }
}
