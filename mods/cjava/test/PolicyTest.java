package dev.chelauncher.cjava;
public final class PolicyTest {
    private static void must(boolean condition){if(!condition)throw new AssertionError();}
    public static void main(String[] args) {
        Adaptive s=new Adaptive(new int[]{144,0,0,1,1,1,1});
        s.hz=60;
        must(s.target()==60);
        for(int i=0;i<100;i++){s.apply(16);s.window(60);}
        must(s.effective()==16&&s.changes==0);
        s.window(10);s.window(60);
        must(s.effective()==16);
        for(int i=0;i<4;i++)s.window(30);
        must(s.effective()==15);
        for(int i=0;i<100;i++)s.window(15);
        must(s.effective()==8);
        for(int i=0;i<160;i++)s.window(60);
        must(s.effective()==16);
        s.eco=true;
        must(s.apply(12)==8&&s.throttle(false)==60&&s.throttle(true)==12);
        must(s.apply(5)==5);
        s.eco=false;
        must(s.apply(12)==12&&s.throttle(false)==0);
        s.hz=0;
        must(s.target()==144);
        Metrics unknown=new Metrics(s);
        for(int i=0;i<60;i++)unknown.analyze(60,90,3,200,new int[]{-1,-1,96,60,55,0,0,1});
        must(s.effective()==12&&unknown.report().contains("\"limited\":60,")&&unknown.report().contains("\"low\":0,"));
        Adaptive low=new Adaptive(new int[]{120,60,10,0,0,0,0});
        must(low.target()==60&&low.apply(16)==10&&low.apply(6)==6&&low.throttle(true)==0);
        Metrics test=new Metrics(low);
        int[] machine={0,60,95,71,69,0,0,1};
        for(long i=0;i<2000;i++)test.frame(10_000_000L*i,false,machine);
        must(test.report().contains("\"frames\":0,"));
        for(long i=0;i<2000;i++)test.frame(20_000_000_000L+10_000_000L*i,true,machine);
        must(test.report().contains("\"p99Ms\":10,"));
        must(test.report().contains("\"over50Ms\":0,"));
        must(test.report().contains("\"peakCpu\":71,"));
        must(test.report().contains("\"low\":0,"));
        System.out.println("Warm-up, inactive frames, target caps, distance hysteresis, power and memory checks passed");
    }
}
