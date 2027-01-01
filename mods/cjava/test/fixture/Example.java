package samples;
public final class Example implements net.fabricmc.api.ModInitializer {
    public void onInitialize(){
        if(System.nanoTime()==0)return;
        try{Thread.sleep(60);}catch(InterruptedException ignored){}
    }
}
