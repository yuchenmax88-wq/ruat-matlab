using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitNativeDebug()
    {
        for(int i=0;i<240&&busy;i++)await Task.Delay(50);
        if(busy)throw new TimeoutException("Native debugger did not finish its UI action.");
    }

    private int DebugIndex()
    {
        return (int)JsonView.Map(liveDebug.Frame["boundary"])["index"];
    }

    internal void SelfTestDebug(string first,string second,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int exit=2,n=0;string error=null;
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);n++;};
            try
            {
                byte[] aInput=File.ReadAllBytes(first),bInput=File.ReadAllBytes(second);
                await OpenProject(first,null,false);var a=Active;
                await OpenProject(second,null,false);var b=Active;
                documentTabs.SelectedTab=a.Page;
                resultPages.SelectedTab=debugPage;
                debugStart.PerformClick();
                await WaitNativeDebug();
                test(liveDebug!=null&&liveDebug.Status=="paused"&&liveDebug.Frame["boundary"]==null&&a.RunReport==null,
                    "Starting a real native session does not compute or replay any waveform.");
                var firstSession=liveDebug;
                debugStep.PerformClick();await WaitNativeDebug();
                test(DebugIndex()==0&&(string)JsonView.Map(liveDebug.Frame["boundary"])["time_s"]=="0"&&
                    debugText.Text.Contains("voltage = 0 V")&&liveDebug.Status=="paused",
                    "First actual step commits t=0 and shows a scope value/unit.");
                debugStep.PerformClick();await WaitNativeDebug();
                test(DebugIndex()==1&&liveDebug.Frame["boundary"]!=null&&liveDebug.Status=="paused",
                    "Second actual step commits exactly one additional boundary.");
                bool requested=false;
                EventHandler pauseAtNextBatch=(o,args)=>{
                    if(!requested&&liveDebug==firstSession&&debugPause.Enabled&&liveDebug.Continuing&&
                        liveDebug.Status=="running"&&DebugIndex()>1)
                    {
                        requested=true;debugPause.PerformClick();
                    }
                };
                debugText.TextChanged+=pauseAtNextBatch;
                try{debugContinue.PerformClick();await WaitNativeDebug();}
                finally{debugText.TextChanged-=pauseAtNextBatch;}
                int paused=DebugIndex();
                test(requested&&paused>1&&paused<30&&liveDebug.Status=="paused"&&liveDebug==firstSession,
                    "Continue commits a real batch and Pause stops at a boundary in the same worker.");
                await Task.Delay(100);
                test(DebugIndex()==paused&&liveDebug.Status=="paused","A paused worker does not progress by waiting.");
                documentTabs.SelectedTab=b.Page;
                test(!debugStart.Enabled&&!debugStep.Enabled&&debugText.Text.Contains("different tab")&&!debugText.Text.Contains("voltage ="),
                    "Another tab cannot see or step A's scopes.");
                test(GraphValue(await RunProject(null))==6.0&&b.View!=null&&liveDebug==firstSession&&DebugIndex()==paused,
                    "An explicit B run leaves A's debugger untouched.");
                documentTabs.SelectedTab=a.Page;
                debugStep.PerformClick();await WaitNativeDebug();
                test(DebugIndex()==paused+1&&liveDebug==firstSession,"Step after Pause resumes the unchanged runtime cursor.");
                debugContinue.PerformClick();await WaitNativeDebug();
                test(liveDebug==firstSession&&liveDebug.Status=="finished"&&DebugIndex()==30&&
                    Convert.ToInt32(liveDebug.Frame["event_count"],CultureInfo.InvariantCulture)==8,
                    "Continuation finishes the mixed-clock BDF2 run with all eight real events.");
                var saved=Path.Combine(Path.GetDirectoryName(evidence),"fresh-cli");
                await RunProject(saved);
                var csv=File.ReadAllLines(Path.Combine(saved,"waveforms.csv"));
                var header=csv[0].Split(',');
                test(csv.Length==32&&header.Length==4,"Independent regular CLI export records all 31 committed boundaries.");
                for(int i=0;i<31;i++){
                    var frame=JsonView.Parse(await firstSession.Worker.Send("sample "+i.ToString(CultureInfo.InvariantCulture)));
                    var row=csv[i+1].Split(',');
                    var actual=JsonView.List(frame["scopes"]);
                    if((string)frame["time_s"]!=row[0]||actual.Count!=3)throw new InvalidDataException("Different committed time at "+i);
                    for(int c=0;c<actual.Count;c++){
                        var read=JsonView.Map(actual[c]);
                        if((string)read["value"]!=row[c+1]||
                            (string)read["name"]+"_"+(string)read["unit"]!=header[c+1])
                            throw new InvalidDataException("Different committed scope at "+i+","+c);
                    }
                }
                var final=JsonView.List(liveDebug.Frame["scopes"]);
                var voltage=final.Cast<object>().Select(JsonView.Map).First(x=>(string)x["name"]=="voltage");
                var integral=final.Cast<object>().Select(JsonView.Map).First(x=>(string)x["name"]=="held_integral");
                test(Math.Abs(Double.Parse((string)voltage["value"],CultureInfo.InvariantCulture)-.1)<1e-11&&
                    Math.Abs(Double.Parse((string)integral["value"],CultureInfo.InvariantCulture)-.68)<1e-11,
                    "Fresh CLI parity covers every time/value; analytic final scopes agree independently.");
                debugStart.PerformClick();await WaitNativeDebug();
                debugContinue.PerformClick();
                ReplaceForTabTest(a,"solver bdf2","solver rk4");
                test(liveDebug==null&&a.Dirty,"Changing source discards the in-flight solver, not just its display.");
                undoTabButton.PerformClick();
                await WaitNativeDebug();
                test(!a.Dirty&&liveDebug==null,"Undo does not restore a stale worker.");
                ReplaceForTabTest(a,"solver bdf2","solver rk4");
                debugStart.PerformClick();await WaitNativeDebug();
                test(a.Dirty&&liveDebug.Status=="paused"&&liveDebug.Frame["boundary"]==null&&!run.Enabled,
                    "A valid unsaved graph draft may start a new debugger without saving or enabling normal Run.");
                debugStep.PerformClick();await WaitNativeDebug();
                test(DebugIndex()==0&&liveDebug!=firstSession,"New draft starts genuine t=0, not playback of a prior run.");
                using(var launched=System.Diagnostics.Process.GetProcessById(liveDebug.Worker.ProcessId))
                {
                    debugContinue.PerformClick();debugStop.PerformClick();await WaitNativeDebug();
                    bool exited=await Task.Run(()=>launched.WaitForExit(3000));
                    test(exited&&liveDebug==null&&debugText.Text.Contains("Stopped"),"Stop actually terminates its own worker and discards the run.");
                }
                undoTabButton.PerformClick();
                ReplaceForTabTest(a,"ruat-graph 1","ruat 1");
                debugStart.PerformClick();await WaitNativeDebug();
                test(liveDebug==null&&debugText.Text.Contains("G_VERSION")&&a.Dirty,
                    "An unsupported dirty source reports the real Rust error and starts no session.");
                undoTabButton.PerformClick();
                debugStart.PerformClick();await WaitNativeDebug();
                test(TryCloseTab(a,d=>Departure.Cancel)&&liveDebug==null&&Active==b&&GraphValue(b.RunReport)==6.0,
                    "Closing a clean owner terminates its paused worker without modifying B.");
                test(aInput.SequenceEqual(File.ReadAllBytes(first))&&bInput.SequenceEqual(File.ReadAllBytes(second)),
                    "Original source inputs unchanged.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{
                    using(var file=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(file,engine.Utf8))
                        writer.WriteLine(error??("PASS native debugger assertions: "+n));
                }catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}

