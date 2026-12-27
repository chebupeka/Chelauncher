package dev.chelauncher.vanilla;

/**
 * Two four-element arrays consumed synchronously by the vanilla BufferBuilder.
 * A checkout removes the pair until the call returns. Recursion gets a different
 * pair, an exception discards it, and other vertex consumers always get new arrays.
 */
public final class QuadScratch {
    private static final class Slot { QuadScratch spare; }
    private static final ThreadLocal<Slot> LOCAL = ThreadLocal.withInitial(Slot::new);
    private final Slot owner;
    public final float[] brightness = new float[4];
    public final int[] light = new int[4];

    private QuadScratch(Slot owner) {
        this.owner = owner;
    }

    public static QuadScratch take(Object consumer, Class<?> bufferBuilder) {
        if (consumer == null || consumer.getClass() != bufferBuilder) return new QuadScratch(null);
        Slot slot = LOCAL.get();
        QuadScratch scratch = slot.spare;
        slot.spare = null;
        return scratch != null ? scratch : new QuadScratch(slot);
    }

    public void release() {
        if (owner != null) owner.spare = this;
    }
}
