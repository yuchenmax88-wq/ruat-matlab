// Native self-test paths in the ordinary Workbench build, with synthetic inputs only.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;

internal sealed partial class Workbench
{
    private Func<Task> testCanvasCopyBeforePublish;

    private static void CopyTestPointer(NativeCanvasHost host,uint node,bool control,bool drag=false)
    {
        var view=host.View.Surface;
        view.Fit();
        var camera=new CanvasViewport();
        camera.Fit(host.Document.Layout.Extent,view.ClientSize);
        var block=host.Document.Layout.Block(node);
        if(block==null||camera.Zoom<.35)throw new InvalidDataException("Selectable native block was not drawn.");
        var point=Point.Round(camera.Screen(new PointF(block.Bounds.Left+block.Bounds.Width/2,
            block.Bounds.Top+block.Bounds.Height/2),view.ClientSize));
        var end=drag?new Point(point.X+15,point.Y+12):point;
        if(!view.ClientRectangle.Contains(point)||!view.ClientRectangle.Contains(end))
            throw new InvalidDataException("The test pointer falls outside the actual Canvas viewport.");
        var down=new IntPtr((point.Y<<16)|(point.X&65535));
        var up=new IntPtr((end.Y<<16)|(end.X&65535));
        NativeCanvasTestMessage(view.Handle,0x201,new IntPtr(control?9:1),down);
        if(drag)NativeCanvasTestMessage(view.Handle,0x200,new IntPtr(control?9:1),up);
        NativeCanvasTestMessage(view.Handle,0x202,new IntPtr(control?8:0),up);
    }

    private static async Task CopyTestWire(NativeCanvasHost host,uint from,uint to,ushort input)
    {
        var inv=CultureInfo.InvariantCulture;
        CanvasTestField(host,"CanvasFromId",from.ToString(inv));CanvasTestField(host,"CanvasOutIndex","0");
        CanvasTestField(host,"CanvasToId",to.ToString(inv));CanvasTestField(host,"CanvasInIndex",input.ToString(inv));
        await CanvasTestEdit(host,"CanvasConnect");
    }

    private static async Task<uint> CopyTestScope(NativeCanvasHost host,string name,string x)
    {
        CanvasTestField(host,"CanvasBlockName",name);CanvasTestField(host,"CanvasBlockKind","scope");
        CanvasTestField(host,"CanvasBlockUnit","V");CanvasTestField(host,"CanvasBlockArgs","");
        CanvasTestField(host,"CanvasBlockX",x);CanvasTestField(host,"CanvasBlockY","272");
        await CanvasTestEdit(host,"CanvasAdd");
        return host.Document.Layout.Source.Nodes.Single(n=>n.Name==name).Id;
    }

    private static string CopyWireKey(CanvasWire wire)
    {return wire.Id+":"+wire.From+":"+wire.Output+":"+wire.To+":"+wire.Input;}

