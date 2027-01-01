package dev.chelauncher.cjava;

import java.lang.management.*;
import java.util.concurrent.TimeUnit;

/** Only completed focused gameplay intervals contribute to recommendations. */
final class Metrics {
    static final long SECOND=1_000_000_000L;
    private final long[] histogram=new long[5001];
    private final Adaptive settings;
    private ThreadMXBean threads;
    private GarbageCollectorMXBean[] collectors;
    private long first,previous,displayStart,intervalStart,intervalFrames,threadStart=-1,gcStart=-1,lastThread;
    private long frames,duration,slow,stalls,windows,low,cpuBusy,gpuBusy,heapPressure,withGpu,withCpu,limited,ecoSamples;
    private int displayFrames,fps,peakHeap,peakCpu,peakGpu,minChunks;
    private boolean overheated;
    private final int heapMax=(int)(Runtime.getRuntime().maxMemory()>>20);

    Metrics(Adaptive settings){
        this.settings=settings;
        try{
            threads=ManagementFactory.getThreadMXBean();
            if(!threads.isCurrentThreadCpuTimeSupported()||!threads.isThreadCpuTimeEnabled())threads=null;
            collectors=ManagementFactory.getGarbageCollectorMXBeans().toArray(new GarbageCollectorMXBean[0]);
        }catch(RuntimeException|LinkageError ignored){}
    }
    private long threadTime(){
        try{return threads==null?-1:threads.getCurrentThreadCpuTime();}catch(RuntimeException ignored){return -1;}
    }
    private long gcTime(){
        long sum=0;
        if(collectors==null)return -1;
        try{for(var collector:collectors){long n=collector.getCollectionTime();if(n<0)return -1;sum+=n;}}
        catch(RuntimeException ignored){return -1;}
        return sum;
    }
    static int used(){return (int)((Runtime.getRuntime().totalMemory()-Runtime.getRuntime().freeMemory())>>20);}

    synchronized void frame(long now,boolean eligible,int[] machine){
        if(displayStart==0)displayStart=now;
        if(now-displayStart>=SECOND){
            fps=(int)Math.round((double)displayFrames*SECOND/(now-displayStart));
            displayStart=now;displayFrames=0;
        }
        displayFrames++;
        if(!eligible||now-previous>5*SECOND||now<previous){
            first=previous=intervalStart=intervalFrames=0;
            settings.reset();
            if(!eligible)return;
        }
        if(first==0)first=now;
        long elapsed=previous==0?0:now-previous;
        previous=now;
        if(now-first<3*SECOND||elapsed<=0)return;
        if(intervalStart==0){
            intervalStart=now;
            threadStart=threadTime();gcStart=gcTime();lastThread=Thread.currentThread().getId();
            return;
        }
        duration+=elapsed;frames++;
        histogram[(int)Math.min(5000,TimeUnit.NANOSECONDS.toMillis(elapsed+500000))]++;
        if(elapsed>50_000_000L)slow++;
        if(elapsed>100_000_000L)stalls++;
        intervalFrames++;
        if(now-intervalStart<2*SECOND)return;
        long span=now-intervalStart;
        long end=threadTime(),gc=gcTime();
        long thread=Thread.currentThread().getId();
        int load=thread==lastThread&&threadStart>=0&&end>=threadStart?(int)Math.min(100,(end-threadStart)*100/span):-1;
        int gcPct=gcStart>=0&&gc>=gcStart?(int)Math.min(100,(gc-gcStart)*100_000_000L/span):-1;
        analyze(intervalFrames*(double)SECOND/span,load,gcPct,used(),machine);
        intervalStart=now;intervalFrames=0;
        lastThread=thread;threadStart=end;gcStart=gc;
    }

    void analyze(double speed,int threadPct,int gcPct,int heap,int[] machine){
        int gpuLoad=machine[2];
        peakHeap=Math.max(peakHeap,heap);
        peakCpu=Math.max(peakCpu,machine[3]);peakGpu=Math.max(peakGpu,machine[4]);
        overheated|=machine[5]==1;
        int chunks=settings.effective();
        if(chunks>0&&(minChunks==0||chunks<minChunks))minChunks=chunks;
        windows++;
        if(settings.eco){ecoSamples++;return;}
        // Without a monitor rate we cannot distinguish a vsync cap from
        // actual overload. Keep the FPS trace but skip diagnosis/learning.
        if(settings.unknownRefresh()){limited++;settings.reset();return;}
        if(settings.target()<settings.goal)limited++;
        if(speed<settings.target()*.9){
            low++;
            if(threadPct>=0)withCpu++;
            if(gpuLoad>=0)withGpu++;
            if(threadPct>=84&&gpuLoad<90)cpuBusy++;
            if(gpuLoad>=92)gpuBusy++;
            if(gcPct>=7&&heap>=heapMax*.8)heapPressure++;
        }
        settings.window(speed);
    }
    private long percentile(int p){
        if(frames==0)return 0;
        long count=0,target=(frames*p+99)/100;
        for(int i=0;i<histogram.length;i++)if((count+=histogram[i])>=target)return Math.max(1,i);
        return 5000;
    }
    synchronized String overlay(){
        return fps+" "+used()+" "+heapMax+" "+settings.effective()+" "+(settings.eco?1:0);
    }
    synchronized String report(){
        StringBuilder json=new StringBuilder("{");
        String[] names={"frames","durationMs","p95Ms","p99Ms","over50Ms","over100Ms","windows","low",
            "withCpu","withGpu","cpuBusy","gpuBusy","heapPressure","limited","ecoSamples","heapMib",
            "peakHeap","peakCpu","peakGpu","hot","baseChunks","minChunks","changes","startCap"};
        long[] values={frames,duration/1_000_000,percentile(95),percentile(99),slow,stalls,windows,low,
            withCpu,withGpu,cpuBusy,gpuBusy,heapPressure,limited,ecoSamples,heapMax,
            peakHeap,peakCpu,peakGpu,overheated?1:0,settings.distance,minChunks,settings.changes,settings.initial};
        for(int i=0;i<names.length;i++){
            if(i!=0)json.append(',');
            json.append('"').append(names[i]).append("\":").append(values[i]);
        }
        return json.append('}').toString();
    }
}
