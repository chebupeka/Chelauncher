package dev.chelauncher.lab;

import dev.chelaunch.asm.ClassWriter;
import dev.chelaunch.asm.MethodVisitor;
import dev.chelaunch.asm.Type;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.Random;

import static dev.chelaunch.asm.Opcodes.*;

/**
 * Exercise the actual default VertexConsumer method with a generated recording
 * sink. Compare all emitted primitive arguments, including raw floating bits.
 * No game window, world, player data or network access.
 */
public final class VertexParity extends ClassLoader {
    private static final ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    private static final DataOutputStream output = new DataOutputStream(bytes);
    private static final int COUNT = 1024;

    public static void record(int value) throws Exception {
        output.writeInt(value);
    }

    private static void writeInt(MethodVisitor sink) {
        sink.visitMethodInsn(INVOKESTATIC, Type.getInternalName(VertexParity.class), "record", "(I)V", false);
    }

    private Object recordingConsumer(Class<?> consumer) throws Exception {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_MAXS);
        writer.visit(V1_8, ACC_PUBLIC | ACC_FINAL, "RecordingConsumer", null, "java/lang/Object",
                new String[]{Type.getInternalName(consumer)});
        MethodVisitor init = writer.visitMethod(ACC_PUBLIC, "<init>", "()V", null, null);
        init.visitCode();
        init.visitVarInsn(ALOAD, 0);
        init.visitMethodInsn(INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false);
        init.visitInsn(RETURN);
        init.visitMaxs(0, 0);
        init.visitEnd();
        for (Method method : consumer.getMethods()) {
            if (Modifier.isStatic(method.getModifiers())) continue;
            Class<?> result = method.getReturnType();
            if (result != void.class && result != consumer) continue;
            if (!Arrays.stream(method.getParameterTypes()).allMatch(type -> type == float.class || type == int.class)) {
                continue;
            }
            String signature = Type.getMethodDescriptor(method);
            MethodVisitor sink = writer.visitMethod(ACC_PUBLIC, method.getName(), signature, null, null);
            sink.visitCode();
            sink.visitLdcInsn((method.getName() + signature).hashCode());
            writeInt(sink);
            int slot = 1;
            for (Class<?> type : method.getParameterTypes()) {
                sink.visitVarInsn(type == float.class ? FLOAD : ILOAD, slot++);
                if (type == float.class) {
                    sink.visitMethodInsn(INVOKESTATIC, "java/lang/Float", "floatToRawIntBits", "(F)I", false);
                }
                writeInt(sink);
            }
            if (result != void.class) sink.visitVarInsn(ALOAD, 0);
            sink.visitInsn(result == void.class ? RETURN : ARETURN);
            sink.visitMaxs(0, 0);
            sink.visitEnd();
        }
        writer.visitEnd();
        byte[] code = writer.toByteArray();
        return defineClass(null, code, 0, code.length).getConstructor().newInstance();
    }

    private static Method method(Class<?> consumer, String name) {
        for (Method method : consumer.getDeclaredMethods()) {
            if (method.isDefault() && method.getName().equals(name)
                    && Arrays.asList(method.getParameterTypes()).contains(float[].class)
                    && Arrays.asList(method.getParameterTypes()).contains(int[].class)) return method;
        }
        throw new AssertionError("Bulk vertex method not found");
    }

    private static Object pose(Class<?> poseType) throws Exception {
        String outer = poseType.getName().split("\\$")[0];
        Class<?> stackType = Class.forName(outer);
        Object stack = stackType.getConstructor().newInstance();
        for (Method fn : stackType.getDeclaredMethods()) {
            if (Modifier.isPublic(fn.getModifiers()) && !Modifier.isStatic(fn.getModifiers())
                    && Arrays.equals(fn.getParameterTypes(), new Class<?>[]{double.class, double.class, double.class})) {
                fn.invoke(stack, -0.75, 4.875, 0.125);
                break;
            }
        }
        for (Method fn : stackType.getDeclaredMethods()) {
            if (fn.getReturnType() == poseType && fn.getParameterCount() == 0) return fn.invoke(stack);
        }
        throw new AssertionError("No current pose");
    }

    private static Object quad(Constructor<?> make, int i, Random rng) throws Exception {
        int[] data = new int[32];
        for (int v = 0; v < 4; v++) {
            int p = 8 * v;
            for (int j = 0; j < 3; j++) data[p + j] = Float.floatToRawIntBits(rng.nextFloat() * 32 - 16);
            data[p + 3] = i < 256 ? (i * 0x01010101) : rng.nextInt();
            data[p + 4] = Float.floatToRawIntBits(rng.nextFloat());
            data[p + 5] = Float.floatToRawIntBits(rng.nextFloat());
            data[p + 6] = rng.nextInt();
            data[p + 7] = rng.nextInt();
        }
        Class<?>[] params = make.getParameterTypes();
        Object[] args = new Object[params.length];
        args[0] = data;
        args[1] = -1;
        Object[] faces = params[2].getEnumConstants();
        args[2] = faces[i % faces.length];
        for (int j = 4; j < params.length; j++) {
            if (params[j] == boolean.class) args[j] = (i & 1) == 1;
            if (params[j] == int.class) args[j] = i & 15;
        }
        return make.newInstance(args);
    }

    public static void main(String[] args) throws Exception {
        Class<?> type = Class.forName(args[0]);
        Object sink = new VertexParity().recordingConsumer(type);
        Method emit = method(type, args[1]);
        Class<?>[] params = emit.getParameterTypes();
        Object[] input = new Object[params.length];
        input[0] = pose(params[0]);
        Constructor<?> make = Arrays.stream(params[1].getConstructors())
                .filter(c -> c.getParameterCount() >= 4 && c.getParameterTypes()[0] == int[].class)
                .findFirst().orElseThrow(AssertionError::new);
        Random rng = new Random(0x43a71aL);
        for (int i = 0; i < COUNT; i++) {
            input[1] = quad(make, i, rng);
            for (int j = 2; j < params.length; j++) {
                if (params[j] == float[].class) input[j] = new float[]{0f, .5f, 1f, rng.nextFloat()};
                else if (params[j] == int[].class) input[j] = new int[]{0, 0xF000F0, rng.nextInt(), rng.nextInt()};
                else if (params[j] == float.class) input[j] = rng.nextFloat();
                else if (params[j] == int.class) input[j] = rng.nextInt();
                else if (params[j] == boolean.class) input[j] = (i & 2) != 0;
                else throw new AssertionError(params[j]);
            }
            int start = bytes.size();
            emit.invoke(sink, input);
            if (bytes.size() - start < 4 * 24) throw new AssertionError("Missing vertex data");
        }
        Files.write(Paths.get("recorded.bin"), bytes.toByteArray());
        System.out.println(COUNT + " quads, " + bytes.size() + " bytes");
    }
}
