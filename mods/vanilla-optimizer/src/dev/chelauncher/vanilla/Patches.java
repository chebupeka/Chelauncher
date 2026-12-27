package dev.chelauncher.vanilla;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.ConstantDynamic;
import org.objectweb.asm.Handle;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.*;

import static org.objectweb.asm.Opcodes.*;

/** All changes are stack-neutral at the original frame boundaries. */
final class Patches {
    private static final String SCRATCH = "dev/chelauncher/vanilla/QuadScratch";
    private static final Handle INVOKE = new Handle(H_INVOKESTATIC,
            "java/lang/invoke/ConstantBootstraps", "invoke",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/Class;"
                    + "Ljava/lang/invoke/MethodHandle;[Ljava/lang/Object;)Ljava/lang/Object;", false);

    private static final Handle LEGACY_VALUES = new Handle(H_INVOKESTATIC,
            "dev/chelauncher/vanilla/EnumLoop", "bootstrap",
            "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;"
                    + "Ljava/lang/invoke/MethodHandle;)Ljava/lang/invoke/CallSite;", false);

    private Patches() {}

    static byte[] apply(byte[] input, String[] rule) {
        ClassReader reader = new ClassReader(input);
        ClassNode owner = new ClassNode();
        reader.accept(owner, 0);
        if (!owner.name.equals(rule[1])) return null;
        int changes = 0, direct = 0;
        for (MethodNode method : owner.methods) {
            switch (rule[0]) {
                case "enum":
                    if (owner.version >= V1_6 && !method.name.startsWith("<")) changes += loops(method, rule, owner.version);
                    break;
                case "vertex":
                case "quad":
                    if (method.name.equals(rule[3])) {
                        if (quad(owner, method, rule[4], rule[5])) changes++;
                        else if (rule[0].equals("vertex") && owner.name.equals(rule[4])
                                && VertexReads.patch(method)) direct++;
                    }
                    break;
                case "loop":
                    for (int i = 3; i < rule.length; i++) {
                        if (method.name.equals(rule[i]) && QuadLoop.patch(method)) changes++;
                    }
                    break;
                case "section":
                    if (method.name.equals(rule[3]) && SectionPatch.patch(owner, method)) changes++;
                    break;
                case "frames":
                    String descriptor = rule.length == 8 && "legacy".equals(rule[7]) ? "()V" : "(Z)V";
                    if (method.name.equals(rule[3]) && method.desc.equals(descriptor)
                            && frame(owner, method, rule)) changes++;
                    break;
                default:
                    return null;
            }
        }
        if (rule[0].equals("vertex") && direct != 1) return null;
        if (changes == 0) return null;
        if ("loop".equals(rule[0])) {
            if (changes != rule.length - 3) return null;
        } else if (!"enum".equals(rule[0]) && changes != 1) return null;
        ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
        owner.accept(writer);
        return writer.toByteArray();
    }

    // Only cache an array used for its length or a read-only enhanced for-loop.
    // Leave the enum and calls that can expose or alter the array untouched.
    private static int loops(MethodNode method, String[] rule, int version) {
        int changed = 0;
        for (AbstractInsnNode node : method.instructions.toArray()) {
            if (node.getOpcode() != INVOKESTATIC) continue;
            MethodInsnNode call = (MethodInsnNode) node;
            if (!call.name.equals("values") || !call.desc.equals("()[L" + call.owner + ";")) continue;
            boolean allowed = false;
            for (int i = 3; i < rule.length; i++) allowed |= call.owner.equals(rule[i]);
            if (!allowed || !(opcode(nextInstruction(call), ARRAYLENGTH) || readOnlyLoop(method, call))) continue;
            // A dynamic constant initializes on first use, in the original loader.
            // Resolution is shared and safely published by the VM itself.
            Handle factory = new Handle(H_INVOKESTATIC, call.owner, call.name, call.desc, false);
            if (version >= V11) {
                ConstantDynamic array = new ConstantDynamic("chelauncherValues", call.desc.substring(2), INVOKE, factory);
                method.instructions.set(call, new LdcInsnNode(array));
            } else if (version >= V1_7) {
                method.instructions.set(call, new InvokeDynamicInsnNode(
                        "chelauncherValues", call.desc, LEGACY_VALUES, factory));
            } else {
                // Older clients use class version 50, which has no invokedynamic.
                InsnList cached = new InsnList();
                cached.add(new LdcInsnNode(Type.getObjectType(call.owner)));
                cached.add(new MethodInsnNode(INVOKESTATIC, "dev/chelauncher/vanilla/EnumLoop",
                        "legacy", "(Ljava/lang/Class;)Ljava/lang/Object;", false));
                cached.add(new TypeInsnNode(CHECKCAST, call.desc.substring(2)));
                method.instructions.insertBefore(call, cached);
                method.instructions.remove(call);
            }
            changed++;
        }
        return changed;
    }

