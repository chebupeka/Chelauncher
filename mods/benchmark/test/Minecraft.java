package net.minecraft.client;

/** Named frame method, level state, focus accessor and polite exit used by modern clients. */
public final class Minecraft {
    Object level = new Object();
    boolean pause;
    int count;
    boolean closed;
    public boolean isWindowActive() { count++; return true; }
    public void runTick(boolean b) {}
    public void stop() { closed = true; }

    public static void main(String[] args) throws InterruptedException {
        Minecraft client = new Minecraft();
        client.runTick(true);
        if (client.count != 1) throw new AssertionError("Missing game hook");
        if (args.length > 0) {
            do {
                Thread.sleep(12);
                client.runTick(true);
            } while (!client.closed);
        }
    }
}
