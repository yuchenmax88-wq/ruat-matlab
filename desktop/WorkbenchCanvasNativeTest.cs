
using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    [DllImport("user32.dll",EntryPoint="SendMessageW")]
    private static extern IntPtr NativeCanvasTestMessage(IntPtr window,uint message,IntPtr wParam,IntPtr lParam);

    private static T CanvasTestControl<T>(NativeCanvasHost h,string name) where T:Control
    {
        return h.View.Controls.Find(name,true).Cast<T>().Single();
    }
    private static void CanvasTestField(NativeCanvasHost h,string name,string value)
    {CanvasTestControl<TextBox>(h,name).Text=value;}
    private static void CanvasTestClick(NativeCanvasHost h,string name)
    {
        var b=CanvasTestControl<Button>(h,name);
        if(!b.Enabled)throw new InvalidOperationException("Canvas UI control disabled: "+name);
        b.PerformClick();
    }
    private static async Task CanvasTestWait(Func<bool> condition,string step)
    {
        var until=DateTime.UtcNow.AddSeconds(8);
        while(!condition()&&DateTime.UtcNow<until)await Task.Delay(12);
        if(!condition())throw new TimeoutException("Native canvas action not acknowledged: "+step);
    }
    private static async Task CanvasTestEdit(NativeCanvasHost h,string control)
    {
        long before=h.Document.Revision;
        CanvasTestClick(h,control);
        await CanvasTestWait(()=>h.Document.Revision!=before&&!h.Document.Busy,control+" / "+h.Note);
    }
    private static void CanvasTestSend(CanvasPanel panel,uint msg,Point p,bool pressed)
    {
        if(!panel.ClientRectangle.Contains(p))throw new InvalidDataException("Synthetic pointer outside its native canvas.");
        int coords=(p.Y<<16)|(p.X&65535);
        NativeCanvasTestMessage(panel.Handle,msg,pressed?new IntPtr(1):IntPtr.Zero,new IntPtr(coords));
    }
    private static void CanvasTestGesture(NativeCanvasHost h,PointF a,PointF b)
    {
        var panel=h.View.Surface;
        panel.Fit();
        var viewport=new CanvasViewport();
        viewport.Fit(h.Document.Layout.Extent,panel.ClientSize);
        if(viewport.Zoom<.35)throw new InvalidDataException("Synthetic pointer fixture is too small for verified handles.");
        var from=Point.Round(viewport.Screen(a,panel.ClientSize));
        var to=Point.Round(viewport.Screen(b,panel.ClientSize));
        CanvasTestSend(panel,0x201,from,true);
        CanvasTestSend(panel,0x200,to,true);
        CanvasTestSend(panel,0x202,to,false);
    }
    private static async Task CanvasTestDrag(NativeCanvasHost h,PointF a,PointF b)
    {
        long rev=h.Document.Revision;
        CanvasTestGesture(h,a,b);
        await CanvasTestWait(()=>h.Document.Revision!=rev&&!h.Document.Busy,"native pointer drag / "+h.Note);
    }
    private void CanvasTestNewText(string path,string contents)
    {
        byte[] raw=engine.Utf8.GetBytes(contents);
        using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None))
        {file.Write(raw,0,raw.Length);file.Flush(true);}
    }
    private static async Task CanvasTestWire(NativeCanvasHost h,uint from,ushort output,uint to,ushort input)
    {
        var scene=h.Document.Layout;
        var a=scene.Block(from).Ports.Single(p=>p.Known&&p.Side==CanvasPortSide.Output&&p.Index==output);
        var b=scene.Block(to).Ports.Single(p=>p.Known&&p.Side==CanvasPortSide.Input&&p.Index==input);
        await CanvasTestDrag(h,a.At,b.At);
    }
    private static async Task BuildNativePidControls(NativeCanvasHost h,Action<bool,string> check)
    {
        string[][] blocks={
            new[]{"target","step","V","0.2 0 1"},new[]{"error","sum","V","+-"},
            new[]{"controller","pid","V","V 4.625 4.5 0.09375 0.25 -100 100"},
            new[]{"plant","transfer","V","V 1 1,1"},new[]{"output","scope","V",""}
        };
        for(int i=0;i<blocks.Length;i++)
        {
            CanvasTestField(h,"CanvasBlockName",blocks[i][0]);CanvasTestField(h,"CanvasBlockKind",blocks[i][1]);
            CanvasTestField(h,"CanvasBlockUnit",blocks[i][2]);CanvasTestField(h,"CanvasBlockArgs",blocks[i][3]);
            CanvasTestField(h,"CanvasBlockX",(192*i).ToString(CultureInfo.InvariantCulture));CanvasTestField(h,"CanvasBlockY","96");
            await CanvasTestEdit(h,"CanvasAdd");
            check(h.Document.Layout.Source.Nodes.Count==i+1,"add block through the native window "+i);
        }
        check(h.Document.Layout.Block(1).Ports.Any(p=>p.Known&&p.Side==CanvasPortSide.Output)&&
            h.Document.Layout.Block(2).Ports.Count(p=>p.Known&&p.Side==CanvasPortSide.Input)==2,
            "Rust verified actual ports before graph is fully wired");
        await CanvasTestWire(h,1,0,2,0);
        check(h.Document.Layout.Source.Wires.Count==1,"first real pointer connection committed");
        var missing=h.Document.Layout.Block(3).Ports.Single(p=>p.Side==CanvasPortSide.Input&&p.Index==0);
        check(missing.Known&&missing.Diagnostic&&h.Document.Layout.Source.Diagnostic.Message.StartsWith(
            "G_MISSING unconnected input controller.0",StringComparison.Ordinal),
            "the next Rust missing-input diagnostic marks a real declared target");
        await CanvasTestWire(h,2,0,3,0);
        check(h.Document.Layout.Source.Wires.Count==2,"dragging repairs the actual diagnosed known input");
        await CanvasTestWire(h,3,0,4,0);
        await CanvasTestWire(h,4,0,5,0);
        await CanvasTestWire(h,4,0,2,1);
        check(h.Document.Layout.Source.Wires.Count==5&&h.Document.Layout.Source.Diagnostic==null,"five real output to input pointer connections, including feedback");
    }

    internal void SelfTestNativeCanvas(string output)
    {
        output=Path.GetFullPath(output);
        PlainLocalCanvasPath(Path.Combine(output,"output-boundary.canvas"),".canvas",false);
        if(Directory.EnumerateFileSystemEntries(output).Any())
            throw new InvalidDataException("Isolated canvas testing needs an empty local output directory.");
        ShowInTaskbar=false;Opacity=0;ClientSize=new Size(1420,920);
        Shown+=async (sender,eventArgs)=>{
            int status=2,checks=0;
            var log=new System.Collections.Generic.List<string>();
            Action<bool,string> check=(ok,what)=>{
                if(!ok)throw new InvalidDataException(what);
                checks++;log.Add("PASS "+what);
            };
            try
            {
                await OpenIndependentCanvas(null);
                var a=Active;var h=a.NativeCanvas;
                check(documentTabs.TabCount==1&&a.Path==null&&h.View.Parent.Parent.Parent==a.Page&&
                    h.Document.Layout.Source.Nodes.Count==0&&h.Document.Layout.Source.Wires.Count==0,"real same-window zero-node tab");
                long blankRevision=h.Document.Revision;
                CanvasTestField(h,"CanvasFromId","mistyped");
                CanvasTestField(h,"CanvasOutIndex","20");
                CanvasTestField(h,"CanvasToId","2");
                CanvasTestField(h,"CanvasInIndex","invalid");
                CanvasTestField(h,"CanvasBlockName","keep-other-form");
                CanvasTestClick(h,"CanvasClearManualConnection");
                check(h.Document.Revision==blankRevision&&h.Document.Layout.Source.Wires.Count==0&&
                    CanvasTestControl<TextBox>(h,"CanvasFromId").Text==""&&CanvasTestControl<TextBox>(h,"CanvasOutIndex").Text=="0"&&
                    CanvasTestControl<TextBox>(h,"CanvasToId").Text==""&&CanvasTestControl<TextBox>(h,"CanvasInIndex").Text=="0"&&
                    h.View.HasUnappliedInputs&&CanvasTestControl<TextBox>(h,"CanvasBlockName").Text=="keep-other-form",
                    "reset erroneous manual wiring without any edit or loss of another form");
                CanvasTestClick(h,"CanvasClearBlock");
                check(!h.View.HasUnappliedInputs&&CanvasTestControl<Button>(h,"CanvasSaveDraft").Enabled,
                    "all explicitly cleared unapplied fields do not impede draft Save As");
                CanvasTestField(h,"CanvasStep","0.0001");CanvasTestField(h,"CanvasEnd","1.5");
                CanvasTestField(h,"CanvasSolver","rk4");
                await CanvasTestEdit(h,"CanvasSetTime");
                check(h.View.HasUnappliedInputs,"unrelated pending solver text survived time ACK");
                await CanvasTestEdit(h,"CanvasSetSolver");
                check(!h.View.HasUnappliedInputs,"only accepted fields were cleared");
                await BuildNativePidControls(h,check);
                var block=h.Document.Layout.Block(4);int y=block.Node.Y;
                var center=new PointF(block.Bounds.Left+block.Bounds.Width/2,block.Bounds.Top+block.Bounds.Height/2);
                await CanvasTestDrag(h,center,new PointF(center.X,center.Y+85));
                int moved=h.Document.Layout.Block(4).Node.Y;
                check(moved!=y&&h.Document.Layout.Source.Wires.Count==5,"drag moves one placed block but not its connection identities");
                await CanvasTestEdit(h,"CanvasUndo");
                check(h.Document.Layout.Block(4).Node.Y==y,"undo restores native drag");
                await CanvasTestEdit(h,"CanvasRedo");
                check(h.Document.Layout.Block(4).Node.Y==moved,"redo restores native drag");
                string archive=Path.Combine(output,"闭环 PID.ruaw");
                check(await SaveNativeCanvas(a,h,archive,false,()=>false)&&a.Path==archive&&h.Document.CanUseFrozenProject,
                    "saved fresh .ruaw and independently reopened same matched tab");
                check(a.Editor.ReadOnly&&h.SavedSourcePage.Parent==h.Pages&&!SupportsGainProperties(a)&&
                    !CanStageCell(a)&&!OpenCompletion(a)&&!debugStart.Enabled,"saved mirror read-only and no old bypass");
                await RunProject(Path.Combine(output,"native-waves"));
                check(a.RunReport!=null,"saved actual project ran through native Workbench");
                string sourceBefore=File.ReadAllText(archive,engine.Utf8);
                bool refusedOverwrite=false;
                try{await SaveNativeCanvas(a,h,archive,false,()=>false);}catch(InvalidDataException){refusedOverwrite=true;}
                check(refusedOverwrite&&File.ReadAllText(archive,engine.Utf8)==sourceBefore,
                    "actual host Save As refuses an existing project and preserves the original bytes");
                long oldToken=h.Document.ViewToken;
                CanvasTestField(h,"CanvasFromId","4");CanvasTestField(h,"CanvasOutIndex","0");
                CanvasTestField(h,"CanvasToId","2");CanvasTestField(h,"CanvasInIndex","20");
                await CanvasTestEdit(h,"CanvasConnect");
                check(h.Document.Layout.Source.Diagnostic!=null&&h.Document.Layout.Source.Wires.Count==6&&!run.Enabled,
                    "explicit bad port is editable draft only and cannot run old frozen model");
                var invalidLayout=h.Document.Layout;
                var invalid=invalidLayout.Block(2).Ports.Single(p=>p.Side==CanvasPortSide.Input&&p.Index==20);
                check(!invalid.Known&&invalid.Diagnostic,"bad index 20 stays a diagnostic placeholder, never a real handle");
                var sourcePort=invalidLayout.Block(4).Ports.Single(p=>p.Side==CanvasPortSide.Output&&p.Index==0&&p.Known);
                int accidental=0;
                Action<CanvasEditorIntent> observer=i=>{if(i.Kind==CanvasEditorIntentKind.Connect)accidental++;};
                long badRevision=h.Document.Revision;
                h.View.Intent+=observer;
                try{CanvasTestGesture(h,sourcePort.At,invalid.At);}
                finally{h.View.Intent-=observer;}
                check(accidental==0&&h.Document.Revision==badRevision&&h.Document.Layout.Source.Wires.Count==6,
                    "actual pointer to unknown index 20 emits no connection");
                string bad=Path.Combine(output,"坏端口.canvas");
                check(await SaveNativeCanvas(a,h,bad,true,()=>false)&&!NativeCanvasUnsaved(a)&&
                    NeedsCanvasDeparture(a)&&!LegacyFrozenProjectAvailable(a)&&File.ReadAllText(archive,engine.Utf8)==sourceBefore,
                    "independent draft saved, original not republished or overwritten");
                var op=h.Document.Begin(h.Document.ViewToken);
                check(op!=null&&!TryCloseTab(a,d=>Departure.Discard),"pending ticket blocks native close");
                h.Document.Finish(op);
                check(!TryCloseTab(a,d=>Departure.Cancel),"explicit Cancel preserves associated unpublished canvas");
                string stable=h.Document.LastAccepted;
                await HandleCanvasIntent(a,h,new CanvasEditorIntent(oldToken,CanvasEditorIntentKind.Undo));
                check(h.Document.LastAccepted==stable,"stale render token cannot undo newer draft");
                await OpenIndependentCanvas(bad);
                var b=Active;
                check(b!=a&&b.NativeCanvas.Document.Origin==NativeCanvasOrigin.IndependentDraft&&
                    b.NativeCanvas.Document.LastAccepted==stable&&b.NativeCanvas.Document.Layout.Source.Diagnostic!=null,
                    "reopen structural invalid .canvas in its own native tab");
                CanvasTestField(b.NativeCanvas,"CanvasBlockName","unapplied-name");
                check(!TryCloseTab(b,d=>Departure.Cancel)&&b.NativeCanvas.View.HasUnappliedInputs,"pending form data protected on close");
                check(!CloseAllDocuments(d=>d==b?Departure.Cancel:Departure.Discard)&&documents.Contains(a)&&documents.Contains(b),
                    "all-window Cancel leaves both owners untouched");
                await HandleCanvasIntent(a,h,new CanvasEditorIntent(h.Document.ViewToken,CanvasEditorIntentKind.Undo));
                check(h.Document.LastAccepted==stable,"an inactive document cannot receive a stale visible editor intent");
                b.NativeCanvas.Worker.Dispose();
                check(b.NativeCanvas.Document.LastAccepted==stable,"worker death does not replace confirmed draft");
                string second=Path.Combine(output,"确认副本.canvas");
                check(await SaveNativeCanvas(b,b.NativeCanvas,second,true,()=>false)&&File.ReadAllText(second,engine.Utf8)==stable,
                    "last accepted structural draft saved after worker death");
                check(TryCloseTab(b,d=>Departure.Discard)&&File.Exists(second)&&File.Exists(bad),"discard removes tab only, not either saved draft");
                check(TryCloseTab(a,d=>Departure.Discard)&&File.ReadAllText(archive,engine.Utf8)==sourceBefore,"closing original Canvas never removes frozen engineering project");
                await OpenProject(archive,null,false);
                check(Active.NativeCanvas==null&&!Active.Editor.ReadOnly&&SupportsGainProperties(Active),
                    "normal legacy editing works after Canvas closes");
                string renamed=Path.Combine(output,"伪装.canvas");
                CanvasTestNewText(renamed,"ruat-graph 1\ntime 0.25 0.75\nblock x constant V 1\n");
                bool reject=false;
                try{await OpenIndependentCanvas(renamed);}catch(InvalidDataException){reject=true;}
                check(reject,"renamed .graph rejected before native Canvas load");
                status=0;
            }
            catch(Exception ex){log.Add(ex.ToString());}
            finally
            {
                CanvasTestNewText(Path.Combine(output,"native-canvas-evidence.txt"),String.Join("\n",new[]{"Assertions: "+checks}.Concat(log))+"\n");
                // This is only the isolated self-test teardown. Suppress no normal close checks.
                foreach(var doc in documents.ToArray())if(doc.NativeCanvas!=null)RetireNativeCanvas(doc);
                Program.ExitCode=status;Close();
            }
        };
    }

    internal void SelfTestNativeCanvasReopen(string movedProject,string expectedWave,string output)
    {
        string moved=PlainLocalCanvasPath(movedProject,".ruaw",true);
        output=Path.GetFullPath(output);
        PlainLocalCanvasPath(Path.Combine(output,"reopen-boundary.canvas"),".canvas",false);
        if(!String.Equals(Path.GetDirectoryName(moved),output,StringComparison.OrdinalIgnoreCase)||
            Directory.EnumerateFileSystemEntries(output).Count()!=1)
            throw new InvalidDataException("The isolated reopen directory must contain only its relocated project.");
        expectedWave=PlainLocalCanvasPath(expectedWave,".csv",true);
        var waveInfo=new FileInfo(expectedWave);
        if(waveInfo.Length<=0||waveInfo.Length>2*1024*1024)
            throw new InvalidDataException("The isolated comparison wave file is not within budget.");
        ShowInTaskbar=false;Opacity=0;ClientSize=new Size(1420,920);
        Shown+=async (sender,eventArgs)=>{
            int status=2,checks=0;
            var log=new System.Collections.Generic.List<string>();
            Action<bool,string> check=(ok,what)=>{
                if(!ok)throw new InvalidDataException(what);
                checks++;log.Add("PASS "+what);
            };
            try
            {
                var before=new FileInfo(moved);
                if(before.Length<=0||before.Length>NativeCanvasDocument.EnvelopeLimit)
                    throw new InvalidDataException("The isolated archive is not within budget.");
                var original=File.ReadAllBytes(moved);
                await OpenWorkbenchInput(moved);
                var doc=Active;
                check(doc.Path==moved&&doc.NativeCanvas==null&&nativeCanvasOpen.Enabled,
                    "new process uses the ordinary project opening route on the relocated file");
                await EnterProjectCanvas(doc);
                var host=doc.NativeCanvas;
                check(host!=null&&host.Document.CanUseFrozenProject&&!NeedsCanvasDeparture(doc),
                    "native Canvas independently matches the relocated engineering project");
                var geometry=host.Document.Layout;
                var scene=geometry.Source;
                check(scene.Nodes.Count==5&&scene.Wires.Count==5&&scene.Diagnostic==null,
                    "five real blocks and five wires including feedback reopen");
                check(scene.Nodes.OrderBy(n=>n.Id).Select(n=>n.Id+":"+n.Name).SequenceEqual(
                    new[]{"1:target","2:error","3:controller","4:plant","5:output"}),
                    "stable block identities reopen");
                check(geometry.Block(4).Node.X==576&&geometry.Block(4).Node.Y==176&&geometry.Block(1).Node.Y==96,
                    "dragged coordinates reopen rather than a reconstructed auto-layout");
                check(scene.Wires.OrderBy(w=>w.Id).Select(w=>w.Id+":"+w.From+":"+w.Output+":"+w.To+":"+w.Input)
                    .SequenceEqual(new[]{"1:1:0:2:0","2:2:0:3:0","3:3:0:4:0","4:4:0:5:0","5:4:0:2:1"}),
                    "exact connection and port identities reopen");
                string draft=host.Document.LastAccepted;
                check(draft.Contains("time 0.0001 1.5\nsolver rk4\n")&&
                    draft.Contains("controller pid V V 4.625 4.5 0.09375 0.25 -100 100")&&
                    draft.Contains("target step V 0.2 0 1")&&draft.Contains("plant transfer V V 1 1,1"),
                    "time, solver, source step, PID fields and plant reopen");
                string result=Path.Combine(output,"waves");
                await RunProject(result);
                check(doc.RunReport!=null&&File.ReadAllBytes(Path.Combine(result,"waveforms.csv")).SequenceEqual(File.ReadAllBytes(expectedWave)),
                    "normal native Run exactly reproduces the first process and strict CLI wave");
                check(TryCloseTab(doc,d=>Departure.Cancel)&&original.SequenceEqual(File.ReadAllBytes(moved)),
                    "clean close preserves the exact relocated file");
                status=0;
            }
            catch(Exception ex){log.Add(ex.ToString());}
            finally
            {
                CanvasTestNewText(Path.Combine(output,"relocated-checks.txt"),String.Join("\n",new[]{"Assertions: "+checks}.Concat(log))+"\n");
                foreach(var doc in documents.ToArray())if(doc.NativeCanvas!=null)RetireNativeCanvas(doc);
                Program.ExitCode=status;Close();
            }
        };
    }
}