    internal void SelfTestNativeCanvasDuplicate(string output)
    {
        output=Path.GetFullPath(output);
        PlainLocalCanvasPath(Path.Combine(output,"copy-boundary.canvas"),".canvas",false);
        if(Directory.EnumerateFileSystemEntries(output).Any())throw new IOException("Use a new empty local copy-test output directory.");
        ShowInTaskbar=false;Opacity=0;ClientSize=new Size(1420,920);
        Shown+=async (o,e)=>{
            int assertions=0,status=2;
            var log=new List<string>();
            var publish=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            Action<bool,string> proof=(ok,msg)=>{
                if(!ok)throw new InvalidDataException(msg);
                ++assertions;log.Add("PASS "+msg);
            };
            try
            {
                await OpenIndependentCanvas(null);
                var doc=Active;var host=doc.NativeCanvas;var worker=host.Worker;
                CanvasTestField(host,"CanvasStep","0.0001");CanvasTestField(host,"CanvasEnd","1.5");
                CanvasTestField(host,"CanvasSolver","rk4");
                await CanvasTestEdit(host,"CanvasSetTime");await CanvasTestEdit(host,"CanvasSetSolver");
                await BuildNativePidControls(host,proof);
                string original=Path.Combine(output,"original-pid.ruaw");
                proof(await SaveNativeCanvas(doc,host,original,false,()=>false)&&doc.Path==original,
                    "actual blank PID was saved under its own new name before copying");
                byte[] originalBytes=File.ReadAllBytes(original);
                var scene=host.Document.Layout.Source;
                var wires=scene.Wires.Select(CopyWireKey).ToArray();
                var solver=host.Live;
                CanvasLiveButton(solver,"Start").PerformClick();
                await WaitCanvasLive(()=>!solver.InFlight&&solver.Run!=null,"initial real copy-case paused session");
                CanvasLiveButton(solver,"Step").PerformClick();
                await WaitCanvasLive(()=>!solver.InFlight&&solver.Run!=null&&solver.View.Current.Committed==1,
                    "initial real paused trace includes one point");
                long start=host.Document.Revision;
                CopyTestPointer(host,2,false);
                CopyTestPointer(host,3,true,true);
                proof(host.View.Surface.SelectedNodeIds.SequenceEqual(new uint[]{2})&&host.Document.Revision==start,
                    "real Ctrl drag is neither a graph edit nor a selection toggle");
                CopyTestPointer(host,3,true);
                proof(host.View.Surface.SelectedNodeIds.SequenceEqual(new uint[]{2,3})&&host.Document.Revision==start&&
                    solver.Run!=null&&solver.View.Current.Committed==1,
                    "real Ctrl click selects both stable IDs without modifying the draft or Scope");
                await CanvasTestEdit(host,"CanvasDuplicate");
                var copied=host.Document.Layout.Source;
                proof(Object.ReferenceEquals(worker,host.Worker)&&host.Document.Revision==start+1&&copied.Nodes.Count==7&&
                    copied.Wires.Count==6&&copied.Wires.Take(5).Select(CopyWireKey).SequenceEqual(wires)&&
                    CopyWireKey(copied.Wires[5])=="6:6:0:7:0",
                    "one real button transaction copies just the induced 2→3 wire and leaves the five original wires");
                proof(host.View.Surface.SelectedNodeIds.SequenceEqual(new uint[]{6,7})&&
                    host.Document.Layout.Block(6).Node.X==scene.Nodes.Single(n=>n.Id==2).X+48&&
                    host.Document.Layout.Block(6).Node.Y==scene.Nodes.Single(n=>n.Id==2).Y+48&&
                    host.Document.Layout.Block(7).Node.X==scene.Nodes.Single(n=>n.Id==3).X+48&&
                    host.Document.Layout.Block(7).Node.Y==scene.Nodes.Single(n=>n.Id==3).Y+48&&solver.Run==null,
                    "verified copies become the selection at the exact local 48,48 offset and clear only the old accepted run");
                proof(copied.Diagnostic!=null&&copied.Diagnostic.PortNode==6&&
                    (host.Note??"").Contains("[1, 5]")&&(host.Note??"").Contains("[3]"),
                    "actual missing clone driver and both crossing directions are shown, not automatically filled");
                string broken=Path.Combine(output,"must-not-write.ruaw");
                bool denied=false;
                try{await SaveNativeCanvas(doc,host,broken,false,()=>false);}
                catch(InvalidOperationException){denied=true;}
                proof(denied&&!File.Exists(broken)&&File.ReadAllBytes(original).SequenceEqual(originalBytes),
                    "incomplete copy cannot become a compiled project or replace the original");
                var raw=host.Document.LastAccepted;
                string draft=Path.Combine(output,"cut-copy.canvas");
                proof(await SaveNativeCanvas(doc,host,draft,true,()=>false)&&File.ReadAllText(draft,engine.Utf8)==raw,
                    "the broken topology is retained only by an explicit new draft save");
                await CanvasTestEdit(host,"CanvasUndo");
                proof(host.Document.Layout.Source.Nodes.Count==5&&host.Document.Layout.Source.Wires.Count==5,
                    "one Undo removes the entire copy");
                await CanvasTestEdit(host,"CanvasRedo");
                proof(host.Document.Layout.Source.Nodes.Count==7&&host.Document.Layout.Source.Wires.Count==6&&
                    host.Document.Layout.Block(6)!=null&&host.Document.Layout.Block(7)!=null&&
                    CopyWireKey(host.Document.Layout.Source.Wires[5])=="6:6:0:7:0",
                    "one Redo restores the exact copy identities");
                await OpenIndependentCanvas(null);
                var other=Active;var otherHost=other.NativeCanvas;string otherDraft=otherHost.Document.LastAccepted;
                documentTabs.SelectedTab=doc.Page;
                CopyTestPointer(host,2,false);CopyTestPointer(host,3,true);
                proof(host.View.Surface.SelectedNodeIds.SequenceEqual(new uint[]{2,3}),"new selection after visiting the other tab");
                var held=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
                testCanvasCopyBeforePublish=async ()=>{held.TrySetResult(true);await publish.Task;};
                long waiting=host.Document.Revision;
                CanvasTestClick(host,"CanvasDuplicate");
                if(await Task.WhenAny(held.Task,Task.Delay(12000))!=held.Task)
                    throw new TimeoutException("The actual worker did not return a proven copy.");
                proof(host.Document.Busy&&host.Document.Revision==waiting&&host.Document.Layout.Source.Nodes.Count==7&&
                    !TryCloseTab(doc,d=>Departure.Discard),"confirmed worker response is held before host publication and blocks close");
                documentTabs.SelectedTab=other.Page;
                publish.TrySetResult(true);
                await CanvasTestWait(()=>!host.Document.Busy&&host.Document.Revision==waiting+1,"accept only in original owner");
                proof(Active==other&&otherHost.Document.LastAccepted==otherDraft&&otherHost.View.Surface.SelectedNodeCount==0&&
                    host.Document.Layout.Source.Nodes.Count==9,
                    "a late proven transaction commits only in the initiating document, never in its neighbor");
                documentTabs.SelectedTab=doc.Page;
                proof(host.View.Surface.SelectedNodeIds.SequenceEqual(new uint[]{2,3}),
                    "returning after a focus change cannot revive the older visual remap");
                testCanvasCopyBeforePublish=null;
                await CanvasTestEdit(host,"CanvasUndo");
                proof(host.Document.Layout.Source.Nodes.Count==7&&TryCloseTab(other,d=>Departure.Discard),
                    "the accepted inactive copy is exactly one edit and the unrelated tab still closes");
                // Exact reconnects use the existing native manual connection controls, not a raw worker shim.
                await CopyTestWire(host,1,6,0);await CopyTestWire(host,4,6,1);
                uint origProbe=await CopyTestScope(host,"original_control","768");
                uint copyProbe=await CopyTestScope(host,"copy_control","960");
                await CopyTestWire(host,3,origProbe,0);await CopyTestWire(host,7,copyProbe,0);
                var restored=host.Document.Layout.Source;
                proof(restored.Diagnostic==null&&restored.Nodes.Count==9&&restored.Wires.Count==10&&
                    restored.Wires.Take(5).Select(CopyWireKey).SequenceEqual(wires),
                    "explicit valid reconnects enable both measured controller outputs without replacing the original feedback");
                string guard=Path.Combine(output,"existing.ruaw");CanvasTestNewText(guard,"no overwrite");
                denied=false;
                try{await SaveNativeCanvas(doc,host,guard,false,()=>false);}
                catch(InvalidDataException){denied=true;}
                proof(denied&&File.ReadAllText(guard,engine.Utf8)=="no overwrite","real compiled Save As refuses an existing target");
                string file=Path.Combine(output,"copied-pid.ruaw");
                proof(await SaveNativeCanvas(doc,host,file,false,()=>false)&&doc.Path==file&&host.Document.CanUseFrozenProject&&
                    File.ReadAllBytes(original).SequenceEqual(originalBytes),
                    "explicit new .ruaw publication reopens its matching copy and leaves the source bytes unchanged");
                await RunProject(Path.Combine(output,"native-waves"));
                proof(doc.RunReport!=null,"normal Workbench computes the reconnected copied graph");
                status=0;
            }
            catch(Exception ex){log.Add(ex.ToString());}
            finally
            {
                testCanvasCopyBeforePublish=null;publish.TrySetResult(true);
                CanvasTestNewText(Path.Combine(output,"duplicate-native.txt"),String.Join("\n",new[]{"Assertions: "+assertions}.Concat(log))+"\n");
                foreach(var tab in documents.ToArray())if(tab.NativeCanvas!=null)RetireNativeCanvas(tab);
                Program.ExitCode=status;Close();
            }
        };
    }

