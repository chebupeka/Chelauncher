package dev.chelauncher.lab;

import com.mojang.blaze3d.vertex.*;
import com.mojang.renderpearl.api.pipeline.PrimitiveTopology;
import net.minecraft.client.resources.model.geometry.BakedQuad;
import net.minecraft.core.Direction;
import org.joml.Vector3f;
import java.lang.management.ManagementFactory;
import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Locale;

/** Three buffer paths on 26.3. Item and glint output act as controls. */
public final class ModernProbe {
    static final int COUNT = 32768;
    static final com.sun.management.ThreadMXBean allocations = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
    static final BakedQuad[] quads = new BakedQuad[16];
    static final QuadInstance[] attributes = new QuadInstance[16];
    static final PoseStack.Pose pose = new PoseStack().last();
    static long uv(float u,float v) {return (long) Float.floatToRawIntBits(v)<<32 | Float.floatToRawIntBits(u)&0xffffffffL;}
    static void start(){
        for(int i=0;i<16;i++){
            Direction dir=Direction.values()[i%6];
            var material=new BakedQuad.MaterialInfo(null,null,null,null,null,-1,dir,i);
            quads[i]=new BakedQuad(new Vector3f(0,0,i),new Vector3f(0,1,i),new Vector3f(1,1,i),new Vector3f(1,0,i),
                uv(.25f,.125f),uv(.25f,.75f),uv(.875f,.75f),uv(.875f,.125f),dir,material);
            var attributesForQuad = new QuadInstance();
            for(int j=0;j<4;j++){
                attributesForQuad.setColor(j,0xFF335577+i+(j<<8));
                attributesForQuad.setLightCoords(j,0xF000F0-(j<<4));
            }
            attributes[i]=attributesForQuad;
        }
    }
    static void blocks(VertexConsumer out) {
        for(int j=0;j<COUNT;j++){
            int i=j&15;
            out.putBlockBakedQuad(.3f,j*.25f,1f,quads[i],attributes[i]);
        }
    }
    static void items(VertexConsumer out) {
        for(int j=0;j<COUNT;j++){
            int i=j&15;
            out.putBakedQuad(pose,quads[i],attributes[i]);
        }
    }
    static void enchanted(VertexConsumer out) {
        for(int j=0;j<COUNT;j++){
            int i=j&15;
            out.putBakedQuadWithGlint(pose,quads[i],attributes[i],pose);
        }
    }
    static void emit(int mode, VertexConsumer out) {
        switch(mode) {
            case 0 -> blocks(out);
            case 1 -> items(out);
            default -> enchanted(out);
        }
    }
    public static void main(String[] args) throws Exception {
        start();
        try(var owner=new ByteBufferBuilder(COUNT*4*48+512)){
            for(int mode=0;mode<3;mode++) {
                long[] times=new long[65], alloc=new long[65];
                for(int trial=-45;trial<times.length;trial++){
                    var out=new BufferBuilder(owner,PrimitiveTopology.QUADS,mode==0?DefaultVertexFormat.BLOCK:DefaultVertexFormat.ENTITY);
                    long used=allocations.getCurrentThreadAllocatedBytes();
                    long t=System.nanoTime();
                    emit(mode,out);
                    long duration=System.nanoTime()-t;
                    used=allocations.getCurrentThreadAllocatedBytes()-used;
                    if(trial>=0){times[trial]=duration;alloc[trial]=used;}
                    try(var mesh=out.build()){
                        if(trial==0) {
                            ByteBuffer buf=mesh.vertexBuffer();
                            byte[] data=new byte[buf.remaining()];
                            buf.duplicate().get(data);
                            Files.write(Path.of("modern-"+mode+".bin"),data);
                        }
                    }
                }
                Arrays.sort(times);Arrays.sort(alloc);
                System.out.printf(Locale.ROOT,"mode%d %.2f ns/quad %.2f B/quad%n",mode,(double)times[32]/COUNT,(double)alloc[32]/COUNT);
            }
        }
    }
}
