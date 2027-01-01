package org.lwjgl.glfw;
public final class GLFW {
    public static void glfwSwapBuffers(long pointer){if(pointer==0)throw new AssertionError();}
    public static int glfwGetWindowAttrib(long pointer,int key){
        return key==0x00020001?1:0;
    }
}
