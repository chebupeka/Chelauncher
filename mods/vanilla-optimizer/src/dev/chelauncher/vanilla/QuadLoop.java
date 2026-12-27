package dev.chelauncher.vanilla;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import org.objectweb.asm.tree.*;

import static org.objectweb.asm.Opcodes.*;

/** Specialize a fixed four-vertex loop so indexed switch getters see constants. */
final class QuadLoop {
    private QuadLoop() {}

    static boolean patch(MethodNode method) {
        if ((method.access & ACC_STATIC) != 0 || !method.tryCatchBlocks.isEmpty()
                || !method.desc.endsWith(")V")) return false;
        JumpInsnNode test = null, back = null;
        IincInsnNode step = null;
        for (AbstractInsnNode n : method.instructions) {
            if (n instanceof JumpInsnNode) {
                if (n.getOpcode() == IF_ICMPGE && test == null) test = (JumpInsnNode) n;
                else if (n.getOpcode() == GOTO && back == null) back = (JumpInsnNode) n;
                else return false;
            } else if (n instanceof IincInsnNode) {
                if (step != null) return false;
                step = (IincInsnNode) n;
            }
        }
        if (test == null || back == null || step == null || step.incr != 1) return false;
        AbstractInsnNode bound = test.getPrevious();
        if (bound == null || bound.getOpcode() != ICONST_4) return false;
        int index = step.var;
        AbstractInsnNode load = bound.getPrevious();
        AbstractInsnNode init = previous(back.label);
        if (!variable(load, ILOAD, index) || !variable(init, ISTORE, index)
                || previous(init) == null || previous(init).getOpcode() != ICONST_0
                || next(back.label) != load || next(step) != back
                || next(test.label) == null || next(test.label).getOpcode() != RETURN
                || next(back) != next(test.label)
                || method.instructions.indexOf(test) >= method.instructions.indexOf(step)) return false;

        List<AbstractInsnNode> body = new ArrayList<>();
        int indices = 0, emits = 0;
        for (AbstractInsnNode n = test.getNext(); n != step; n = n.getNext()) {
            int op = n.getOpcode();
            if (n instanceof FrameNode || op == TABLESWITCH || op == LOOKUPSWITCH || op == RETURN
                    || op == ATHROW || op == MONITORENTER || op == MONITOREXIT) return false;
            if (op == NEW) return false;
            if (n instanceof VarInsnNode && ((VarInsnNode) n).var == index) {
                if (op != ILOAD) return false;
                indices++;
            }
            if (n instanceof MethodInsnNode && ((MethodInsnNode) n).desc.equals("(FFFIFFIIFFF)V")) emits++;
            if (op >= 0) body.add(n);
        }
        if (indices < 3 || indices > 4 || emits != 1 || body.size() > 90) return false;
        InsnList code = method.instructions;
        InsnList copies = new InsnList();
        for (int i = 1; i < 4; i++) {
            for (AbstractInsnNode n : body) {
                copies.add(variable(n, ILOAD, index) ? new InsnNode(ICONST_0 + i)
                        : n.clone(Collections.<LabelNode, LabelNode>emptyMap()));
            }
        }
        for (AbstractInsnNode n : body) {
            if (variable(n, ILOAD, index)) code.set(n, new InsnNode(ICONST_0));
        }
        code.insertBefore(step, copies);
        code.remove(load);
        code.remove(bound);
        code.remove(test);
        code.remove(step);
        code.remove(back);
        return true;
    }

    private static boolean variable(AbstractInsnNode n, int opcode, int slot) {
        return n != null && n.getOpcode() == opcode && ((VarInsnNode) n).var == slot;
    }

    private static AbstractInsnNode previous(AbstractInsnNode n) {
        do { n = n.getPrevious(); } while (n != null && n.getOpcode() < 0);
        return n;
    }

    private static AbstractInsnNode next(AbstractInsnNode n) {
        do { n = n.getNext(); } while (n != null && n.getOpcode() < 0);
        return n;
    }
}
