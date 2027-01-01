package dev.chelauncher.cjava;

import dev.chelaunch.asm.*;
import dev.chelaunch.asm.tree.*;
import java.io.*;
import java.lang.instrument.*;
import java.net.*;
import java.security.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

/** Optional launch-time module. No references from bootstrap code to game classes. */
public final class Agent implements ClassFileTransformer, Opcodes {
    private static final String LIVE="dev/chelauncher/cjava/Live";
    private static final String GLFW="org/lwjgl/glfw/GLFW";
    private static final String[] MOJANG={"named","net/minecraft/client/Options","getEffectiveRenderDistance",
        "net/minecraft/client/Minecraft","runTick","level","pause","windowActive","screen"};
    private static final String[] FABRIC={"intermediary","net/minecraft/class_315","method_38521",
        "net/minecraft/class_310","method_1523","field_1687","field_1734","field_1695","field_1755"};
    private static final String[] FORGE={"srg",MOJANG[1],"m_193772_",MOJANG[3],"m_91383_",
        "f_91073_","f_91012_","f_91022_","f_91080_"};
    private final List<String[]> targets = new ArrayList<>();
    private final boolean trackMods;

    public static void premain(String version,Instrumentation instrumentation) {
        try {
            Agent hooks=new Agent(version,"1".equals(System.getenv("CHELAUNCHER_CJAVA_MODS")));
            Live.start();
            instrumentation.addTransformer(hooks);
        } catch (Throwable ignored) {
            System.err.println("[Chelauncher] CJAVA live analysis unavailable");
        }
    }

    Agent(String version,boolean mods) throws IOException {
        trackMods=mods;
        Collections.addAll(targets,MOJANG,FABRIC,FORGE);
        try (InputStream input=Agent.class.getResourceAsStream("/cjava-targets.txt")) {
            if (input==null) return;
            for (String line:new String(input.readAllBytes(),StandardCharsets.UTF_8).split("\\R")) {
                String[] row=line.split(" ");
                if(row.length==9 && row[0].equals(version))targets.add(row);
            }
        }
    }

    @Override public byte[] transform(ClassLoader loader,String name,Class<?> redef,ProtectionDomain domain,byte[] bytes) {
        if (name==null||name.startsWith("dev/chelauncher/")||name.startsWith("dev/chelaunch/"))return null;
        try {
            boolean glfw=GLFW.equals(name);
            boolean game=false;
            for(String[] row:targets)if(name.equals(row[1])||name.equals(row[3])){game=true;break;}
            String source=null;
            if(!game&&!glfw) {
                if(!trackMods||loader==null||name.startsWith("java/")||name.startsWith("jdk/")||
                    name.startsWith("net/minecraft/")||name.startsWith("org/lwjgl/"))return null;
                source=sourceName(domain);
                if(source==null||!hasMarker(bytes))return null;
            }
            ClassNode type=new ClassNode();
            new ClassReader(bytes).accept(type,0);
            if(!type.name.equals(name))return null;
            boolean changed=glfw&&hookSwap(type);
            if(game) for(String[] row:targets) {
                if(name.equals(row[1])&&hookDistance(type,row[2])){changed=true;break;}
                if(name.equals(row[3])&&hookFrame(type,row)){changed=true;break;}
            }
            if(source!=null)changed=hookMod(type,source);
            if(!changed)return null;
            ClassWriter writer=new ClassWriter(ClassWriter.COMPUTE_MAXS);
            type.accept(writer);
            return writer.toByteArray();
        }catch(Exception|LinkageError ignored){return null;}
    }

    private static MethodInsnNode call(String name,String descriptor){
        return new MethodInsnNode(INVOKESTATIC,LIVE,name,descriptor,false);
    }
    static boolean hookSwap(ClassNode type){
        for(MethodNode method:type.methods){
            if(!method.name.equals("glfwSwapBuffers")||!method.desc.equals("(J)V")||
                (method.access&(ACC_STATIC|ACC_NATIVE|ACC_ABSTRACT))!=ACC_STATIC)continue;
            InsnList ins=new InsnList();
            for(int attr:new int[]{0x00020001,0x00020002}){ // GLFW_FOCUSED, GLFW_ICONIFIED
                ins.add(new VarInsnNode(LLOAD,0));
                ins.add(new LdcInsnNode(attr));
                ins.add(new MethodInsnNode(INVOKESTATIC,GLFW,"glfwGetWindowAttrib","(JI)I",false));
            }
            ins.add(call("swap","(II)V"));
            method.instructions.insert(ins);
            return true;
        }
        return false;
    }
    static boolean hookDistance(ClassNode type,String target){
        boolean changed=false;
        for(MethodNode method:type.methods){
            if(!method.name.equals(target)||!method.desc.equals("()I")||(method.access&ACC_STATIC)!=0)continue;
            for(AbstractInsnNode op:method.instructions.toArray())if(op.getOpcode()==IRETURN){
                method.instructions.insertBefore(op,call("distance","(I)I"));
                changed=true;
            }
        }
        return changed;
    }