    private static AbstractInsnNode nextInstruction(AbstractInsnNode node) {
        AbstractInsnNode next = node.getNext();
        // javac can separate adjacent operations with labels and line numbers.
        // Do not skip stack-map frames, which can indicate a separate code path.
        while (next instanceof LineNumberNode || next instanceof LabelNode) next = next.getNext();
        return next;
    }

    private static boolean readOnlyLoop(MethodNode method, MethodInsnNode call) {
        AbstractInsnNode store = nextInstruction(call);
        if (store == null || store.getOpcode() != ASTORE) return false;
        int local = ((VarInsnNode) store).var;
        AbstractInsnNode load = nextInstruction(store);
        if (!var(load, ALOAD, local) || !opcode(nextInstruction(load), ARRAYLENGTH)) return false;
        boolean indexed = false;
        // Reject even potential aliases, array stores, return, method arguments,
        // dup and slot reuse with different instructions. Require adjacent reads.
        for (AbstractInsnNode node : method.instructions) {
            if (!var(node, ALOAD, local)) continue;
            AbstractInsnNode access = nextInstruction(node);
            if (opcode(access, ARRAYLENGTH)) continue;
            if (!opcode(access, ILOAD) || !opcode(nextInstruction(access), AALOAD)) return false;
            indexed = true;
        }
        return indexed;
    }

    // The consumer receives a completely initialized pair and returns before
    // the pair can be used again. The original lighting and vertex code stays.
    private static boolean quad(ClassNode owner, MethodNode method, String consumer, String builder) {
        if ((method.access & ACC_STATIC) != 0 || !method.desc.endsWith(")V")
                || method.desc.contains("[") || !method.tryCatchBlocks.isEmpty()) return false;
        int writer = owner.name.equals(consumer) ? 0 : -1;
        int slot = 1;
        for (Type type : Type.getArgumentTypes(method.desc)) {
            if (type.getDescriptor().equals("L" + consumer + ";")) writer = slot;
            slot += type.getSize();
        }
        if (writer < 0) return false;
        IntInsnNode colors = null, lights = null;
        MethodInsnNode submit = null;
        for (AbstractInsnNode node : method.instructions) {
            if (opcode(node, NEWARRAY)) {
                if (!opcode(node.getPrevious(), ICONST_4)) return false;
                IntInsnNode create = (IntInsnNode) node;
                if (create.operand == T_FLOAT && colors == null && lights == null) colors = create;
                else if (create.operand == T_INT && colors != null && lights == null) lights = create;
                else return false;
            }
            if (opcode(node, INVOKEINTERFACE)) {
                MethodInsnNode call = (MethodInsnNode) node;
                if (call.owner.equals(consumer) && call.desc.contains("[F") && call.desc.contains("[I")
                        && call.desc.endsWith(")V")) {
                    if (submit != null || lights == null) return false;
                    submit = call;
                }
            }
        }
        if (submit == null || !filled(colors, FASTORE) || !filled(lights, IASTORE)) return false;
        for (AbstractInsnNode n = colors; n != submit; n = n.getNext()) {
            int op = n.getOpcode();
            if (n instanceof FrameNode || n instanceof JumpInsnNode || n instanceof MethodInsnNode
                    || n instanceof LabelNode || op == ASTORE || op == PUTFIELD || op == PUTSTATIC
                    || op == AASTORE || op == INVOKEDYNAMIC || op == TABLESWITCH || op == LOOKUPSWITCH) {
                return false;
            }
        }
        int scratch = method.maxLocals++;
        InsnList first = new InsnList();
        first.add(new VarInsnNode(ALOAD, writer));
        first.add(new LdcInsnNode(Type.getObjectType(builder)));
        first.add(new MethodInsnNode(INVOKESTATIC, SCRATCH, "take",
                "(Ljava/lang/Object;Ljava/lang/Class;)L" + SCRATCH + ";", false));
        first.add(new InsnNode(DUP));
        first.add(new VarInsnNode(ASTORE, scratch));
        first.add(new FieldInsnNode(GETFIELD, SCRATCH, "brightness", "[F"));
        replaceArray(method.instructions, colors, first);
        InsnList second = new InsnList();
        second.add(new VarInsnNode(ALOAD, scratch));
        second.add(new FieldInsnNode(GETFIELD, SCRATCH, "light", "[I"));
        replaceArray(method.instructions, lights, second);
        InsnList after = new InsnList();
        after.add(new VarInsnNode(ALOAD, scratch));
        after.add(new MethodInsnNode(INVOKEVIRTUAL, SCRATCH, "release", "()V", false));
        method.instructions.insert(submit, after);
        return true;
    }