    internal void SelfTestNativeCanvasDuplicateReopen(string dataName,string expectedWave,string output)
    {
        string data=PlainLocalCanvasPath(dataName,".ruaw",true);
        string wavePath=PlainLocalCanvasPath(expectedWave,".csv",true);
        output=Path.GetFullPath(output);
        PlainLocalCanvasPath(Path.Combine(output,"copy-reopen-boundary.canvas"),".canvas",false);
        if(!String.Equals(Path.GetDirectoryName(data),output,StringComparison.OrdinalIgnoreCase)||
            Directory.EnumerateFileSystemEntries(output).Count()!=1||new FileInfo(wavePath).Length>4*1024*1024)
            throw new IOException("The synthetic new directory must contain only its relocated project.");
        ShowInTaskbar=false;Opacity=0;ClientSize=new Size(1420,920);
        Shown+=async(o,e)=>{
            int assertions=0,status=2;var log=new List<string>();
            Action<bool,string> proof=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);++assertions;log.Add("PASS "+msg);};
            try
            {
                var before=File.ReadAllBytes(data);
                await OpenWorkbenchInput(data);
                var doc=Active;await EnterProjectCanvas(doc);var host=doc.NativeCanvas;
                proof(host!=null&&host.Document.CanUseFrozenProject&&doc.Path==data,
                    "fresh Workbench opens only the moved compiled copy as a matching editable Canvas");
                var scene=host.Document.Layout.Source;
                proof(scene.Nodes.Count==9&&scene.Wires.Count==10&&scene.Diagnostic==null&&
                    scene.Nodes.Single(n=>n.Name=="error_copy").Id==6&&scene.Nodes.Single(n=>n.Name=="controller_copy").Id==7&&
                    scene.Wires.Any(w=>CopyWireKey(w)=="6:6:0:7:0"),"stable copied nodes and internal wire survive independent reopen");
                var waves=Path.Combine(output,"native-waves");
                await RunProject(waves);
                proof(doc.RunReport!=null&&File.ReadAllBytes(Path.Combine(waves,"waveforms.csv")).SequenceEqual(File.ReadAllBytes(wavePath)),
                    "fresh native process reproduces the entire copied graph waveform");
                proof(TryCloseTab(doc,d=>Departure.Cancel)&&File.ReadAllBytes(data).SequenceEqual(before),
                    "closing the clean relocated copy does not write it");
                status=0;
            }
            catch(Exception ex){log.Add(ex.ToString());}
            finally
            {
                CanvasTestNewText(Path.Combine(output,"duplicate-reopened.txt"),String.Join("\n",new[]{"Assertions: "+assertions}.Concat(log))+"\n");
                foreach(var tab in documents.ToArray())if(tab.NativeCanvas!=null)RetireNativeCanvas(tab);
                Program.ExitCode=status;Close();
            }
        };
    }
}
