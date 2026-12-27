package dev.chelauncher.bench;

import dev.chelaunch.asm.*;
import dev.chelaunch.asm.tree.*;
import java.lang.instrument.*;
import java.security.ProtectionDomain;

/** Installed only in a benchmark JVM. No graphics, networking or game state changes. */
public final class BenchAgent implements ClassFileTransformer, Opcodes {
    private static final String CLOCK = "dev/chelauncher/bench/Meter";
    private static final String GAME = "net/minecraft/client/Minecraft";
    private static final String GLFW = "org/lwjgl/glfw/GLFW";
    private final boolean modern;

    private BenchAgent(boolean modern) { this.modern = modern; }
    public static void premain(String version, Instrumentation api) {
        api.addTransformer(new BenchAgent("modern".equals(version)));
    }

    @Override public byte[] transform(ClassLoader loader, String name, Class<?> cls, ProtectionDomain domain, byte[] bytes) {
        if (!(modern ? GAME : GLFW).equals(name)) return null;
        try {
            ClassNode type = new ClassNode();
            new ClassReader(bytes).accept(type, 0);
            boolean measured = modern ? client(type) : swap(type);
            if (!measured) return null;
            ClassWriter out = new ClassWriter(ClassWriter.COMPUTE_MAXS);
            type.accept(out);
            return out.toByteArray();
        } catch (RuntimeException e) {
            System.err.println("[Chelauncher] Unsupported benchmark target: " + e);
            return null;
        }
    }

    private static boolean swap(ClassNode type) {
        for (MethodNode m : type.methods) {
            if (!"glfwSwapBuffers".equals(m.name) || !"(J)V".equals(m.desc) || (m.access & ACC_STATIC)==0 || (m.access&ACC_NATIVE)!=0) continue;
            InsnList ins = new InsnList();
            ins.add(new VarInsnNode(LLOAD,0));
            ins.add(new LdcInsnNode(Type.getObjectType(GLFW)));
            ins.add(new VarInsnNode(LLOAD,0));
            ins.add(new LdcInsnNode(0x00020001)); // GLFW_FOCUSED
            ins.add(new MethodInsnNode(INVOKESTATIC,GLFW,"glfwGetWindowAttrib","(JI)I",false));
            ins.add(new MethodInsnNode(INVOKESTATIC,CLOCK,"swap","(JLjava/lang/Class;I)V",false));
            m.instructions.insert(ins);
            return true;
        }
        return false;
    }

    private static boolean client(ClassNode type) {
        MethodNode frame = null;
        FieldNode world = null, pause = null, focus = null;
        boolean accessor=false;
        for (FieldNode field : type.fields) {
            if ((field.access & ACC_STATIC)!=0) continue;
            if ("level".equals(field.name) && field.desc.startsWith("L")) world=field;
            if ("pause".equals(field.name) && "Z".equals(field.desc)) pause=field;
            if ("windowActive".equals(field.name) && "Z".equals(field.desc)) focus=field;
        }
        for (MethodNode m : type.methods) {
            if ((m.access & ACC_STATIC)!=0) continue;
            if ("isWindowActive".equals(m.name) && "()Z".equals(m.desc)) accessor=true;
            if ("(Z)V".equals(m.desc) && ("runTick".equals(m.name) || frame==null && "renderFrame".equals(m.name))) frame=m;
        }
        if (world==null || pause==null || (focus==null && !accessor) || frame==null) return false;
        InsnList code=new InsnList();
        code.add(new VarInsnNode(ALOAD,0));
        for(FieldNode field:new FieldNode[]{world,pause,focus}){
            code.add(new VarInsnNode(ALOAD,0));
            if(field==null) code.add(new MethodInsnNode(INVOKEVIRTUAL,GAME,"isWindowActive","()Z",false));
            else code.add(new FieldInsnNode(GETFIELD,GAME,field.name,field.desc));
        }
        code.add(new MethodInsnNode(INVOKESTATIC,CLOCK,"game","(Ljava/lang/Object;Ljava/lang/Object;ZZ)V",false));
        frame.instructions.insert(code);
        return true;
    }
}
