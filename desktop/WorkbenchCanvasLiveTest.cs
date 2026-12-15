// Isolated QA route in the normal Workbench executable. All product handlers are unchanged by the test.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private static async Task WaitCanvasLive(Func<bool> check,string description,int milliseconds=10000)
    {
        DateTime until=DateTime.UtcNow.AddMilliseconds(milliseconds);
        while(!check())
        {
            if(DateTime.UtcNow>until)throw new TimeoutException(description);
            await Task.Delay(12);
        }
    }
    private static Button CanvasLiveButton(NativeCanvasLive l,string action)
    {return (Button)l.View.Controls.Find("CanvasScope"+action,true).Single();}

    private static bool LivePaintNear(Bitmap bitmap,int x,int y,Color color)
    {
        for(int oy=-2;oy<=2;oy++)for(int ox=-1;ox<=1;ox++)
        {
            int px=x+ox,py=y+oy;
            if(px<0||px>=bitmap.Width||py<0||py>=bitmap.Height)continue;
            var actual=bitmap.GetPixel(px,py);
            if(Math.Abs(actual.R-color.R)<=13&&Math.Abs(actual.G-color.G)<=13&&Math.Abs(actual.B-color.B)<=13)return true;
        }
        return false;
    }

    private string VerifyActuallyPaintedLive(NativeCanvasLive l,string dir)
    {
        var plot=l.View.Plot;var visible=l.View.Current;
        if(!CanvasScopePaneSelected()||
            !l.View.Visible||!plot.Visible||l.PageBody.Parent!=nativeLiveResults||
            plot.ClientSize.Width<130||plot.ClientSize.Height<58||
            visible.State!=CanvasScopeState.Running||visible.Committed>=15001||visible.SampleCount<2)
            throw new InvalidDataException("Actual default same-window Scope not visible, not sized to paint, or not a live prefix.");
        using(var image=new Bitmap(plot.ClientSize.Width,plot.ClientSize.Height))
        {
            plot.DrawToBitmap(image,new Rectangle(0,0,image.Width,image.Height));
            var area=plot.PaintedArea;
            if(area.Width<36||area.Height<14)throw new InvalidDataException("Real OnPaint did not construct the waveform rectangle.");
            double low=visible.Sample(0).Value,high=low;
            for(int i=1;i<visible.SampleCount;i++){low=Math.Min(low,visible.Sample(i).Value);high=Math.Max(high,visible.Sample(i).Value);}
            double t0=visible.Sample(0).Time,end=visible.Sample(visible.SampleCount-1).Time;
            int trace=0,axes=0,windowCount=15;
            for(int i=1;i<=windowCount;i++)
            {
                int x=area.Left+(int)Math.Round(area.Width*i/(windowCount+1.0));
                double time=t0+(end-t0)*((x-area.Left)/(double)area.Width);
                int right=1;
                while(right<visible.SampleCount-1&&visible.Sample(right).Time<time)right++;
                var a=visible.Sample(right-1);var b=visible.Sample(right);
                double fraction=(time-a.Time)/(b.Time-a.Time);
                double predicted=a.Value+(b.Value-a.Value)*fraction;
                int y=area.Bottom-(int)Math.Round(area.Height*(low==high?0.5:(predicted-low)/(high-low)));
                if(LivePaintNear(image,x,y,plot.TraceInk))trace++;
                if(LivePaintNear(image,x,area.Top,SystemColors.ControlDark))axes++;
            }
            if(trace<12||axes<8)throw new InvalidDataException("Actual raster has no independently located live polyline or axis.");
            using(var file=new FileStream(Path.Combine(dir,"default-live-scope.png"),FileMode.CreateNew,FileAccess.Write,FileShare.None))
            {image.Save(file,ImageFormat.Png);file.Flush(true);}
            return "default form "+ClientSize.Width+"x"+ClientSize.Height+", plot "+plot.ClientSize.Width+"x"+plot.ClientSize.Height+
                ", actual rectangle "+area.Width+"x"+area.Height+", confirmed "+visible.Committed+", trace pixels "+trace+"/15, axis "+axes+"/15";
        }
    }

    internal void SelfTestNativeCanvasLive(string mixed,string output)
    {
        mixed=PlainLocalCanvasPath(mixed,".ruaw",true);
        output=Path.GetFullPath(output);
        PlainLocalCanvasPath(Path.Combine(output,"boundary.canvas"),".canvas",false);
        if(Directory.EnumerateFileSystemEntries(output).Any())throw new IOException("New synthetic result directory required.");
        // Do not enlarge the window or change split/preferences for paint proof.
        ShowInTaskbar=false;Opacity=0;
        Shown+=async (sender,e)=>{
            int count=0;var report=new List<string>();
            Action<bool,string> pass=(ok,what)=>{if(!ok)throw new InvalidDataException(what);count++;report.Add("PASS "+what);};
            try
            {
                await OpenIndependentCanvas(null);
                var d=Active;
                var h=d.NativeCanvas;var l=h.Live;
                pass(d.Path==null&&h.View.Parent.Parent.Parent==d.Page&&h.Document.Layout.Source.Nodes.Count==0&&
                    h.Document.Layout.Source.Wires.Count==0,"actual Live Scope starts from a new empty Canvas in the normal Workbench");
                CanvasTestField(h,"CanvasStep","0.0001");CanvasTestField(h,"CanvasEnd","1.5");
                CanvasTestField(h,"CanvasSolver","rk4");
                await CanvasTestEdit(h,"CanvasSetTime");
                await CanvasTestEdit(h,"CanvasSetSolver");
                await BuildNativePidControls(h,pass);
                string pid=Path.Combine(output,"pid-from-native-blank.ruaw");
                var worker=h.Worker;
                pass(await SaveNativeCanvas(d,h,pid,false,()=>false)&&d.Path==pid&&
                    h.Document.CanUseFrozenProject&&Object.ReferenceEquals(h.Worker,worker)&&l.Run==null,
                    "actual blank graph publishes independently without running or replacing its Canvas worker");
                byte[] savedPid=File.ReadAllBytes(pid);
                CanvasLiveButton(l,"Start").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.Run!=null,"initialize PID live Scope");
                pass(l.View.Current.State==CanvasScopeState.Paused&&l.View.Current.Committed==0,"same Workbench scope starts at an empty paused trace");
                CanvasLiveButton(l,"Step").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.Committed==1,"first PID committed boundary");
                pass(l.View.Current.Sample(0).Time==0&&l.View.Current.Sample(0).Value==0,"first single step exposes exact 0 s and 0 V");
                CanvasLiveButton(l,"Continue").PerformClick();
                await WaitCanvasLive(()=>l.View.Current.Committed>=16&&l.View.Current.State==CanvasScopeState.Running,"observable curve before completion");
                pass(l.View.Current.Committed<15001&&l.View.Current.SampleCount>1,"confirmed prefix is present before the same solver finishes");
                pass(true,VerifyActuallyPaintedLive(l,output));
                int whenHidden=l.View.Current.Committed;
                nativeLiveTabs.SelectedTab=signalPage;
                await WaitCanvasLive(()=>l.Run.Mark.Committed>whenHidden&&l.Run.Mark.Status==CanvasWaveStatus.Running,
                    "switching result panes should not pause the same active project");
                pass(Active==d&&l.Run.Mark.Status==CanvasWaveStatus.Running,
                    "changing the result pane leaves the active document's solver running");
                nativeLiveTabs.SelectedTab=nativeLiveResults;
                CanvasLiveButton(l,"Pause").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.State==CanvasScopeState.Paused,"pause acknowledgement after current boundary");
                int held=l.View.Current.Committed;var run=l.Run;
                await Task.Delay(170);
                pass(l.View.Current.Committed==held&&Object.ReferenceEquals(run,l.Run),"no paused time drift or replacement session");
                CanvasLiveButton(l,"Step").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.Committed==held+1,"exact next accepted boundary");
                pass(l.View.Current.State==CanvasScopeState.Paused&&l.View.Current.Committed==held+1,"native step advances exactly one accepted boundary");
                CanvasLiveButton(l,"Continue").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.Run!=null&&l.Run.Seal!=null,"same 15001-point run auto-seals",120000);
                pass(Object.ReferenceEquals(run,l.Run)&&l.Run.Seal.Committed==15001,"resumed PID seals the one run containing all 15,001 samples");
                CanvasLiveButton(l,"Review").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.SealedReview,"review first page");
                CanvasLiveButton(l,"NextPage").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.StartIndex==512,"review second page");
                pass(l.View.Current.SampleCount==512&&Object.ReferenceEquals(run,l.Run),"review paginates the sealed same run without solving");
                string saved=Path.Combine(output,"pid.csv");
                await ExportCanvasLiveCsv(d,h,l,saved);
                var exact=File.ReadAllBytes(saved);
                bool refused=false;
                try{await ExportCanvasLiveCsv(d,h,l,saved);}catch(IOException){refused=true;}
                pass(refused&&File.ReadAllBytes(saved).SequenceEqual(exact),"existing CSV kept byte-exact when user selects it again");

                await OpenProject(mixed,null,false);
                var b=Active;await EnterProjectCanvas(b);
                var mh=b.NativeCanvas;var ml=mh.Live;
                CanvasLiveButton(ml,"Start").PerformClick();
                await WaitCanvasLive(()=>!ml.InFlight&&ml.Run!=null,"initialize multirate live scope");
                CanvasLiveButton(ml,"Continue").PerformClick();
                await WaitCanvasLive(()=>!ml.InFlight&&ml.Run!=null&&ml.Run.Seal!=null,"solve multirate graph",45000);
                pass(ml.Run.Seal.Solver=="bdf2"&&ml.Run.Seal.Committed==31&&ml.Run.Seal.EventCount==8,
                    "same-window BDF2 mixed-rate run records 31 boundaries and eight events");
                await ExportCanvasLiveCsv(b,mh,ml,Path.Combine(output,"mixed.csv"));
                pass(l.Run.Seal.Committed==15001&&ml.Run.Seal.Committed==31,"two native Canvas tabs retain separate run ownership");

                documentTabs.SelectedTab=d.Page;
                long oldFocus=l.FocusEpoch;
                var beforeRead=l.Page;
                var pendingRead=ReadOwnedCanvasPage(d,h,l,14848,0,true);
                pass(l.ViewReadCancel!=null,"long result-page consumer has its own cancel signal");
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=d.Page;
                bool pageDropped=false;
                try{pageDropped=await pendingRead==null;}catch(OperationCanceledException){pageDropped=true;}
                pass(pageDropped&&l.FocusEpoch>oldFocus&&Object.ReferenceEquals(l.Page,beforeRead)&&l.Run.Seal!=null&&h.Worker.IsUsable,
                    "late result page cannot repaint after focus leaves and returns; sealed trace retained");
                var reread=await ReadOwnedCanvasPage(d,h,l,14848,0,true);
                pass(reread!=null&&reread.RowCount==153&&reread.Next==15001,"same sealed trace can be reread with a new focus token");

                string notSaved=Path.Combine(output,"must-not-publish.csv");
                var pendingCsv=ExportCanvasLiveCsv(d,h,l,notSaved);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=d.Page;
                bool dropped=false;
                try{await pendingCsv;}catch(OperationCanceledException){dropped=true;}
                pass(dropped&&!File.Exists(notSaved)&&!Directory.EnumerateFiles(output,"*.stage").Any()&&
                    File.ReadAllBytes(saved).SequenceEqual(exact),"leaving and returning during export prevents publication, removes own stage and retains old output");

                CanvasLiveButton(l,"Start").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.Run!=null&&l.View.Current.State==CanvasScopeState.Paused,"initiate active-switch and edit check");
                CanvasLiveButton(l,"Continue").PerformClick();
                await WaitCanvasLive(()=>l.InFlight&&l.View.Current.Committed>=16&&l.View.Current.State==CanvasScopeState.Running,"live prefix before switching the owner");
                pass(!TryCloseTab(d,tab=>Departure.Cancel),"an in-flight Canvas ticket refuses closing the tab");
                var focusedRun=l.Run;
                documentTabs.SelectedTab=b.Page;
                await WaitCanvasLive(()=>!l.InFlight&&l.Run.Mark.Status==CanvasWaveStatus.Paused,"autopause when another document becomes foreground");
                pass(Active==b&&ml.Run.Seal.Committed==31&&Object.ReferenceEquals(focusedRun,l.Run),
                    "switching pauses the original worker and cannot update the other tab's sealed Scope");
                int afterSwitch=l.Run.Mark.Committed;
                await Task.Delay(120);
                pass(l.Run.Mark.Committed==afterSwitch,"inactive paused worker is no longer advancing");
                documentTabs.SelectedTab=d.Page;
                var staleEdit=l.View.Current;
                long beforeRev=h.Document.Revision;
                var block=h.Document.Layout.Block(4);
                var at=new System.Drawing.PointF(block.Bounds.Left+block.Bounds.Width/2,block.Bounds.Top+block.Bounds.Height/2);
                await CanvasTestDrag(h,at,new System.Drawing.PointF(at.X,at.Y+48));
                pass(h.Document.Revision>beforeRev&&l.Run==null&&l.View.Current.Committed==0,
                    "confirmed paused edit clears the old run and never reuses old wave values");
                await AcceptCanvasScopeIntent(d,h,l,new CanvasScopeIntent(CanvasScopeIntentKind.Continue,staleEdit,0,0));
                await CanvasTestEdit(h,"CanvasUndo");
                pass(l.Run==null&&l.View.Current.Committed==0&&h.Document.Layout.Block(4).Node.Y==block.Node.Y,
                    "old Continue intent and undo cannot revive the cleared trace");

                CanvasTestField(h,"CanvasFromId","4");CanvasTestField(h,"CanvasOutIndex","0");
                CanvasTestField(h,"CanvasToId","2");CanvasTestField(h,"CanvasInIndex","20");
                await CanvasTestEdit(h,"CanvasConnect");
                pass(h.Document.Layout.Source.Diagnostic!=null&&h.Document.Layout.Source.Diagnostic.PortNode==2,
                    "bad declared draft input remains a specific addressed port diagnostic");
                CanvasLiveButton(l,"Start").PerformClick();
                await WaitCanvasLive(()=>!l.InFlight&&l.View.Current.State==CanvasScopeState.Failed,"reject the incomplete draft before launch");
                pass(l.Run==null&&l.View.Current.Committed==0&&h.Worker.IsUsable,"invalid draft cannot launch a live solver or display fabricated output");
                await CanvasTestEdit(h,"CanvasUndo");

                documentTabs.SelectedTab=b.Page;
                var oldFrame=ml.View.Current;
                CanvasLiveButton(ml,"Start").PerformClick();
                await WaitCanvasLive(()=>!ml.InFlight&&ml.View.Current.State==CanvasScopeState.Paused,"new mixed run");
                long fresh=ml.View.Current.RunToken;
                await AcceptCanvasScopeIntent(b,mh,ml,new CanvasScopeIntent(CanvasScopeIntentKind.Review,oldFrame,0,0));
                pass(ml.View.Current.RunToken==fresh&&!ml.View.Current.Sealed&&ml.View.Current.Committed==0,
                    "old sealed tab message cannot attach to a newer run");
                CanvasLiveButton(ml,"Step").PerformClick();
                await WaitCanvasLive(()=>!ml.InFlight&&ml.View.Current.Committed==1,"new mixed first step");
                CanvasLiveButton(ml,"Stop").PerformClick();
                await WaitCanvasLive(()=>!ml.InFlight&&ml.View.Current.State==CanvasScopeState.Stopped,"stopped at accepted boundary");
                pass(ml.View.Current.Committed==0&&ml.Run==null&&mh.Document.CanUseFrozenProject,
                    "early stop clears only output, not the frozen Canvas project");
                pass(File.ReadAllBytes(pid).SequenceEqual(savedPid),
                    "simulation and later unpublished edits did not alter the saved graph");
                Program.ExitCode=0;
            }
            catch(Exception ex){report.Add(ex.ToString());Program.ExitCode=2;}
            finally
            {
                CanvasTestNewText(Path.Combine(output,"native-live-evidence.txt"),"Assertions: "+count+"\n"+String.Join("\n",report)+"\n");
                foreach(var d in documents.ToArray())if(d.NativeCanvas!=null)RetireNativeCanvas(d);
                Close();
            }
        };
    }
}
