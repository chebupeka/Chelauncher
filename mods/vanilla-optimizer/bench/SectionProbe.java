package dev.chelauncher.lab;

import com.mojang.blaze3d.vertex.ByteBufferBuilder;
import com.mojang.blaze3d.vertex.QuadInstance;
import com.mojang.blaze3d.vertex.SectionBufferBuilder;
import com.mojang.renderpearl.api.pipeline.PrimitiveTopology;
import net.minecraft.client.renderer.chunk.ChunkSectionLayer;
import net.minecraft.client.resources.model.geometry.BakedQuad;
import net.minecraft.core.Direction;
import org.joml.Vector3f;

import java.lang.management.ManagementFactory;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Locale;

/** Real 26.4 section builder with five synthetic distributions of face references. */
public final class SectionProbe {
    static final int COUNT = 4096;
    static final com.sun.management.ThreadMXBean allocations =
            (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
    static final BakedQuad[] quads = new BakedQuad[COUNT * 2];
    static final QuadInstance[] attributes = new QuadInstance[16];

    static long uv(float u, float v) {
        return (long) Float.floatToRawIntBits(v) << 32 | Float.floatToRawIntBits(u) & 0xffffffffL;
    }

    static void start() {
        for (int k = 0; k < quads.length; k++) {
            int i = k % COUNT;
            Direction dir = Direction.values()[i % 6];
            var material = new BakedQuad.MaterialInfo(null, ChunkSectionLayer.SOLID, null, null, null, -1, dir, i % 16);
            float z = i * (1f / COUNT);
            quads[k] = new BakedQuad(new Vector3f(0, 0, z), new Vector3f(0, 1, z),
                    new Vector3f(1, 1, z), new Vector3f(1, 0, z), uv(.25f,.125f), uv(.25f,.75f),
                    uv(.875f,.75f), uv(.875f,.125f), dir, material);
        }
        for (int k = 0; k < attributes.length; k++) {
            QuadInstance quad = new QuadInstance();
            quad.setColor(0xFF335577 + k);
            for (int j = 0; j < 4; j++) {
                quad.setBrightness(j, (short) (120 + k + j * 16));
                quad.setLightCoords(j, 0xF000F0 - (j << 4));
            }
            attributes[k] = quad;
        }
    }

    static BakedQuad[] batch(int mode) {
        BakedQuad[] work = new BakedQuad[COUNT];
        for (int j = 0; j < COUNT; j++) {
            int i = switch (mode) {
                case 0 -> 0;
                case 1 -> j % 6;
                case 2 -> (j % 17 == 0) ? (j * 337 & 1023) : (j % 6 + (j / 32 % 6) * 6);
                case 3 -> j;
                default -> j % 16 + (j / 16 % 2) * COUNT;
            };
            work[j] = quads[i];
        }
        return work;
    }

    public static void main(String[] args) throws Exception {
        start();
        try (var owner = new ByteBufferBuilder(COUNT * 256)) {
            for (int mode = 0; mode < 5; mode++) {
                BakedQuad[] work = batch(mode);
                long[] times = new long[81], alloc = new long[81];
                for (int trial = -75; trial < times.length; trial++) {
                    long used = allocations.getCurrentThreadAllocatedBytes();
                    long t = System.nanoTime();
                    var out = new SectionBufferBuilder(owner, PrimitiveTopology.QUADS, ChunkSectionLayer.SOLID);
                    for (int j = 0; j < COUNT; j++) {
                        out.addQuad(j & 15, (j >>> 4) & 15, j >>> 8, work[j], attributes[j & 15]);
                    }
                    try (var mesh = out.build()) {
                        long duration = System.nanoTime() - t;
                        used = allocations.getCurrentThreadAllocatedBytes() - used;
                        if (trial >= 0) {
                            times[trial] = duration;
                            alloc[trial] = used;
                        }
                        if (trial == 0) {
                            ByteBuffer buf = mesh.vertexBuffer();
                            byte[] data = new byte[buf.remaining()];
                            buf.duplicate().get(data);
                            Files.write(Path.of("section-" + mode + ".bin"), data);
                        }
                    }
                }
                Arrays.sort(times);
                Arrays.sort(alloc);
                System.out.printf(Locale.ROOT, "mode%d %.2f ns/quad %.2f B/quad%n",
                        mode, (double)times[40] / COUNT, (double)alloc[40] / COUNT);
            }
        }
    }
}
