package dev.chelauncher.vanilla;

import java.io.InputStream;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicReference;

public final class OptimizerTest {
    public enum Face { DOWN, UP, NORTH, SOUTH, WEST, EAST }
    public static final class Loops {
        public int iterate() {
            int value = 0;
            for (Face face : Face.values()) value = value * 7 + face.ordinal();
            return value;
        }
    }
    public static final class Mutable {
        public Face[] expose() { return Face.values(); }
        public void replace() {
            Face[] faces = Face.values();
            for (int i = 0; i < faces.length; i++) faces[i] = null;
        }
    }
    public interface Consumer {
        void receive(float[] colors, int[] lights);
    }
    public static class Sink implements Consumer {
        float[] last;
        int[] light;
        boolean fail;
        public void receive(float[] colors, int[] lights) {
            last = colors;
            light = lights;
            if (fail) throw new IllegalStateException("test");
        }
    }
    public static final class Quads {
        public void send(Consumer to, float a, float b, float c, float d, int i, int j, int k, int l) {
            to.receive(new float[] { a, b, c, d }, new int[] { i, j, k, l });
        }
    }

    private static String internal(Class<?> cls) {
        return cls.getName().replace('.', '/');
    }
    private static byte[] read(Class<?> cls) throws Exception {
        try (InputStream input = cls.getResourceAsStream("/" + internal(cls) + ".class")) {
            return input.readAllBytes();
        }
    }
    private static final class TestLoader extends ClassLoader {
        Class<?> define(byte[] data) {
            return defineClass(null, data, 0, data.length);
        }
    }

    private static void ensure(boolean ok) {
        if (!ok) throw new AssertionError();
    }

    private static void testLoops() throws Exception {
        String[] rule = {"enum", internal(Loops.class), "-", internal(Face.class)};
        byte[] bytes = Patches.apply(read(Loops.class), rule);
        Class<?> type = new TestLoader().define(bytes);
        Object loops = type.getConstructor().newInstance();
        Method method = type.getMethod("iterate");
        int expected = new Loops().iterate();
        for (int i = 0; i < 10; i++) ensure((int) method.invoke(loops) == expected);
        for (byte version : new byte[] {50, 52}) {
            byte[] original = read(Loops.class);
            original[6] = 0;
            original[7] = version;
            Class<?> legacy = new TestLoader().define(Patches.apply(original, rule));
            Object older = legacy.getConstructor().newInstance();
            ensure((int) legacy.getMethod("iterate").invoke(older) == expected);
        }
        ensure(Patches.apply(read(Mutable.class), rule) == null);
        rule[1] = internal(Mutable.class);
        ensure(Patches.apply(read(Mutable.class), rule) == null);
        ensure(!Optimizer.matches("00", bytes));
    }

    private static void testQuads() throws Exception {
        String[] rule = {"quad", internal(Quads.class), "-", "send",
                         internal(Consumer.class), internal(Sink.class)};
        Class<?> type = new TestLoader().define(Patches.apply(read(Quads.class), rule));
        Object emitter = type.getConstructor().newInstance();
        Method method = type.getMethod("send", Consumer.class, float.class, float.class, float.class,
                                       float.class, int.class, int.class, int.class, int.class);
        Sink sink = new Sink();
        Sink other = new Sink() {};
        method.invoke(emitter, sink, 0f, .1f, 1f, -1f, 0, -1, 123, 12345);
        ensure(Arrays.equals(sink.last, new float[] {0, .1f, 1, -1}));
        ensure(Arrays.equals(sink.light, new int[] {0, -1, 123, 12345}));
        float[] first = sink.last;
        method.invoke(emitter, sink, 7f, 8f, 9f, 10f, 1, 2, 3, 4);
        ensure(first == sink.last && first[0] == 7f && sink.light[3] == 4);
        method.invoke(emitter, other, 0f, .1f, 1f, -1f, 0, -1, 123, 12345);
        float[] retained = other.last;
        method.invoke(emitter, other, 7f, 8f, 9f, 10f, 1, 2, 3, 4);
        ensure(retained != other.last && retained[0] == 0f && retained != first);
        sink.fail = true;
        try {
            method.invoke(emitter, sink, -1f, 0f, 1f, 2f, 3, 4, 5, 6);
            throw new AssertionError();
        } catch (java.lang.reflect.InvocationTargetException exc) {
            ensure(exc.getCause() instanceof IllegalStateException);
        }
        sink.fail = false;
        method.invoke(emitter, sink, 7f, 8f, 9f, 10f, 1, 2, 3, 4);
        ensure(first != sink.last && first[0] == -1f);
        QuadScratch scratch = QuadScratch.take(sink, Sink.class);
        QuadScratch recursive = QuadScratch.take(sink, Sink.class);
        ensure(recursive != scratch);
        recursive.release();
        scratch.release();
        AtomicReference<QuadScratch> second = new AtomicReference<>();
        Thread thread = new Thread(() -> second.set(QuadScratch.take(sink, Sink.class)));
        thread.start();
        thread.join();
        ensure(second.get() != null && second.get() != scratch);
    }

    private static void testSectionIndex() {
        ArrayList<Object> faces = new ArrayList<>();
        Object face = new String("quad");
        Object equal = new String("quad");
        faces.add(face);
        ensure(SectionIndex.find(null, faces, face) == -1);
        int[] slots = SectionIndex.remember(0, null, face, faces);
        ensure(SectionIndex.find(slots, faces, face) == 0);
        // Same value, different identity. The real map decides whether it matches.
        ensure(SectionIndex.find(slots, faces, equal) == -1);
        ensure(SectionIndex.remember(0, null, equal, faces) == null);
        ensure(SectionIndex.find(SectionIndex.remember(0, slots, equal, faces), faces, equal) == -1);
        ensure(SectionIndex.find(slots, faces, face) == 0);
        faces.clear();
        ensure(SectionIndex.find(slots, faces, face) == -1);
        for (int i = 0; i < 128; i++) {
            Object key = new Object();
            faces.add(key);
            slots = SectionIndex.remember(i, slots, key, faces);
            ensure(SectionIndex.find(slots, faces, key) == i);
            for (int j = 0; j < i; j++) {
                int found = SectionIndex.find(slots, faces, faces.get(j));
                ensure(found == -1 || found == j);
            }
        }
    }

    private static void testFrames() {
        for (int i = 0; i < 1000; i++) Frames.sample(10_000_000L * i, 1, false);
        ensure(Frames.report() == null);
        for (int i = 0; i < 500; i++) Frames.sample(10_000_000_000L + i * 10_000_000L, 1, true);
        ensure(Frames.report() == null);
        for (int i = 0; i < 700; i++) Frames.sample(30_000_000_000L + i * 10_000_000L, 2, true);
        String report = Frames.report();
        ensure(report.contains("\"averageFps\":100.0") && report.contains("\"p99Ms\":10.0"));
        Frames.sample(37_090_000_000L, 2, true);
        ensure(Frames.report().contains("\"over50Ms\":1,\"over100Ms\":1"));
        Frames.sample(40_000_000_000L, 2, false);
        Frames.sample(60_000_000_000L, 2, true);
        ensure(Frames.report().contains("\"over50Ms\":1,\"over100Ms\":1"));
    }

    public static void main(String[] args) throws Exception {
        testLoops();
        testQuads();
        testSectionIndex();
        testFrames();
        System.out.println("Passed loop, buffer, section index, recursion, exception, thread and frame timing tests");
    }
}
