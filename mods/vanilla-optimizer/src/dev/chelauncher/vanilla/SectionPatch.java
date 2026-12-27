package dev.chelauncher.vanilla;

import org.objectweb.asm.tree.*;

import static org.objectweb.asm.Opcodes.*;

/** A direct-mapped hint for the append-only per-section list in vanilla 26.4. */
final class SectionPatch {
    private static final String INDEX = "dev/chelauncher/vanilla/SectionIndex";
    private static final String FIELD = "chelauncher$faceIndices";
    private static final String LIST = "Ljava/util/ArrayList;";

    private SectionPatch() {}

    static boolean patch(ClassNode owner, MethodNode method) {
        if (!owner.name.equals("com/mojang/blaze3d/vertex/SectionBufferBuilder")
                || !method.desc.equals("(Lnet/minecraft/client/resources/model/geometry/BakedQuad;)I")
                || method.access != ACC_PRIVATE || !method.tryCatchBlocks.isEmpty()) return false;
        int returns = 0, insertions = 0;
        AbstractInsnNode hit = null;
        for (AbstractInsnNode n : method.instructions) {
            if (n.getOpcode() == IRETURN) {
                if (!(n.getPrevious() instanceof VarInsnNode) || n.getPrevious().getOpcode() != ILOAD
                        || ((VarInsnNode) n.getPrevious()).var != (returns == 0 ? 3 : 2)) return false;
                if (returns++ == 0) hit = n;
            }
            if (n instanceof MethodInsnNode) {
                MethodInsnNode fn = (MethodInsnNode) n;
                if (fn.name.equals("putIfAbsent") && fn.desc.equals("(Ljava/lang/Object;I)I")
                        && fn.owner.equals("it/unimi/dsi/fastutil/objects/Object2IntMap")) insertions++;
            }
        }
        if (returns != 2 || insertions != 1 || hit == null) return false;
        boolean list = false;
        for (FieldNode field : owner.fields) {
            if (field.name.equals(FIELD)) return false;
            if (field.name.equals("bakedQuads") && LIST.equals(field.desc)
                    && field.access == (ACC_PRIVATE | ACC_FINAL)) list = true;
        }
        if (!list) return false;

        owner.fields.add(new FieldNode(ACC_PRIVATE | ACC_SYNTHETIC, FIELD, "[I", null, null));
        // Only a successful lookup in the original map seeds a slot. The
        // insertion path for unique geometry requires no additional arrays.
        InsnList record = new InsnList();
        record.add(new InsnNode(DUP));
        record.add(new VarInsnNode(ALOAD, 0));
        record.add(new InsnNode(SWAP));
        record.add(loadIndex(owner));
        record.add(new VarInsnNode(ALOAD, 1));
        record.add(new VarInsnNode(ALOAD, 0));
        record.add(new FieldInsnNode(GETFIELD, owner.name, "bakedQuads", LIST));
        record.add(new MethodInsnNode(INVOKESTATIC, INDEX, "remember", "(I[ILjava/lang/Object;" + LIST + ")[I", false));
        record.add(new FieldInsnNode(PUTFIELD, owner.name, FIELD, "[I"));
        method.instructions.insertBefore(hit, record);

        // A miss consumes its sentinel and enters the original method with
        // unchanged locals and an empty operand stack.
        LabelNode miss = new LabelNode();
        InsnList check = loadIndex(owner);
        check.add(new VarInsnNode(ALOAD, 0));
        check.add(new FieldInsnNode(GETFIELD, owner.name, "bakedQuads", LIST));
        check.add(new VarInsnNode(ALOAD, 1));
        check.add(new MethodInsnNode(INVOKESTATIC, INDEX, "find", "([I" + LIST + "Ljava/lang/Object;)I", false));
        check.add(new InsnNode(DUP));
        check.add(new JumpInsnNode(IFLT, miss));
        check.add(new InsnNode(IRETURN));
        check.add(miss);
        check.add(new FrameNode(F_SAME1, 0, null, 1, new Object[] { INTEGER }));
        check.add(new InsnNode(POP));
        method.instructions.insert(check);
        return true;
    }

    private static InsnList loadIndex(ClassNode owner) {
        InsnList code = new InsnList();
        code.add(new VarInsnNode(ALOAD, 0));
        code.add(new FieldInsnNode(GETFIELD, owner.name, FIELD, "[I"));
        return code;
    }
}