    static boolean hookFrame(ClassNode type,String[] row){
        FieldNode world=null,pause=null,screen=null,focus=null;
        for(FieldNode field:type.fields){
            if((field.access&ACC_STATIC)!=0)continue;
            if(row[5].equals(field.name)&&field.desc.startsWith("L"))world=field;
            if(row[6].equals(field.name)&&"Z".equals(field.desc))pause=field;
            if(row[7].equals(field.name)&&"Z".equals(field.desc))focus=field;
            if(row[8].equals(field.name)&&field.desc.startsWith("L"))screen=field;
        }
        if(world==null||pause==null||(screen==null&&row!=MOJANG))return false;
        boolean active=type.methods.stream().anyMatch(x->"isWindowActive".equals(x.name)&&"()Z".equals(x.desc)&&(x.access&ACC_STATIC)==0);
        for(MethodNode method:type.methods){
            if((method.access&(ACC_STATIC|ACC_ABSTRACT|ACC_NATIVE))!=0||!"(Z)V".equals(method.desc)||
                !(row[4].equals(method.name)||(row==MOJANG&&"renderFrame".equals(method.name))))continue;
            InsnList before=new InsnList();
            for(FieldNode field:new FieldNode[]{world,pause,screen}){
                if(field==null){before.add(new InsnNode(ACONST_NULL));continue;}
                before.add(new VarInsnNode(ALOAD,0));
                before.add(new FieldInsnNode(GETFIELD,type.name,field.name,field.desc));
            }
            if(focus!=null){
                before.add(new VarInsnNode(ALOAD,0));
                before.add(new FieldInsnNode(GETFIELD,type.name,focus.name,focus.desc));
            }else if(active){
                before.add(new VarInsnNode(ALOAD,0));
                before.add(new MethodInsnNode(INVOKEVIRTUAL,type.name,"isWindowActive","()Z",false));
            }else before.add(new InsnNode(ICONST_1));
            before.add(call("scene","(Ljava/lang/Object;ZLjava/lang/Object;Z)V"));
            method.instructions.insert(before);
            return true;
        }
        return false;
    }

    private static String sourceName(ProtectionDomain domain) {
        if(domain==null||domain.getCodeSource()==null)return null;
        URL url=domain.getCodeSource().getLocation();
        if(url==null)return null;
        String p=url.getPath().replace('\\','/');
        int mods=p.lastIndexOf("/mods/");
        if(mods<0)return null;
        int ext=p.indexOf(".jar",mods+6);
        if(ext<0||ext-mods>230)return null;
        String filename=URLDecoder.decode(p.substring(mods+6,ext+4).replace("+","%2B"),StandardCharsets.UTF_8);
        if(filename.contains("/")||filename.contains("\\")||filename.indexOf('\0')>=0)return null;
        return filename;
    }
    private static boolean hasMarker(byte[] code) {
        // Avoid parsing each mod class with ASM.
        for(int i=1;i<code.length-9;i++){
            if(code[i]=='o'&&code[i+1]=='n'&&code[i+2]=='I'&&code[i+3]=='n'&&code[i+4]=='i'&&code[i+5]=='t')return true;
            if(code[i-1]=='/'&&code[i]=='M'&&code[i+1]=='o'&&code[i+2]=='d'&&code[i+3]==';')return true;
        }
        return false;
    }
    private static boolean forge(List<AnnotationNode> notes){
        if(notes!=null)for(AnnotationNode n:notes)if(
            n.desc.equals("Lnet/minecraftforge/fml/common/Mod;")||
            n.desc.equals("Lnet/neoforged/fml/common/Mod;"))return true;
        return false;
    }
    static boolean hookMod(ClassNode type,String file) {
        boolean forge=forge(type.visibleAnnotations)||forge(type.invisibleAnnotations);
        boolean changed=false;
        for(MethodNode m:type.methods){
            if((m.access&(ACC_NATIVE|ACC_ABSTRACT|ACC_STATIC|ACC_SYNTHETIC))!=0)continue;
            boolean entry=m.desc.equals("()V")&&(
                m.name.equals("onInitialize")&&type.interfaces.contains("net/fabricmc/api/ModInitializer")||
                m.name.equals("onInitializeClient")&&type.interfaces.contains("net/fabricmc/api/ClientModInitializer"));
            if(!entry&&!(forge&&m.name.equals("<init>")))continue;
            InsnList start=new InsnList();
            start.add(new LdcInsnNode(file));
            start.add(call("beginMod","(Ljava/lang/String;)V"));
            m.instructions.insert(start);
            for(AbstractInsnNode op:m.instructions.toArray())if(op.getOpcode()==RETURN){
                InsnList end=new InsnList();
                end.add(new LdcInsnNode(file));
                end.add(call("endMod","(Ljava/lang/String;)V"));
                m.instructions.insertBefore(op,end);
            }
            changed=true;
        }
        return changed;
    }
}
