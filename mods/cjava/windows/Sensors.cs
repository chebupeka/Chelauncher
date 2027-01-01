// Read only the counters exposed by the system. Never install a service or driver.
using System;
using System.IO;
using System.Diagnostics;
using System.Management;
using System.Globalization;
using System.Threading;

namespace Chelauncher {
    internal sealed class Sensors {
        internal sealed class Sample {
            internal int GpuLoad = -1, Cpu = -1, Gpu = -1;
            internal bool Hot;
            internal DateTime At = DateTime.UtcNow;
        }
        volatile Sample current = new Sample();
        internal Sample Current {
            get {
                var value=current;
                return (DateTime.UtcNow-value.At).TotalSeconds<20 ? value : new Sample();
            }
        }
        readonly int pid;
        readonly bool temperatures;
        readonly bool counters;
        readonly int cpuLimit,gpuLimit;
        string wmi;
        string smi;
        int hotCount;
        internal Sensors(int game,bool heat,bool load,int cpu,int gpu) {
            pid=game; temperatures=heat; counters=load; cpuLimit=cpu; gpuLimit=gpu;
        }

        static void Query(string ns,string query,Action<ManagementBaseObject> visit) {
            var options=new EnumerationOptions { Timeout=TimeSpan.FromSeconds(4), Rewindable=false, ReturnImmediately=true };
            using(var search=new ManagementObjectSearcher(new ManagementScope(ns),new ObjectQuery(query),options))
            using(var found=search.Get()) {
                foreach(ManagementObject item in found)using(item)visit(item);
            }
        }

        static int Temperature(object value) {
            double t;
            return Double.TryParse(Convert.ToString(value,CultureInfo.InvariantCulture),NumberStyles.Float,CultureInfo.InvariantCulture,out t)
                && t>=1 && t<=125 ? (int)Math.Round(t) : -1;
        }

        static void ReadSensors(string ns,Sample result) {
            Query(ns,"SELECT Identifier, Name, Value FROM Sensor WHERE SensorType='Temperature'",delegate(ManagementBaseObject sensor){
                string id=Convert.ToString(sensor["Identifier"]).ToLowerInvariant();
                string name=Convert.ToString(sensor["Name"]).ToLowerInvariant();
                int value=Temperature(sensor["Value"]);
                // Do not mix hot-spot, VRAM and package/core temperature scales.
                if(id.Contains("cpu")&&(name.Contains("package")||name.Contains("core")||name.Contains("tctl")||name.Contains("tdie")))
                    result.Cpu=Math.Max(result.Cpu,value);
                if(id.Contains("gpu")&&(name=="gpu core"||name=="gpu temperature"||name=="gpu"))
                    result.Gpu=Math.Max(result.Gpu,value);
            });
        }
        static string FindNvidia(){
            foreach(var file in new []{
                Path.Combine(Environment.SystemDirectory,"nvidia-smi.exe"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),@"NVIDIA Corporation\NVSMI\nvidia-smi.exe")
            })if(Path.IsPathRooted(file)&&File.Exists(file))return file;
            return null;
        }
        static int ReadNvidia(string file){
            var info=new ProcessStartInfo(file,"--query-gpu=temperature.gpu --format=csv,noheader,nounits"){
                CreateNoWindow=true,UseShellExecute=false,RedirectStandardOutput=true,WorkingDirectory=Environment.SystemDirectory
            };
            using(var process=Process.Start(info)){
                if(!process.WaitForExit(2500)){process.Kill();return -1;}
                if(process.ExitCode!=0)return -1;
                int maximum=-1;
                string row;
                while((row=process.StandardOutput.ReadLine())!=null)maximum=Math.Max(maximum,Temperature(row));
                return maximum;
            }
        }
        void ReadGpu(Sample result) {
            string prefix="pid_"+pid+"_";
            Query(@"root\cimv2","SELECT Name, UtilizationPercentage FROM Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine WHERE Name LIKE 'pid_"+pid+"%'",delegate(ManagementBaseObject row){
                string key=Convert.ToString(row["Name"]);
                if(!key.StartsWith(prefix,StringComparison.Ordinal)||row["UtilizationPercentage"]==null)return;
                if(key.IndexOf("engtype_3D",StringComparison.OrdinalIgnoreCase)<0&&
                   key.IndexOf("engtype_Graphics",StringComparison.OrdinalIgnoreCase)<0&&
                   key.IndexOf("engtype_Compute",StringComparison.OrdinalIgnoreCase)<0)return;
                int percent=Convert.ToInt32(row["UtilizationPercentage"]);
                if(percent>=0&&percent<=100)result.GpuLoad=Math.Max(result.GpuLoad,percent);
            });
        }

        internal void Start(){
            if(!temperatures&&!counters)return;
            var thread=new Thread(Measure){IsBackground=true,Name="Chelauncher sensors"};
            thread.Start();
        }
        void Measure(){
            if(temperatures){
                try{smi=FindNvidia();}catch{}
                foreach(var ns in new[]{@"root\LibreHardwareMonitor",@"root\OpenHardwareMonitor"}){
                    try{ReadSensors(ns,new Sample());wmi=ns;break;}catch{}
                }
            }
            bool gpuAvailable=counters;
            int faults=0;
            while(true){
                var value=new Sample();
                if(gpuAvailable)try{ReadGpu(value);faults=0;}catch{if(++faults>=3)gpuAvailable=false;}
                if(wmi!=null)try{ReadSensors(wmi,value);}catch{}
                if(value.Gpu<0&&smi!=null)try{value.Gpu=ReadNvidia(smi);}catch{}
                hotCount=value.Cpu>=cpuLimit||value.Gpu>=gpuLimit?hotCount+1:0;
                value.Hot=hotCount>=3;
                value.At=DateTime.UtcNow;
                current=value;
                if(!gpuAvailable&&wmi==null&&smi==null)return;
                Thread.Sleep(5000);
            }
        }
    }
}
