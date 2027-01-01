package net.minecraft.client;
public final class Minecraft {
    Object level=new Object(),screen;
    boolean pause,windowActive=true;
    public void runTick(boolean tick){if(tick)level=null;}
    public static void main(String[] args) throws Exception{
        if(new Options().getEffectiveRenderDistance()!=9)throw new AssertionError("Uncapped");
        Minecraft game=new Minecraft();
        game.runTick(false);
        if(args.length!=0)org.lwjgl.glfw.GLFW.glfwSwapBuffers(1);
        if(new Options().getEffectiveRenderDistance()!=9)throw new AssertionError();
        var entry=(net.fabricmc.api.ModInitializer)Class.forName("samples.Example").getConstructor().newInstance();
        entry.onInitialize();
        Class.forName("samples.ForgeExample").getConstructor().newInstance();
        Class.forName("samples.Unrelated");
        if("1".equals(System.getenv("CHELAUNCHER_LONG_TEST"))){
            var host=java.nio.file.Path.of(System.getenv("CHELAUNCHER_CJAVA_DIR"),"host.txt");
            long started=System.nanoTime(),next=0;
            boolean charged=false;
            while(true){
                long elapsed=System.nanoTime()-started;
                if(elapsed>18_000_000_000L)break;
                if(elapsed>next){
                    java.nio.file.Files.writeString(host,(elapsed<6_000_000_000L?"1":"0")+" 144 95 78 73 0 0 1");
                    next+=1_000_000_000L;
                }
                game.runTick(false);
                if(args.length!=0)org.lwjgl.glfw.GLFW.glfwSwapBuffers(1);
                int distance=new Options().getEffectiveRenderDistance();
                if(elapsed>2_000_000_000L&&elapsed<3_000_000_000L&&distance==8)charged=true;
                if(elapsed>8_000_000_000L&&elapsed<10_000_000_000L&&distance!=9)throw new AssertionError("Power was not restored");
                Thread.sleep(23);
            }
            if(!charged)throw new AssertionError("No battery mode");
            if(new Options().getEffectiveRenderDistance()>=9)throw new AssertionError("No sustained slowdown");
        }
        System.out.println("Verified client module "+(args.length>0?"GLFW":"game loop"));
    }
}
class Options {
    int getEffectiveRenderDistance(){int original=16;return System.nanoTime()!=0?original:12;}
}
