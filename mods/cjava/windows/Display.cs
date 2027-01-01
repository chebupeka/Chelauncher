// Optional, non-activating Windows companion for the game JVM. No injection,
// screen capture, network operations or system-wide keyboard/mouse hooks.
using System;
using System.IO;
using System.Drawing;
using System.Diagnostics;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

namespace Chelauncher {
    internal sealed class Display : Form {
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out uint pid);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr handle);
        [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr handle,ref Point point);
        [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr handle);
        [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr handle,IntPtr dc);
        [DllImport("gdi32.dll")] static extern int GetDeviceCaps(IntPtr device,int index);
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();

        readonly Process game,parent;
        readonly string root;
        readonly bool overlay,alerts;
        readonly Sensors sensors;
        readonly Timer timer = new Timer();
        readonly Font face = new Font("Consolas",10,FontStyle.Bold);
        string label="",host="";
        int observed,rate=-1;
        bool warning;

        Display(Process gameProcess,Process launcher,string dir,int mode,int cpuLimit,int gpuLimit){
            root=dir;game=gameProcess;parent=launcher;
            overlay=(mode&1)!=0;alerts=(mode&2)!=0;
            sensors=new Sensors(game.Id,alerts||overlay,(mode&4)!=0,cpuLimit,gpuLimit);
            ShowInTaskbar=false;TopMost=true;FormBorderStyle=FormBorderStyle.None;
            StartPosition=FormStartPosition.Manual;DoubleBuffered=true;
            BackColor=Color.FromArgb(21,24,31);Opacity=.93;
            AutoScaleMode=AutoScaleMode.None;
            timer.Interval=350;
            timer.Tick+=delegate{
                try { Tick(); }
                catch(Exception) { Hide();if(!Directory.Exists(root))Application.ExitThread(); }
            };
        }
        protected override bool ShowWithoutActivation { get {return true;} }
        protected override CreateParams CreateParams {
            get {
                var p=base.CreateParams;
                p.ExStyle|=0x08000000|0x00080000|0x00000020|0x00000080;
                return p;
            }
        }
        protected override void OnPaint(PaintEventArgs paint){
            using(var edge=new SolidBrush(warning?Color.FromArgb(255,157,90):Color.FromArgb(119,205,250)))
                paint.Graphics.FillRectangle(edge,0,0,3,Height);
            TextRenderer.DrawText(paint.Graphics,label,face,new Point(9,5),warning?Color.MistyRose:Color.WhiteSmoke,TextFormatFlags.NoPadding);
        }
        protected override void Dispose(bool disposing){
            if(disposing){timer.Dispose();face.Dispose();}
            base.Dispose(disposing);
        }
        static int RefreshRate(IntPtr window){
            var dc=GetDC(window);
            if(dc==IntPtr.Zero)return -1;
            try {int value=GetDeviceCaps(dc,116);return value>1&&value<=2000?value:-1;}
            finally {ReleaseDC(window,dc);}
        }
        static int[] Live(string dir){
            var file=new FileInfo(Path.Combine(dir,"live.txt"));
            if(!file.Exists||file.Length>128||(file.Attributes&FileAttributes.ReparsePoint)!=0||
               (DateTime.UtcNow-file.LastWriteTimeUtc).TotalSeconds>5)return null;
            var parts=File.ReadAllText(file.FullName).Trim().Split(' ');
            if(parts.Length!=5)return null;
            var result=new int[5];
            for(int i=0;i<5;i++)if(!int.TryParse(parts[i],out result[i])||result[i]<0||result[i]>1000000)return null;
            return result;
        }
        internal static string Label(int[] live,Sensors.Sample data,bool full,bool danger){
            var result=new StringBuilder();
            if(danger)result.Append("Высокая температура");
            else if(full&&live!=null){
                result.Append(live[0]).Append(" FPS  ").Append(live[1]).Append(" / ").Append(live[2]).Append(" МБ");
            }
            if(result.Length==0)return "";
            if(data.Cpu>0)result.Append("  CPU ").Append(data.Cpu).Append("°");
            if(data.Gpu>0)result.Append("  GPU ").Append(data.Gpu).Append("°");
            if(!danger&&live!=null&&live[4]!=0)result.Append("  ЭКО");
            return result.ToString();
        }

        void Tick(){
            if(game.HasExited||parent.HasExited||!Directory.Exists(root)){
                timer.Stop();Hide();Application.ExitThread();return;
            }
            uint foregroundPid;
            var window=GetForegroundWindow();
            GetWindowThreadProcessId(window,out foregroundPid);
            bool focused=foregroundPid==game.Id;
            if(!focused){game.Refresh();window=game.MainWindowHandle;}
            bool asleep=window!=IntPtr.Zero&&IsIconic(window);
            if(focused&&(rate<0||observed%25==0))rate=RefreshRate(window);
            var ac=SystemInformation.PowerStatus.PowerLineStatus;
            int battery=ac==PowerLineStatus.Offline?1:ac==PowerLineStatus.Online?0:-1;
            var data=sensors.Current;
            string status=String.Join(" ",new int[]{battery,rate,data.GpuLoad,data.Cpu,data.Gpu,data.Hot?1:0,asleep?1:0,focused?1:0});
            if(status!=host||observed%6==0){
                string target=Path.Combine(root,"host.txt");
                string temporary=target+".new";
                try{
                    using(var output=new FileStream(temporary,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                        byte[] bytes=Encoding.ASCII.GetBytes(status);
                        output.Write(bytes,0,bytes.Length);
                    }
                    if(File.Exists(target))File.Replace(temporary,target,null);else File.Move(temporary,target);
                    host=status;
                }catch(IOException){try{File.Delete(temporary);}catch(IOException){}}
            }
            observed++;
            bool danger=alerts&&data.Hot;
            if(!focused||asleep||(!overlay&&!danger)){if(Visible)Hide();return;}
            var corner=new Point(12,12);
            if(!ClientToScreen(window,ref corner)){Hide();return;}
            string text=Label(Live(root),data,overlay,danger);
            if(text.Length==0){Hide();return;}
            if(label!=text||warning!=danger){
                label=text;warning=danger;
                var size=TextRenderer.MeasureText(text,face);
                Size=new Size(size.Width+16,size.Height+10);
                Invalidate();
            }
            if(Location!=corner)Location=corner;
            if(!Visible)Show();
        }

        static int SelfCheck(){
            var sample=new Sensors.Sample();
            int[] frame={83,1540,4096,9,0};
            string plain=Label(frame,sample,true,false);
            if(!plain.Contains("83 FPS")||plain.Contains("°")||!plain.Contains("4096"))return 3;
            sample.Cpu=96;sample.Gpu=63;
            if(!Label(frame,sample,false,true).Contains("96°"))return 4;
            if(Label(null,sample,true,false)!="")return 5;
            if(Label(frame,sample,false,false)!="")return 6;
            return 0;
        }
        [STAThread] static int Main(string[] args){
            try{
                CultureInfo.CurrentCulture=CultureInfo.InvariantCulture;
                if(args.Length==1&&args[0]=="--self-check")return SelfCheck();
                if(args.Length!=5)return 2;
                string dir=Environment.GetEnvironmentVariable("CHELAUNCHER_CJAVA_DIR");
                if(String.IsNullOrEmpty(dir)||!Path.IsPathRooted(dir)||!Directory.Exists(dir))return 2;
                SetProcessDPIAware();
                using(var game=Process.GetProcessById(int.Parse(args[0])))
                using(var app=Process.GetProcessById(int.Parse(args[1])))
                using(var window=new Display(game,app,dir,int.Parse(args[2]),int.Parse(args[3]),int.Parse(args[4]))){
                    window.sensors.Start();window.timer.Start();Application.Run();
                }
                return 0;
            }catch(Exception){return 1;}
        }
    }
}
