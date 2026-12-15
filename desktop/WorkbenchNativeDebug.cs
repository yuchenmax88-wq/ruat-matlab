using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class LiveDebug
    {
        internal readonly DocumentTab Owner;
        internal readonly long Revision;
        internal readonly DebugGraphWorker Worker;
        internal IDictionary<string,object> Frame;
        internal bool Continuing,PauseRequested;
        internal LiveDebug(DocumentTab owner)
        {
            Owner=owner; Revision=owner.Revision; Worker=new DebugGraphWorker();
        }
        internal string Status {get{return Frame==null?"starting":(string)Frame["status"];}}
    }

    private TabPage debugPage;
    private readonly TextBox debugText=new TextBox();
    private readonly Button debugStart=new Button(),debugStep=new Button(),debugContinue=new Button(),debugPause=new Button(),debugStop=new Button();
    private LiveDebug liveDebug;

    private void InstallNativeDebug(TabControl tabs)
    {
        debugPage=new TabPage("Live debug");
        var controls=new FlowLayoutPanel {Dock=DockStyle.Top,Height=40,Padding=new Padding(4),WrapContents=false,AutoScroll=true};
        ButtonLabel(debugStart,"Start / Reset");ButtonLabel(debugStep,"Next boundary");ButtonLabel(debugContinue,"Continue");
        ButtonLabel(debugPause,"Pause");ButtonLabel(debugStop,"Stop");
        debugStart.AccessibleName="Start an isolated live debugger for the shown graph source";
        debugStep.AccessibleName="Commit one real graph boundary";
        debugPause.AccessibleName="Request pause after the current batch";
        debugStop.AccessibleName="Cancel and discard the current graph debugger";
        controls.Controls.AddRange(new Control[]{debugStart,debugStep,debugContinue,debugPause,debugStop});
        ConfigureText(debugText,true);
        debugText.WordWrap=true;
        debugText.AccessibleName="Committed scope probes and live debugger state";
        debugPage.Controls.Add(debugText);debugPage.Controls.Add(controls);tabs.TabPages.Add(debugPage);
        debugStart.Click+=async (s,e)=>await Ui(StartNativeDebug,true);
        debugStep.Click+=async (s,e)=>await Ui(StepNativeDebug,true);
        debugContinue.Click+=async (s,e)=>await Ui(ContinueNativeDebug,true);
        debugPause.Click+=(s,e)=>{
            if(OwnsDebug(Active)&&liveDebug.Continuing){liveDebug.PauseRequested=true;PresentNativeDebug(Active);}
        };
        debugStop.Click+=(s,e)=>{if(OwnsDebug(Active))ReleaseNativeDebug("Stopped. No partial result saved.");};
        Disposed+=(s,e)=>{if(liveDebug!=null){liveDebug.Worker.Dispose();liveDebug=null;}};
        PresentNativeDebug(Active);
    }

    private bool CurrentDebug(LiveDebug operation)
    {
        return operation!=null&&liveDebug==operation&&OpenRevision(operation.Owner,operation.Revision);
    }

    private bool OwnsDebug(DocumentTab doc)
    {
        return liveDebug!=null&&liveDebug.Owner==doc&&liveDebug.Revision==doc.Revision;
    }

    private void RefreshNativeDebug(DocumentTab doc)
    {
        bool owns=OwnsDebug(doc);
        debugStart.Enabled=!busy&&doc.NativeCanvas==null&&doc.Path!=null&&doc.IsGraph&&doc.WorkspacePatch==null&&(liveDebug==null||owns);
        debugStep.Enabled=debugContinue.Enabled=!busy&&owns&&liveDebug.Status=="paused";
        debugPause.Enabled=owns&&liveDebug.Continuing&&!liveDebug.PauseRequested;
        debugStop.Enabled=owns;
    }

    private void InvalidateNativeDebug(DocumentTab doc)
    {
        doc.DebugNote=null;
        if(liveDebug!=null&&liveDebug.Owner==doc)
            ReleaseNativeDebug("Source or project revision changed. Previous solver state discarded.");
        if(doc==Active)PresentNativeDebug(doc);
    }

    private void ReleaseNativeDebug(string note)
    {
        var session=liveDebug;
        if(session==null)return;
        liveDebug=null;
        session.Worker.Dispose();
        session.Owner.DebugNote=note;
        PresentNativeDebug(Active);
    }

    private void PresentNativeDebug(DocumentTab doc)
    {
        var lines=new List<string>();
        if(doc.Path==null)lines.Add("Open a signal graph to debug its current source.");
        else if(!doc.IsGraph)lines.Add("Live stepping is only available for ruat-graph 1, not equations or scripts.");
        else if(doc.WorkspacePatch!=null)lines.Add("Save or undo the single-cell draft before starting a debug session.");
        else if(liveDebug!=null&&liveDebug.Owner!=doc)lines.Add("A different tab owns the current debugger. Switch back to it to inspect or stop it.");
        else if(OwnsDebug(doc))
        {
            var op=liveDebug;
            lines.Add("Live graph draft; no reference/evidence checks, saving or replay.");
            if(op.PauseRequested)lines.Add("Pause requested. Current batch runs to its next complete boundaries.");
            if(op.Frame==null)lines.Add("Starting offline graph worker...");
            else
            {
                var frame=op.Frame;
                lines.Add("Solver: "+frame["solver"]+"   State: "+op.Status);
                lines.Add("Events committed: "+frame["event_count"]+"   Remaining work units: "+frame["remaining_work"]);
                if(frame["error"]!=null)lines.Add("Engine: "+frame["error"]);
                if(frame["boundary"]==null)lines.Add("No result yet. Next boundary starts at t = 0.");
                else
                {
                    var boundary=JsonView.Map(frame["boundary"]);
                    lines.Add("Committed boundary "+boundary["index"]+"   t = "+boundary["time_s"]+" s   "+boundary["kind"]+
                        "   events here: "+boundary["events"]);
                    lines.Add("Accepted steps: "+boundary["accepted"]+"; rejected: "+boundary["rejected"]);
                    foreach(object item in JsonView.List(frame["scopes"]))
                    {
                        var scope=JsonView.Map(item);
                        lines.Add(scope["name"]+" = "+scope["value"]+" "+scope["unit"]);
                    }
                }
            }
        }
        else lines.Add(doc.DebugNote??"Start a live session on this graph's currently shown source, or Run for the normal saved-project result.");
        lines.Add("");
        lines.Add("Continue runs at most 16 observable boundaries per reply. Pause cannot interrupt an integrator or event search mid-boundary; Stop discards the worker.");
        debugText.Text=String.Join("\r\n",lines);
        RefreshNativeDebug(doc);
    }

    private void UpdateDebug(LiveDebug operation,string raw)
    {
        if(!CurrentDebug(operation))return;
        var frame=JsonView.Parse(raw);
        if(!frame.ContainsKey("operation"))
        {
            object message;
            throw new InvalidDataException(frame.TryGetValue("message",out message)?(string)message:"Unexpected native debugger response.");
        }
        if(!Object.Equals(frame["schema"],1)||!Object.Equals(frame["operation"],"graph-debug")||
            JsonView.List(frame["scopes"]).Count>12)throw new InvalidDataException("Unsupported debugger response.");
        operation.Frame=frame;
        if(operation.Owner==Active)PresentNativeDebug(Active);
    }

    private async Task StartNativeDebug()
    {
        var doc=Active;
        if(doc.NativeCanvas!=null||!doc.IsGraph||doc.WorkspacePatch!=null||(liveDebug!=null&&liveDebug.Owner!=doc))return;
        string text=doc.Editor.Text;
        if(engine.Utf8.GetByteCount(text)>DebugGraphWorker.SourceLimit)
        {
            doc.DebugNote="Debug source exceeds 256 KiB."; PresentNativeDebug(doc); return;
        }
        if(liveDebug!=null)ReleaseNativeDebug(null);
        var operation=new LiveDebug(doc);
        liveDebug=operation; doc.DebugNote=null;
        RevealResultDock(); resultPages.SelectedTab=debugPage;
        PresentNativeDebug(doc);
        try {UpdateDebug(operation,await operation.Worker.Load(text));}
        catch(Exception error){if(CurrentDebug(operation))ReleaseNativeDebug("Not started: "+error.GetBaseException().Message);}
    }

    private async Task StepNativeDebug()
    {
        var operation=liveDebug;
        if(!OwnsDebug(Active)||operation.Status!="paused")return;
        try {UpdateDebug(operation,await operation.Worker.Send("step"));}
        catch(Exception error){if(CurrentDebug(operation))ReleaseNativeDebug("Stopped: "+error.GetBaseException().Message);}
    }

    private async Task ContinueNativeDebug()
    {
        var operation=liveDebug;
        if(!OwnsDebug(Active)||operation.Status!="paused")return;
        operation.Continuing=true;operation.PauseRequested=false;
        PresentNativeDebug(Active);
        try
        {
            UpdateDebug(operation,await operation.Worker.Send("resume"));
            while(CurrentDebug(operation)&&operation.Status=="running")
            {
                if(operation.PauseRequested)
                {
                    UpdateDebug(operation,await operation.Worker.Send("pause"));
                    break;
                }
                UpdateDebug(operation,await operation.Worker.Send("advance 16"));
                await Task.Yield();
            }
        }
        catch(Exception error){if(CurrentDebug(operation))ReleaseNativeDebug("Stopped: "+error.GetBaseException().Message);}
        finally
        {
            operation.Continuing=false;operation.PauseRequested=false;
            if(CurrentDebug(operation)&&operation.Owner==Active)PresentNativeDebug(Active);
        }
    }
}

