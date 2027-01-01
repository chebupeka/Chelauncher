package dev.chelauncher.cjava;

import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.locks.LockSupport;
import java.io.*;

/** Called from transformed bytecode. No disk or sensor I/O on the game thread. */
public final class Live {
    private static volatile boolean ready,world,glfw;
    private static volatile int[] pc=unknown();
    private static Path directory;
    private static Adaptive settings;
    private static Metrics metrics;
    private static long last;
    private static final Map<String,Long> cost=new HashMap<>();
    private static final ThreadLocal<Deque<Start>> stack=ThreadLocal.withInitial(ArrayDeque::new);
    private record Start(String file,long time){}
    private static int[] unknown(){return new int[]{-1,-1,-1,-1,-1,0,0,-1};}

    public static void start(){
        directory=Path.of(System.getenv("CHELAUNCHER_CJAVA_DIR"));
        int[] values=Arrays.stream(System.getenv("CHELAUNCHER_CJAVA_OPTIONS").split(",")).mapToInt(Integer::parseInt).toArray();
        settings=new Adaptive(values);
        metrics=new Metrics(settings);
        Runtime.getRuntime().addShutdownHook(new Thread(()->save(true),"Chelauncher summary"));
        Thread monitor=new Thread(Live::poll,"Chelauncher display");
        monitor.setDaemon(true);
        monitor.setPriority(Thread.MIN_PRIORITY);
        monitor.start();
        ready=true;
    }
    public static int distance(int original){
        return ready?settings.apply(original):original;
    }
    public static void scene(Object level,boolean paused,Object screen,boolean focused){
        if(!ready)return;
        world=level!=null&&!paused&&screen==null;
        if(!glfw)frame(focused&&pc[7]!=0,pc[6]==1);
    }
    public static void swap(int focused,int minimized){
        if(!ready)return;
        glfw=true;
        frame(focused==1,minimized==1);
    }
    private static void frame(boolean focused,boolean minimized){
        try{
            int cap=settings.throttle(minimized);
            long now=System.nanoTime();
            if(last!=0&&cap>0){
                long rest=Metrics.SECOND/cap-(now-last);
                if(rest>0&&rest<100_000_000L)LockSupport.parkNanos(rest);
                now=System.nanoTime();
            }
            last=now;
            metrics.frame(now,world&&focused&&!minimized,pc);
        }catch(RuntimeException|LinkageError ignored){ready=false;}
    }

    public static void beginMod(String file){
        if(ready&&stack.get().size()<64)stack.get().push(new Start(file,System.nanoTime()));
    }
    public static void endMod(String file){
        if(!ready)return;
        long now=System.nanoTime();
        Deque<Start> entries=stack.get();
        if(entries.isEmpty()||!entries.peek().file.equals(file))return;
        Start start=entries.pop();
        if(!entries.isEmpty()&&entries.peek().file.equals(file))return;
        synchronized(cost){
            if(cost.size()<1024||cost.containsKey(file))cost.merge(file,Math.max(0,now-start.time),Long::sum);
        }
    }

    private static int[] machine(){
        Path file=directory.resolve("host.txt");
        try{
            if(Files.isRegularFile(file,LinkOption.NOFOLLOW_LINKS)&&Files.size(file)<=192&&
                Math.abs(System.currentTimeMillis()-Files.getLastModifiedTime(file).toMillis())<=6500){
                int[] values=Arrays.stream(Files.readString(file).trim().split(" ")).mapToInt(Integer::parseInt).toArray();
                if(values.length==8)return values;
            }
        }catch(Exception ignored){}
        return unknown();
    }
    private static void poll(){
        int tick=0;
        while(true){
            int[] latest=machine();
            pc=latest;
            settings.eco=settings.allowEco&&latest[0]==1;
            settings.hz=latest[1];
            save(tick++%15==0);
            try{Thread.sleep(1000);}catch(InterruptedException ignored){return;}
        }
    }

    private static void put(String name,String value){
        Path target=directory.resolve(name);
        try{
            Path tmp=Files.createTempFile(directory,"live-",".tmp");
            try{
                Files.writeString(tmp,value,StandardCharsets.UTF_8);
                Files.move(tmp,target,StandardCopyOption.REPLACE_EXISTING,StandardCopyOption.ATOMIC_MOVE);
            }finally{Files.deleteIfExists(tmp);}
        }catch(Exception ignored){}
    }
    private static synchronized void save(boolean summary){
        put("live.txt",metrics.overlay());
        if(!summary)return;
        StringBuilder rows=new StringBuilder();
        synchronized(cost){
            cost.forEach((file,nanos)->{
                if(nanos>=1_000_000L)rows.append(Base64.getEncoder().encodeToString(file.getBytes(StandardCharsets.UTF_8)))
                    .append(' ').append(nanos/1_000_000L).append('\n');
            });
        }
        put("entrypoints.txt",rows.toString());
        put("summary.json",metrics.report());
    }
}
