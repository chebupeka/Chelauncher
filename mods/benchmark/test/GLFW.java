package org.lwjgl.glfw;

/** Tiny OpenGL entry point for exercising the agent without creating a real window. */
public final class GLFW {
    private static int checks;
    private static boolean closed;
    public static void glfwSwapBuffers(long pointer) {}
    public static int glfwGetWindowAttrib(long pointer, int which) {
        if (pointer != 1L || which != 0x00020001) throw new AssertionError("Wrong GLFW query");
        checks++;
        return 1;
    }
    public static void glfwSetWindowShouldClose(long pointer, boolean value) {
        if (pointer != 1L) throw new AssertionError("Wrong window");
        closed = value;
    }
    public static void main(String[] args) throws InterruptedException {
        glfwSwapBuffers(1);
        if (checks != 1) throw new AssertionError("Missing swap hook");
        if (args.length > 0) {
            do {
                Thread.sleep(12);
                glfwSwapBuffers(1);
            } while (!closed);
        }
    }
}
