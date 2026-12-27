package dev.chelauncher.vanilla;

import java.util.ArrayList;

/** Only returns an index if the same face is already at that exact position. */
public final class SectionIndex {
    static final int SIZE = 32;

    private SectionIndex() {}

    public static int find(int[] slots, ArrayList<?> faces, Object key) {
        if (slots == null) return -1;
        int position = slots[System.identityHashCode(key) & (SIZE - 1)] - 1;
        return position >= 0 && position < faces.size() && faces.get(position) == key ? position : -1;
    }

    public static int[] remember(int position, int[] slots, Object key, ArrayList<?> faces) {
        // Equal but distinct face records still belong to the original map.
        // They cannot hit an identity lookup and must not evict useful entries.
        if (position < 0 || position >= faces.size() || faces.get(position) != key) return slots;
        if (slots == null) slots = new int[SIZE];
        slots[System.identityHashCode(key) & (SIZE - 1)] = position + 1;
        return slots;
    }
}
