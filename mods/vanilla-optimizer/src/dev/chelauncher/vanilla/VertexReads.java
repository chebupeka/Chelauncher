package dev.chelauncher.vanilla;

import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;

import org.objectweb.asm.tree.*;

import static org.objectweb.asm.Opcodes.*;

/**
 * Remove the per-vertex round trip from an int array through two NIO views.
 * Match the complete source layout and every use of both views before editing.
 * Leave the original math, lighting, transforms, stack scope and writer intact.
 */
final class VertexReads {
    private static final String STACK = "org/lwjgl/system/MemoryStack";
    private static final String BYTES = "java/nio/ByteBuffer";
    private static final String INTS = "java/nio/IntBuffer";
    private static final int[] OFFSETS = {0, 4, 8, 12, 13, 14, 16, 20};

    private VertexReads() {}

    static boolean patch(MethodNode method) {
        if (ByteOrder.nativeOrder() != ByteOrder.LITTLE_ENDIAN || !method.desc.contains("[F")
                || !method.desc.contains("[I") || (method.access & ACC_STATIC) != 0) return false;
        MethodInsnNode malloc = null, view = null, clear = null, put = null;
        List<MethodInsnNode> reads = new ArrayList<>();
        for (AbstractInsnNode n : method.instructions) {
            if (!(n instanceof MethodInsnNode)) continue;
            MethodInsnNode call = (MethodInsnNode) n;
            if (call.owner.equals(STACK) && call.name.equals("malloc")) {
                if (malloc != null || !call.desc.equals("(I)Ljava/nio/ByteBuffer;")) return false;
                malloc = call;
            } else if (call.owner.equals(BYTES)) {
                if (call.name.equals("asIntBuffer") && view == null) view = call;
                else if (call.name.equals("get") || call.name.equals("getFloat")) reads.add(call);
                else return false;
            } else if (call.owner.equals(INTS)) {
                if (call.name.equals("clear") && clear == null) clear = call;
                else if (call.name.equals("put") && call.desc.equals("([III)Ljava/nio/IntBuffer;")
                        && put == null) put = call;
                else return false;
            }
        }
        if (malloc == null || view == null || clear == null || put == null
                || reads.size() != OFFSETS.length || !op(malloc.getNext(), ASTORE)
                || !op(view.getNext(), ASTORE) || !op(clear.getNext(), POP) || !op(put.getNext(), POP)) {
            return false;
        }
        int bytes = slot(malloc.getNext()), ints = slot(view.getNext());
        if (!load(view.getPrevious(), bytes) || !load(clear.getPrevious(), ints)) return false;
        // put(source, vertex * 8, 8)
        AbstractInsnNode[] copy = new AbstractInsnNode[6];
        AbstractInsnNode cursor = put;
        for (int i = 5; i >= 0; i--) {
            cursor = cursor.getPrevious();
            if (cursor == null) return false;
            copy[i] = cursor;
        }
        if (!load(copy[0], ints) || !op(copy[1], ALOAD) || !op(copy[2], ILOAD)
                || constant(copy[3]) != 8 || !op(copy[4], IMUL) || constant(copy[5]) != 8) return false;
        int source = slot(copy[1]), index = slot(copy[2]);
        for (int i = 0; i < reads.size(); i++) {
            MethodInsnNode read = reads.get(i);
            boolean color = OFFSETS[i] / 4 == 3;
            AbstractInsnNode offset = read.getPrevious();
            if (constant(offset) != OFFSETS[i] || !load(offset.getPrevious(), bytes)
                    || !read.desc.equals(color ? "(I)B" : "(I)F")
                    || method.instructions.indexOf(read) <= method.instructions.indexOf(put)) return false;
        }
        // The compiler reuses the slots for Throwable in the cleanup handlers.
        // Check the whole resource scope, up to its original protected-region end.
        InsnList code = method.instructions;
        LabelNode end = null;
        for (TryCatchBlockNode block : method.tryCatchBlocks) {
            if ("java/lang/Throwable".equals(block.type) && code.indexOf(block.start) <= code.indexOf(malloc)
                    && code.indexOf(block.end) > code.indexOf(reads.get(reads.size() - 1))
                    && code.indexOf(block.end) <= code.indexOf(block.handler)) {
                if (end != null) return false;
                end = block.end;
            }
        }
        if (end == null) return false;
        int byteReads = 0, intReads = 0;
        for (AbstractInsnNode n = malloc; n != end; n = n.getNext()) {
            if (load(n, bytes)) byteReads++;
            if (load(n, ints)) intReads++;
            if (op(n, ASTORE) && ((slot(n) == bytes && n != malloc.getNext())
                    || (slot(n) == ints && n != view.getNext()))) return false;
        }
        if (byteReads != reads.size() + 1 || intReads != 2) return false;

        // Preserve the initialization of the vertex format. Null is assignable
        // to the original verification types at the loop's stack-map frames.
        code.insertBefore(malloc, new InsnNode(POP2));
        code.set(malloc, new InsnNode(ACONST_NULL));
        code.insertBefore(view, new InsnNode(POP));
        code.set(view, new InsnNode(ACONST_NULL));
        code.remove(clear.getPrevious());
        code.remove(clear.getNext());
        code.remove(clear);
        for (AbstractInsnNode n : copy) code.remove(n);
        code.remove(put.getNext());
        code.remove(put);

        for (int i = 0; i < reads.size(); i++) {
            MethodInsnNode read = reads.get(i);
            int offset = OFFSETS[i];
            InsnList direct = new InsnList();
            direct.add(new VarInsnNode(ALOAD, source));
            direct.add(new VarInsnNode(ILOAD, index));
            direct.add(new InsnNode(ICONST_3));
            direct.add(new InsnNode(ISHL));
            direct.add(new IntInsnNode(BIPUSH, offset / 4));
            direct.add(new InsnNode(IADD));
            direct.add(new InsnNode(IALOAD));
            if (offset / 4 == 3) {
                direct.add(new IntInsnNode(BIPUSH, (offset % 4) * 8));
                direct.add(new InsnNode(IUSHR));
                direct.add(new InsnNode(I2B));
            } else {
                direct.add(new MethodInsnNode(INVOKESTATIC, "java/lang/Float",
                        "intBitsToFloat", "(I)F", false));
            }
            code.remove(read.getPrevious().getPrevious());
            code.remove(read.getPrevious());
            code.insertBefore(read, direct);
            code.remove(read);
        }
        return true;
    }

    private static int constant(AbstractInsnNode n) {
        if (op(n, BIPUSH)) return ((IntInsnNode) n).operand;
        if (n != null && n.getOpcode() >= ICONST_0 && n.getOpcode() <= ICONST_5)
            return n.getOpcode() - ICONST_0;
        return -1;
    }

    private static int slot(AbstractInsnNode n) {
        return ((VarInsnNode) n).var;
    }

    private static boolean op(AbstractInsnNode n, int opcode) {
        return n != null && n.getOpcode() == opcode;
    }

    private static boolean load(AbstractInsnNode n, int index) {
        return op(n, ALOAD) && slot(n) == index;
    }
}