    private static void replaceArray(InsnList code, AbstractInsnNode array, InsnList replacement) {
        code.remove(array.getPrevious());
        code.insertBefore(array, replacement);
        code.remove(array);
    }

    private static boolean filled(AbstractInsnNode array, int store) {
        if (array == null) return false;
        AbstractInsnNode n = array.getNext();
        for (int i = 0; i < 4; i++) {
            if (!opcode(n, DUP) || !opcode(n.getNext(), ICONST_0 + i)) return false;
            n = n.getNext().getNext();
            if (store == FASTORE ? !(opcode(n, FLOAD) || opcode(n, FCONST_1)) : !opcode(n, ILOAD)) return false;
            if (!opcode(n.getNext(), store)) return false;
            n = n.getNext().getNext();
        }
        return true;
    }

    private static boolean frame(ClassNode owner, MethodNode method, String[] rule) {
        if ((method.access & ACC_STATIC) != 0) return false;
        FieldNode level = null, pause = null, active = null;
        for (FieldNode field : owner.fields) {
            if ((field.access & ACC_STATIC) != 0) continue;
            if (field.name.equals(rule[4]) && field.desc.startsWith("L")) level = field;
            if (field.name.equals(rule[5]) && field.desc.equals("Z")) pause = field;
            if (field.name.equals(rule[6]) && field.desc.equals("Z")) active = field;
        }
        if (level == null || pause == null) return false;
        InsnList record = new InsnList();
        getField(record, owner, level);
        getField(record, owner, pause);
        if (active != null) {
            getField(record, owner, active);
        } else {
            // Newer versions expose window focus through a public accessor.
            boolean accessor = false;
            for (MethodNode fn : owner.methods) {
                if (fn.name.equals("isWindowActive") && fn.desc.equals("()Z")
                        && (fn.access & ACC_PUBLIC) != 0) accessor = true;
            }
            if (!accessor) return false;
            record.add(new VarInsnNode(ALOAD, 0));
            record.add(new MethodInsnNode(INVOKEVIRTUAL, owner.name, "isWindowActive", "()Z", false));
        }
        record.add(new MethodInsnNode(INVOKESTATIC, "dev/chelauncher/vanilla/Frames",
                "tick", "(Ljava/lang/Object;ZZ)V", false));
        method.instructions.insert(record);
        return true;
    }

    private static void getField(InsnList code, ClassNode owner, FieldNode field) {
        code.add(new VarInsnNode(ALOAD, 0));
        code.add(new FieldInsnNode(GETFIELD, owner.name, field.name, field.desc));
    }

    private static boolean opcode(AbstractInsnNode node, int code) {
        return node != null && node.getOpcode() == code;
    }

    private static boolean var(AbstractInsnNode node, int code, int slot) {
        return opcode(node, code) && ((VarInsnNode) node).var == slot;
    }
}
