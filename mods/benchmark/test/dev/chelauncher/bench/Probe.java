package dev.chelauncher.bench;

import java.nio.file.Path;
import java.util.zip.ZipFile;
import dev.chelaunch.asm.ClassReader;
import dev.chelaunch.asm.tree.*;

/** Check instrumentation against local client libraries without loading any game code. */
public final class Probe {
    public static void main(String[] args) throws Exception {
        var ctor = BenchAgent.class.getDeclaredConstructor(boolean.class);
        ctor.setAccessible(true);
        for (String file : args) {
            try (var zip = new ZipFile(file)) {
                boolean modern = zip.getEntry("net/minecraft/client/Minecraft.class") != null;
                String name = modern ? "net/minecraft/client/Minecraft" : "org/lwjgl/glfw/GLFW";
                byte[] original;
                try (var input = zip.getInputStream(zip.getEntry(name + ".class"))) {
                    original = input.readAllBytes();
                }
                var bytes = ctor.newInstance(modern).transform(null, name, null, null, original);
                if (bytes == null) throw new AssertionError("Missing hook in " + file);
                var node = new ClassNode();
                new ClassReader(bytes).accept(node, 0);
                boolean hasExit = node.methods.stream().anyMatch(method ->
                    (method.access & dev.chelaunch.asm.Opcodes.ACC_PUBLIC) != 0 &&
                    method.name.equals(modern ? "stop" : "glfwSetWindowShouldClose") &&
                    method.desc.equals(modern ? "()V" : "(JZ)V"));
                if (!hasExit) throw new AssertionError("No compatible exit method in " + file);
                int calls = 0;
                for (var method : node.methods) {
                    for (var instruction : method.instructions) {
                        if (instruction instanceof MethodInsnNode call &&
                            call.owner.equals("dev/chelauncher/bench/Meter") &&
                            call.name.equals(modern ? "game" : "swap")) {
                            System.out.println(Path.of(file).getFileName() + " -> " + method.name + method.desc);
                            calls++;
                        }
                    }
                }
                if (calls != 1) throw new AssertionError("Unexpected hook count: " + calls);
            }
        }
    }
}