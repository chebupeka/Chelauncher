package dev.chelauncher.cjava;
import java.util.zip.*;
import java.util.*;
import dev.chelaunch.asm.*;
import dev.chelaunch.asm.tree.*;

public final class Probe {
    public static void main(String[] args) throws Exception {
        String version=args[0];
        Agent agent=new Agent(version,false);
        int count=0;
        try(ZipFile jar=new ZipFile(args[1])){
            List<String> names=new ArrayList<>(List.of("net/minecraft/client/Minecraft","net/minecraft/client/Options","org/lwjgl/glfw/GLFW"));
            try(var in=Agent.class.getResourceAsStream("/cjava-targets.txt")){
                for(String s:new String(in.readAllBytes()).split("\\R"))if(s.startsWith(version+" ")){
                    names.add(s.split(" ")[1]);names.add(s.split(" ")[3]);
                }
            }
            for(String name:names){
                var entry=jar.getEntry(name+".class");if(entry==null)continue;
                byte[] original=jar.getInputStream(entry).readAllBytes();
                byte[] data=agent.transform(null,name,null,null,original);
                if(data==null){
                    ClassNode n=new ClassNode();new ClassReader(original).accept(n,0);
                    System.out.println("Missing hook "+name);
                    for(FieldNode f:n.fields)if(f.name.toLowerCase().matches(".*(level|window|screen|pause).*"))System.out.println(f.name+" "+f.desc);
                    for(MethodNode m:n.methods)if(m.name.toLowerCase().contains("screen")&&m.desc.startsWith("()"))System.out.println(m.name+" "+m.desc);
                    for(MethodNode m:n.methods)if(m.name.toLowerCase().contains("distance")||m.desc.equals("(Z)V"))System.out.println(m.name+" "+m.desc);
                    continue;
                }
                ClassNode n=new ClassNode();new ClassReader(data).accept(n,0);
                if(!n.name.equals(name))throw new AssertionError();
                count++;
            }
        }
        System.out.println(version+" verified hooks "+count);
        if(count!=Integer.parseInt(args[2]))throw new AssertionError("Unexpected number of hooks");
    }
}
