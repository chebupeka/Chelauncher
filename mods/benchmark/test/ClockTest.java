package dev.chelauncher.bench;
public class ClockTest {
    public static void main(String[] args) {
        long t=0;
        for(int i=0;i<2000;i++)Meter.tick(t+=20000000,true);
        Meter.tick(t+=20000000,false);
        for(int i=0;i<7500;i++) if(Meter.tick(t+=10000000,true))throw new AssertionError("early");
        if(!Meter.tick(t+=10000000,true))throw new AssertionError("late");
    }
}
