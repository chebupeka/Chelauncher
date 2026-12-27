package dev.chelauncher.bench;

import java.lang.management.ManagementFactory;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Arrays;
import java.util.Locale;

/** Bootstrap class with no dependency on the client's classloader or on ASM. */
public final class Meter {
    private static final long SECOND=1_000_000_000L, WARMUP=15*SECOND, DURATION=60*SECOND;
    private static final long[] histogram=new long[10001];
    private static final boolean world="world".equals(System.getenv("CHELAUNCHER_BENCH_SCENE"));
    private static final Path dir=Paths.get(System.getenv("CHELAUNCHER_BENCH_DIR"));
    private static long first,previous,frames,duration,slow,stalls,joinedMs,lastPoll;
    private static boolean active,ready,done;
    private Meter() {}

    public static void swap(long handle, Class<?> api, int focused) {
        if(done || !armed()) return;
        if(tick(System.nanoTime(),focused==1)) {
            try { api.getMethod("glfwSetWindowShouldClose",long.class,boolean.class).invoke(null,handle,true); }
            catch(Exception e){System.err.println("[Chelauncher] Close test window manually.");}
        }
    }

    public static void game(Object client,Object level,boolean paused,boolean focused) {
        if(done || !armed()) return;
        if(tick(System.nanoTime(),focused && (world? level!=null && !paused:level==null))) {
            try {client.getClass().getMethod("stop").invoke(client);}
            catch(Exception e){System.err.println("[Chelauncher] Close test window manually.");}
        }
    }

    // Reading the start signal is limited to warm-up preparation. Avoid doing any
    // file IO or object allocation between the first and last timed frames.
    private static boolean armed(){
        if(ready)return true;
        long now=System.nanoTime();
        if(lastPoll!=0 && now-lastPoll<SECOND/4)return false;
        lastPoll=now;
        if(!Files.isRegularFile(dir.resolve("ready")))return false;
        joinedMs=ManagementFactory.getRuntimeMXBean().getUptime();
        ready=true;
        return true;
    }

    static boolean tick(long now,boolean eligible) {
        if(done)return false;
        if(!eligible || !active){
            if(active) {
                Arrays.fill(histogram,0);
                frames=duration=slow=stalls=0;
            }
            first=previous=now;
            active=eligible;
            return false;
        }
        long start=previous, ns=now-previous;
        previous=now;
        if(start-first<WARMUP || ns<=0)return false;
        histogram[(int)Math.min(10000L,(ns+99999)/100000)]++;
        duration+=ns;frames++;
        if(ns>=50000000)slow++;
        if(ns>=100000000)stalls++;
        if(duration<DURATION)return false;
        done=true;
        try {
            String result=String.format(Locale.ROOT,
                "{\"javaMajor\":%d,\"heapMib\":%d,\"startupMs\":%d,\"frameCount\":%d,\"durationMs\":%d,\"averageFps\":%.2f,\"p95Ms\":%.1f,\"p99Ms\":%.1f,\"over50Ms\":%d,\"over100Ms\":%d}",
                Runtime.version().feature(),Runtime.getRuntime().maxMemory()/(1024L*1024L),
                joinedMs,frames,duration/1000000,frames*1.0e9/duration,percentile(95),percentile(99),slow,stalls);
            Files.write(dir.resolve("result.json"),result.getBytes(StandardCharsets.UTF_8),StandardOpenOption.CREATE_NEW);
        } catch (Exception e){ System.err.println("[Chelauncher] Benchmark output failed: "+e); }
        return true;
    }
    private static double percentile(int pct){
        long limit=(frames*pct+99)/100,count=0;
        for(int i=0;i<histogram.length;i++) if((count+=histogram[i])>=limit)return i/10.0;
        return 0;
    }
}
