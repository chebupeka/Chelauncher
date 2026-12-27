package dev.chelauncher.lab;

import org.lwjgl.system.MemoryUtil;
import java.lang.management.ManagementFactory;
import java.nio.ByteBuffer;

public final class MemoryProbe {
    private static volatile long result;
    static long round(long ptr, int count) {
        long sum = 0;
        for (int i = 0; i < count; i++) {
            long p = ptr + (i & 65535) * 32L;
            MemoryUtil.memPutFloat(p, i * .75f);
            MemoryUtil.memPutFloat(p + 4, i * -1.5f);
            MemoryUtil.memPutFloat(p + 8, i+3);
            MemoryUtil.memPutInt(p + 12, i ^ 0xFF3355FF);
            MemoryUtil.memPutFloat(p + 16, i * .001f);
            MemoryUtil.memPutFloat(p + 20, i * .00125f);
            MemoryUtil.memPutInt(p + 24, i ^ 0xF000F0);
            MemoryUtil.memPutInt(p + 28, i);
            sum += MemoryUtil.memGetInt(p + 4);
        }
        return sum;
    }

    public static void main(String[] args) throws Exception {
        ByteBuffer data = MemoryUtil.memAlloc(65536 * 32);
        var allocations = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        try {
            long address = MemoryUtil.memAddress(data);
            for (int i = 0; i < 8; i++) result = round(address, 1_000_000);
            long[] times = new long[11], used = new long[11];
            for (int i = 0; i < times.length; i++) {
                long before = allocations.getCurrentThreadAllocatedBytes();
                long t = System.nanoTime();
                result = round(address, 5_000_000);
                times[i] = System.nanoTime() - t;
                used[i] = allocations.getCurrentThreadAllocatedBytes() - before;
            }
            java.util.Arrays.sort(times);
            java.util.Arrays.sort(used);
            System.out.printf(java.util.Locale.ROOT, "mode0 %.3f ns/quad %.3f B/quad checksum %d%n",
                    times[5] / 5000000.0, used[5] / 5000000.0, result);
            byte[] raw = new byte[data.remaining()];
            data.duplicate().get(raw);
            java.nio.file.Files.write(java.nio.file.Path.of("memory-0.bin"), raw);
        } finally {
            MemoryUtil.memFree(data);
        }
    }
}
