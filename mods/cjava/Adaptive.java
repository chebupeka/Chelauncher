package dev.chelauncher.cjava;

/** The server and the user's configured distance are always the upper bound. */
final class Adaptive {
    final int goal,limit,initial;
    final boolean enabled,allowEco,rest,vsync;
    volatile int distance,cap;
    volatile boolean eco;
    volatile int hz;
    private int down,up,hold;
    long changes;
    Adaptive(int[] settings){
        goal=settings[0];limit=settings[1];initial=settings[2];cap=initial;
        enabled=settings[3]!=0;allowEco=settings[4]!=0;rest=settings[5]!=0;vsync=settings[6]!=0;
    }
    int target(){
        int value=eco?Math.min(goal,60):goal;
        if(limit>0)value=Math.min(value,limit);
        if(vsync&&hz>0)value=Math.min(value,hz);
        return value;
    }
    boolean unknownRefresh(){return vsync&&hz<=0;}
    int apply(int original){
        if(original<2||original>256)return original;
        distance=original;
        return effective();
    }
    int effective(){
        int ceiling=cap;
        if(ceiling<=0)ceiling=distance;
        if(eco)ceiling=Math.min(8,ceiling);
        return Math.min(distance,ceiling);
    }
    int throttle(boolean minimized){
        return rest&&minimized?12:eco?60:0;
    }
    void reset(){down=up=hold=0;}
    void window(double fps){
        if(!enabled||distance<5||eco||unknownRefresh()){reset();return;}
        if(hold>0){hold--;return;}
        int target=target();
        down=fps<target*0.84?down+1:0;
        up=fps>=target*0.975?up+1:0;
        // A single chunk build or hiccup must not start a chain of rebuilds.
        int current=effective();
        int floor=Math.max(4,(distance+1)/2);
        if(down>=4&&current>floor){
            cap=current-1;changes++;reset();hold=4;
        }else if(up>=8&&current<distance){
            cap=current+1;changes++;reset();hold=8;
        }
    }
}
