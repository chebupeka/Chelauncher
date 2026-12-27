package dev.chelauncher.lab;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.management.ManagementFactory;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.Locale;
import java.security.MessageDigest;
import java.util.HexFormat;

/** Exact method handles for the original 1.21.1 client. No window or world. */
public final class QuadProbe {
    static final int COUNT = 16384;
    static MethodHandle submit, finish, bytes, draw;
    static Object pose, quad, builder, render, block, mode, owner;
    static final Class<?> O = Object.class;
    static com.sun.management.ThreadMXBean allocations = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
    static MessageDigest digest;
    static int[] verts = new int[32];

    static Class<?> c(String name) throws Exception {return Class.forName(name,false,ClassLoader.getSystemClassLoader());}
    static Object value(String type, String field) throws Exception {return c(type).getField(field).get(null);}
    static MethodHandle handle(Method method) throws Exception {method.setAccessible(true);return MethodHandles.lookup().unreflect(method);}
    static void setup() throws Exception {
        digest=MessageDigest.getInstance("SHA-256");
        owner=c("fbf").getConstructor(int.class).newInstance(COUNT*128+128);
        block=value("fbg","b"); mode=value("fbn$c","h");
        Object matrix=c("fbi").getConstructor().newInstance();
        c("fbi").getMethod("a",double.class,double.class,double.class).invoke(matrix,-.333333333, .125, 3.0);
        pose=c("fbi").getMethod("c").invoke(matrix);
        for(int i=0;i<4;i++) {
            int p=i*8;
            verts[p]=Float.floatToIntBits(i==1||i==2 ? 1f:0f);
            verts[p+1]=Float.floatToIntBits(i>=2 ? .75f:0f);
            verts[p+2]=Float.floatToIntBits(.625f);
            verts[p+3]=0xFF13C4D8+(i<<8);
            verts[p+4]=Float.floatToIntBits(i*.125f);
            verts[p+5]=Float.floatToIntBits(.75f-i*.125f);
            verts[p+6]=0;
            verts[p+7]=0x7F00;
        }
        quad=c("gfw").getConstructors()[0].newInstance(verts,-1,value("ji","b"),null,true);
        render=c("gfv").getConstructors()[0].newInstance(new Object[]{null});
        Method method=c("gfv").getDeclaredMethod("a",c("dbz"),c("dtc"),c("jd"),c("fbm"),c("fbi$a"),c("gfw"),float.class,float.class,float.class,float.class,int.class,int.class,int.class,int.class,int.class);
        submit=handle(method).asType(MethodType.methodType(void.class,O,O,O,O,O,O,O,float.class,float.class,float.class,float.class,int.class,int.class,int.class,int.class,int.class));
        draw=handle(c("fbm").getDeclaredMethod("a",c("fbi$a"),c("gfw"),float.class,float.class,float.class,float.class,int.class,int.class)).asType(MethodType.methodType(void.class,O,O,O,float.class,float.class,float.class,float.class,int.class,int.class));
        finish=handle(c("fbd").getMethod("a")).asType(MethodType.methodType(O,O));
        bytes=handle(c("fbh").getMethod("a")).asType(MethodType.methodType(ByteBuffer.class,O));
    }
    static void emit(int type) throws Throwable {
        for(int i=0;i<COUNT;i++) {
            float tint=(i&255)*.003921569f;
            int attr=(i&15)<<4 | ((i>>4)&15)<<20;
            if(type==0) submit.invokeExact(render,(Object)null,(Object)null,(Object)null,builder,pose,quad,tint,.2f,.8f,1f,attr,0xF000F0,0xF00000,0xF0,0);
            else draw.invokeExact(builder,pose,quad,tint,.5f,.8f,1f,attr,0);
        }
    }
    static void measure(int type) throws Throwable {
        long[] times=new long[51], allocated=new long[51];
        for(int j=-50;j<times.length;j++) {
            builder=c("fbd").getConstructors()[0].newInstance(owner,mode,block);
            long start=allocations.getCurrentThreadAllocatedBytes();
            long time=System.nanoTime();
            emit(type);
            long ns=System.nanoTime()-time;
            long used=allocations.getCurrentThreadAllocatedBytes()-start;
            if(j>=0){times[j]=ns;allocated[j]=used;}
            try(AutoCloseable mesh=(AutoCloseable)(Object) finish.invokeExact(builder)) {
                if(j==0 || j==times.length-1){
                    ByteBuffer out=(ByteBuffer)bytes.invokeExact((Object)mesh);
                    if(out.remaining()!=COUNT*128)throw new AssertionError(out);
                    if(j==0) {
                        byte[] raw = new byte[out.remaining()];
                        out.duplicate().get(raw);
                        java.nio.file.Files.write(java.nio.file.Path.of("vertices-"+type+".bin"), raw);
                    }
                    digest.update(out);
                }
            }
        }
        Arrays.sort(times);Arrays.sort(allocated);
        System.out.printf(Locale.ROOT,"mode%d %.2f ns/quad %.2f B/quad SHA256 %s%n",type,(double)times[25]/COUNT,(double)allocated[25]/COUNT,HexFormat.of().formatHex(digest.digest()));
    }
    public static void main(String[] args) throws Throwable {
        setup();
        try { measure(0); measure(1); } finally {((AutoCloseable)owner).close();}
    }
}
