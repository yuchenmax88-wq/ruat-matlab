using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private const string RequiresHierarchy="P_CANVAS_HIERARCHY_CLIENT this project needs a typed hierarchy client";
    private const string HierarchySourcePrefix="ruat-hierarchy-source 1 stored\n";

    private static bool RequiresHierarchyClient(int code,string output)
    {
        if(code!=2)return false;
        var error=JsonView.Parse(output);
        object message;
        return error.TryGetValue("message",out message)&&String.Equals(message as string,RequiresHierarchy,StringComparison.Ordinal);
    }

    private async Task<string> HierarchySource(string envelope)
    {
        if(envelope==null||engine.Utf8.GetByteCount(envelope)>NativeCanvasDocument.EnvelopeLimit)
            throw new InvalidDataException("The native hierarchy editor requires a frozen project of at most 16 MiB.");
        var result=await engine.Request(new[]{"session-hierarchy-source"},envelope);
        if(result.Code!=0||!result.Text.StartsWith(HierarchySourcePrefix,StringComparison.Ordinal))
            throw new InvalidDataException(result.Text.Trim());
        var raw=result.Text.Substring(HierarchySourcePrefix.Length);
        if(!raw.StartsWith("ruat-graph-document 2\n",StringComparison.Ordinal)||
            raw.IndexOf('\0')>=0||engine.Utf8.GetByteCount(raw)>CanvasWorker.GraphDocumentLimit)
            throw new InvalidDataException("Expected only the checked v2 asset from the frozen project.");
        return raw;
    }

    private async Task<bool> OpenNativeHierarchyProject(string path,string catalog,DocumentTab replacing,
        string envelope,IDictionary<string,object> report,string inspected,string key,int bytes)
    {
        if(catalog!=null||replacing!=null)
            throw new InvalidOperationException("Open typed .ruaw as its own document, without a legacy catalog.");
        path=PlainLocalCanvasPath(path,".ruaw",true);
        if(nativeCanvasWorkerSlots>=MaxNativeCanvasWorkers)
            throw new InvalidOperationException("Close another Canvas editor before opening this hierarchy.");
        string raw=await HierarchySource(envelope);
        CheckDocumentBudget(null,bytes);
        var doc=new DocumentTab();
        var host=new NativeCanvasHost();
        nativeCanvasWorkerSlots++;
        bool attached=false;
        try
        {
            host.Worker=new CanvasWorker(hierarchy:true);
            var reply=await host.Worker.ApplyAndConfirmAsync("h-load\0"+raw);
            if(!reply.IsOk)throw new InvalidDataException(reply.RequestError);
            if(!String.Equals(host.Worker.ConfirmedDraft,raw,StringComparison.Ordinal))
                throw new InvalidDataException("The hierarchy worker did not confirm the exact input archive asset.");
            var root=await Task.Run(()=>CanvasHierarchyFrame.Decode(reply,raw,1,0));
            if(Disposing||IsDisposed)return false;
            CheckDocumentBudget(null,bytes);
            host.HierarchyView=host.HierarchyRoot=root;
            host.Document=new NativeCanvasDocument(doc.Id,NativeCanvasOrigin.FrozenProject,root.Layout,raw,envelope,
                root.RootSource,null,root.Dt,root.End,root.Solver,true);
            host.View=new CanvasEditorView();
            ApplyOpenedDocument(doc,path,null,envelope,root.RootSource,report,inspected,key,
                DraftStore.Digest(envelope),bytes,false,host);
            attached=true;
            return true;
        }
        finally
        {
            if(!attached&&!documents.Contains(doc))
            {
                ReleaseCanvasWorker(host.Worker);
                if(doc.Page!=null)doc.Page.Dispose();
                if(host.View!=null)host.View.Dispose();
                doc.Editor.Dispose();
            }
        }
    }

    private static bool HierarchyOnVerifiedRoot(NativeCanvasHost host)
    {
        var root=host.HierarchyRoot;
        return root!=null&&root.Scope==0&&Object.ReferenceEquals(host.HierarchyView,root)&&
            String.Equals(root.Text,host.Document.LastAccepted,StringComparison.Ordinal);
    }

    private static bool CanSaveCanvasProject(NativeCanvasHost host)
    {
        return host.Document.IsHierarchy?HierarchyOnVerifiedRoot(host):host.Document.Layout.Source.Diagnostic==null;
    }

    private static void LoseHierarchyFocus(NativeCanvasHost host)
    {
        host.View.ResetFocus();
        host.HierarchyFocus=checked(host.HierarchyFocus+1);
    }

    private async Task NavigateHierarchy(DocumentTab doc,NativeCanvasHost host,long viewToken,uint scope)
    {
        var last=host.HierarchyView;
        if(last==null||last.Scope==scope||scope!=0&&!last.KnowsInstance(scope)||doc!=Active||
            host.Pages.SelectedIndex!=0||!NativeCanvasOwned(doc,host)||busy||host.Live.InFlight)return;
        var working=host.Document;
        var ticket=working.Begin(viewToken);
        if(ticket==null)return;
        var worker=host.Worker;
        var root=host.HierarchyRoot;
        long focus=host.HierarchyFocus;
        RefreshControls();
        try
        {
            CanvasHierarchyFrame next=root;
            if(scope!=0||worker!=null&&worker.IsUsable)
            {
                if(worker==null||!worker.IsUsable)return;
                var reply=await worker.RequestAsync("h-view\0"+CanvasHierarchyFrame.N(root.Revision)+"\0"+CanvasHierarchyFrame.N(scope));
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
                if(!reply.IsOk){if(host.HierarchyFocus==focus&&doc==Active&&host.Pages.SelectedIndex==0)CanvasNote(doc,host,reply.RequestError);return;}
                next=await Task.Run(()=>CanvasHierarchyFrame.Decode(reply,ticket.ConfirmedText,root.Revision,scope));
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            }
            root.RequireSameAuthority(next,true);
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker)||host.HierarchyFocus!=focus||doc!=Active||host.Pages.SelectedIndex!=0)return;
            if(!working.AcceptHierarchyNavigation(ticket,next.Layout))return;
            if(scope==0)host.HierarchyRoot=next;
            host.HierarchyView=next;
            host.Note=null;
            BindCanvasView(host,true);
            DrawCanvasLive(host,false);
            PresentNativeCanvas(doc);
        }
        catch(Exception ex)
        {
            if(CurrentCanvasEdit(doc,host,working,ticket,worker))RetireUnverifiedHierarchy(doc,host,worker,ex);
        }
        finally
        {
            working.Finish(ticket);
            if(!Disposing&&!IsDisposed)RefreshControls();
        }
    }

    private static int HierarchyCoordinate(string value)
    {
        int number;
        if(!Int32.TryParse(value,NumberStyles.AllowLeadingSign,CultureInfo.InvariantCulture,out number)||
            number.ToString(CultureInfo.InvariantCulture)!=value||Math.Abs((long)number)>CanvasScene.CoordinateLimit)
            throw new InvalidDataException("The hierarchy needs an explicit bounded model coordinate or grid.");
        return number;
    }

    private async Task HandleHierarchyLayoutIntent(DocumentTab doc,NativeCanvasHost host,CanvasEditorIntent intent)
    {
        var displayed=host.HierarchyView;
        var previousRoot=host.HierarchyRoot;
        if(displayed==null||previousRoot==null||host.Pages.SelectedIndex!=0||host.Live.InFlight||
            host.Worker==null||!host.Worker.IsUsable)return;
        var run=host.Live.Run==null?null:host.Live.Run.Mark;
        if(run!=null&&run.Status==CanvasWaveStatus.Running)return;
        string[] fields=intent.Fields;
        bool move=intent.Kind==CanvasEditorIntentKind.Move;
        string verb;
        uint handle=0;
        int x=0,y=0,grid=1;
        if(move)
        {
            if(fields.Length!=4)return;
            try
            {
                handle=CanvasStableId(fields[0]);
                if(displayed.Find(handle)==null)return;
                x=HierarchyCoordinate(fields[1]);y=HierarchyCoordinate(fields[2]);grid=HierarchyCoordinate(fields[3]);
                if(grid<1)return;
            }
            catch(InvalidDataException ex){CanvasNote(doc,host,ex.Message);return;}
            verb="h-move";
        }
        else if(intent.Kind==CanvasEditorIntentKind.Undo&&displayed.Undo&&fields.Length==0)verb="h-undo";
        else if(intent.Kind==CanvasEditorIntentKind.Redo&&displayed.Redo&&fields.Length==0)verb="h-redo";
        else return;

        string request=verb+"\0"+CanvasHierarchyFrame.N(previousRoot.Revision)+"\0"+CanvasHierarchyFrame.N(displayed.Scope);
        if(move)request+="\0"+String.Join("\0",fields);
        var working=host.Document;
        var ticket=working.Begin(intent.Token);
        if(ticket==null)return;
        var worker=host.Worker;
        RefreshControls();
        try
        {
            var reply=await worker.ApplyAndConfirmAsync(request);
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            if(!reply.IsOk){CanvasNote(doc,host,reply.RequestError);return;}
            string accepted=worker.ConfirmedDraft;
            uint revision=checked(previousRoot.Revision+1);
            var result=await Task.Run(()=>CanvasHierarchyFrame.Decode(reply,accepted,revision,displayed.Scope));
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            previousRoot.RequireSameAuthority(result,false);
            if(accepted==ticket.ConfirmedText)throw new InvalidDataException("A claimed edit did not change the v2 document.");
            if(move)displayed.RequireMove(result,handle,x,y,grid);
            var root=result;
            if(result.Scope!=0)
            {
                var rawRoot=await worker.RequestAsync("h-view\0"+CanvasHierarchyFrame.N(revision)+"\0"+"0");
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
                root=await Task.Run(()=>CanvasHierarchyFrame.Decode(rawRoot,accepted,revision,0));
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
                result.RequireSameAuthority(root,true);
            }
            if(!working.AcceptEdit(ticket,accepted,result.Layout,result.Dt,result.End,result.Solver,result.Undo,result.Redo))return;
            host.HierarchyRoot=root;host.HierarchyView=result;
            ResetCanvasLive(host,false,false);
            host.Note=null;doc.Revision++;
            ClearDocumentResult(doc);InvalidateDraftCheck(doc);InvalidateWorkspace(doc);
            InvalidateGainProperties(doc);InvalidateBindings(doc);InvalidateNativeDebug(doc);
            CancelScienceRevision(doc);
            BindCanvasView(host,false);SetTabTitle(doc);
            if(doc==Active)PresentNativeCanvas(doc);
        }
        catch(Exception ex)
        {
            if(CurrentCanvasEdit(doc,host,working,ticket,worker))RetireUnverifiedHierarchy(doc,host,worker,ex);
        }
        finally
        {
            working.Finish(ticket);
            if(!Disposing&&!IsDisposed)RefreshControls();
        }
    }


    private sealed class HierarchyPlacementWitness
    {
        internal readonly CanvasHierarchyFrame Before,After;
        internal readonly CanvasWorker Worker;
        internal bool AtAfter=true;
        internal HierarchyPlacementWitness(CanvasHierarchyFrame before,CanvasHierarchyFrame after,CanvasWorker worker)
        {Before=before;After=after;Worker=worker;}
    }
    private sealed class AuthoringChoice
    {
        internal readonly string Caption;
        internal readonly uint Node;
        internal readonly ushort Port;
        internal readonly CanvasHierarchyFrame.AuthoringWire Edge;
        internal AuthoringChoice(string caption,uint node,ushort port,CanvasHierarchyFrame.AuthoringWire edge)
        {Caption=caption;Node=node;Port=port;Edge=edge;}
        public override string ToString(){return Caption;}
    }

    private static IDictionary<string,object> H2Map(object value,int fields)
    {
        var map=JsonView.Map(value);
        if(map.Count!=fields)throw new InvalidDataException("Unexpected hierarchy authoring receipt fields.");
        return map;
    }
    private static uint H2Number(object raw,uint minimum,uint maximum=UInt32.MaxValue)
    {
        if(!(raw is int)&&!(raw is long))throw new InvalidDataException("Expected a bounded hierarchy authoring integer.");
        long i=raw is int?(int)raw:(long)raw;
        if(i<minimum||i>maximum)throw new InvalidDataException("Hierarchy authoring integer outside its allowed range.");
        return (uint)i;
    }
    private static string H2Text(object raw,int maximum)
    {
        var text=raw as string;
        if(String.IsNullOrEmpty(text)||text.Length>maximum||text.Any(c=>Char.IsControl(c)))
            throw new InvalidDataException("Unsafe or absent authoring label.");
        return text;
    }
    private static string H2PortType(object raw)
    {
        var map=H2Map(raw,3);
        var dimension=JsonView.List(map["dimension"]);
        if(dimension.Count!=7)throw new InvalidDataException("Hierarchy authoring receipt lacks seven SI exponents.");
        var exponents=dimension.Cast<object>().Select(v=>{
            if(!(v is int)||(int)v<Int16.MinValue||(int)v>Int16.MaxValue)
                throw new InvalidDataException("Invalid SI power.");
            return ((int)v).ToString(CultureInfo.InvariantCulture);
        }).ToArray();
        var name=H2Text(map["kind"],32);
        if(!new[]{"Ordinary","AbsoluteTemperature","Angle","AngularSpeed","Frequency","Boolean"}.Contains(name))
            throw new InvalidDataException("The offered quantity kind is not known.");
        return name+" ×"+CanvasHierarchyFrame.N(H2Number(map["width"],1,4096))+" • ["+String.Join(",",exponents)+"]";
    }

    private bool CanGroupNativeHierarchy(DocumentTab doc,NativeCanvasHost host)
    {
        if(host.Document.IsHierarchy||host.Document.Layout.Source.Diagnostic!=null||host.Worker==null||
            !host.Worker.IsUsable||!host.NativeShapes||host.View.HasUnappliedInputs||
            host.Live!=null&&host.Live.InFlight)return false;
        if(host.Document.Origin!=NativeCanvasOrigin.FrozenProject)return true;
        // This inspection has the same frozen envelope as the Canvas source
        // request. Neither opaque nor matched stored v1 can be promoted.
        if(doc.Inspection==null)return false;
        return !JsonView.List(doc.Inspection["assets"]).Cast<object>().Any(item=>
            String.Equals(JsonView.Map(item)["role"] as string,"canvas",StringComparison.Ordinal));
    }

    private static bool CanRestoreHierarchyPlacement(NativeCanvasHost host,bool undo)
    {
        var h=host.Placement;
        if(h==null||h.AtAfter!=undo||!Object.ReferenceEquals(host.Worker,h.Worker)||!HierarchyOnVerifiedRoot(host))return false;
        return host.Document.LastAccepted==(undo?h.After.Text:h.Before.Text);
    }

    private bool H2FocusCurrent(DocumentTab doc,NativeCanvasHost host,long focus)
    {
        return doc==Active&&host.Pages.SelectedIndex==0&&host.HierarchyFocus==focus;
    }

    private void RefreshHierarchyAuthoring(DocumentTab doc,NativeCanvasHost host,bool busyAuthoring)
    {
        bool typed=host.Document.IsHierarchy,root=typed&&HierarchyOnVerifiedRoot(host);
        bool free=!busyAuthoring&&host.Worker!=null&&host.Worker.IsUsable&&host.Live!=null&&!host.Live.InFlight;
        var mark=host.Live==null||host.Live.Run==null?null:host.Live.Run.Mark;
        free=free&&(mark==null||mark.Status!=CanvasWaveStatus.Running);
        var h=host.Placement;
        bool restoreLayout=root&&h!=null&&host.Document.LastAccepted!=(h.AtAfter?h.After.Text:h.Before.Text);
        host.View.SetHierarchyAuthoring(
            !typed,free&&CanGroupNativeHierarchy(doc,host),root&&free,
            free&&CanRestoreHierarchyPlacement(host,true),free&&CanRestoreHierarchyPlacement(host,false),restoreLayout);
    }

    private Form H2Dialog(string title)
    {
        return new Form {Text=title,StartPosition=FormStartPosition.CenterParent,Width=590,Height=395,
            MinimizeBox=false,MaximizeBox=false,FormBorderStyle=FormBorderStyle.FixedDialog,ShowInTaskbar=false};
    }

    private bool ConfirmHierarchyGroup(string name,string inputType,string outputType,IList<CanvasHierarchyFrame.AuthoringWire> cuts)
    {
        using(var form=H2Dialog(Caption("Review Group cut","核对子系统分组边界")))
        {
            form.Name="HierarchyGroupDialog";
            var body=new TextBox{Dock=DockStyle.Fill,Name="H2ExactCuts",Multiline=true,ReadOnly=true,ScrollBars=ScrollBars.Vertical};
            body.Text=Caption("Selected primitive: ","已选基本块：")+name+"\r\n"+
                Caption("Inlet: ","入口：")+inputType+"\r\n"+Caption("Outlet: ","出口：")+outputType+"\r\n"+
                Caption("These exact existing crossing wires stay connected:","下列已有跨边界连线将按原样保持连接：")+"\r\n"+
                String.Join("\r\n",cuts.Select(w=>"#"+CanvasHierarchyFrame.N(w.Id)+"  "+w.Key))+"\r\n"+
                Caption("Grouping starts an unsaved typed hierarchy. Save As is separate; Undo does not cross back to flat mode.",
                    "分组开启未保存的类型化层级。另存是独立动作；撤销不会跨回平面模式。");
            var buttons=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=39,FlowDirection=FlowDirection.RightToLeft};
            var yes=new Button{Name="HierarchyConfirmGroup",Text=Caption("Group now","确认分组"),AutoSize=true,DialogResult=DialogResult.OK};
            var no=new Button{Name="HierarchyCancelGroup",Text=Caption("Cancel","取消"),AutoSize=true,DialogResult=DialogResult.Cancel};
            buttons.Controls.Add(no);buttons.Controls.Add(yes);form.Controls.Add(body);form.Controls.Add(buttons);
            form.CancelButton=no;form.ActiveControl=no;
            return form.ShowDialog(this)==DialogResult.OK;
        }
    }

    private bool ChooseHierarchyWiring(AuthoringChoice[] feeds,AuthoringChoice[] receivers,string inputType,string outputType,
        out AuthoringChoice feed,out AuthoringChoice receiver)
    {
        feed=receiver=null;
        using(var form=H2Dialog(Caption("Place an instance with explicit wiring","显式接线并放置实例")))
        {
            form.Name="HierarchyPlaceDialog";
            var grid=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=1,RowCount=6,Padding=new Padding(10)};
            var sources=new ComboBox{Name="HierarchyFeedChoice",DropDownStyle=ComboBoxStyle.DropDownList,Dock=DockStyle.Top};
            var edges=new ComboBox{Name="HierarchyReceiverChoice",DropDownStyle=ComboBoxStyle.DropDownList,Dock=DockStyle.Top};
            sources.Items.AddRange(feeds.Cast<object>().ToArray());edges.Items.AddRange(receivers.Cast<object>().ToArray());
            sources.SelectedIndex=edges.SelectedIndex=-1;
            grid.Controls.Add(new Label{AutoSize=true,Text=Caption("Choose an existing typed source port: ","选择真实类型匹配的源端口：")+inputType});
            grid.Controls.Add(sources);
            grid.Controls.Add(new Label{AutoSize=true,Text=Caption("Choose the exact old root driver to replace: ","选择要替换的准确根连线：")+outputType});
            grid.Controls.Add(edges);
            grid.Controls.Add(new Label{AutoSize=true,Text=Caption("The selected old receiver stays. Its driver is replaced only by this new instance. No other wire changes.",
                "保留所选旧接收端，仅由这个新实例接替该接收端的驱动；其他连线不变。")});
            var buttons=new FlowLayoutPanel{AutoSize=true,FlowDirection=FlowDirection.RightToLeft,Dock=DockStyle.Fill};
            var yes=new Button{Name="HierarchyConfirmPlace",Text=Caption("Place with these wires","按所选连线放置"),AutoSize=true,DialogResult=DialogResult.OK,Enabled=false};
            var no=new Button{Name="HierarchyCancelPlace",Text=Caption("Cancel","取消"),AutoSize=true,DialogResult=DialogResult.Cancel};
            sources.SelectedIndexChanged+=(a,b)=>yes.Enabled=sources.SelectedIndex>=0&&edges.SelectedIndex>=0;
            edges.SelectedIndexChanged+=(a,b)=>yes.Enabled=sources.SelectedIndex>=0&&edges.SelectedIndex>=0;
            buttons.Controls.Add(no);buttons.Controls.Add(yes);grid.Controls.Add(buttons);form.Controls.Add(grid);
            form.CancelButton=no;form.ActiveControl=no;
            if(form.ShowDialog(this)!=DialogResult.OK)return false;
            feed=sources.SelectedItem as AuthoringChoice;receiver=edges.SelectedItem as AuthoringChoice;
            return feed!=null&&receiver!=null;
        }
    }

    private async Task GroupNativeHierarchy(DocumentTab doc,NativeCanvasHost host,long token,uint selected)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||busy||host.Pages.SelectedIndex!=0||!CanGroupNativeHierarchy(doc,host))return;
        var old=host.Document;
        var originalScene=old.Layout.Source;
        if(!originalScene.Nodes.Any(n=>n.Id==selected))return;
        var ticket=old.Begin(token);
        if(ticket==null)return;
        var worker=host.Worker;
        var logical=Guid.NewGuid();
        long focus=host.HierarchyFocus;
        RefreshControls();
        try
        {
            var reply=await worker.RequestAsync("h-group-preview\0"+CanvasHierarchyFrame.N(selected)+"\0"+logical.ToString("N"));
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker)||!H2FocusCurrent(doc,host,focus))return;
            if(!reply.IsOk){CanvasNote(doc,host,reply.RequestError);return;}
            var data=H2Map(JsonView.Parse(reply.Json),7);
            if(H2Number(data["schema"],1,1)!=1||H2Number(data["node"],1)!=selected)throw new InvalidDataException("The offered cut no longer owns the selected primitive.");
            string serial=H2Text(data["offer"],20);
            ulong handle;
            if(!UInt64.TryParse(serial,NumberStyles.None,CultureInfo.InvariantCulture,out handle)||handle!=reply.Id||
                serial!=handle.ToString(CultureInfo.InvariantCulture))throw new InvalidDataException("Group offer did not match its real native reply.");
            var cuts=JsonView.List(data["cuts"]).Cast<object>().Select(CanvasHierarchyFrame.AuthoringWire.Decode).ToArray();
            if(cuts.Length<2||cuts.Length>64||cuts.Select(c=>c.Id).Distinct().Count()!=cuts.Length||
                cuts.Any(c=>(c.From==selected)==(c.To==selected)))throw new InvalidDataException("Invalid exact crossing list.");
            var source=originalScene.Nodes.Single(n=>n.Id==selected);
            if(H2Text(data["name"],48)!=source.Name)throw new InvalidDataException("The offered primitive no longer matches the displayed selection.");
            var approved=ConfirmHierarchyGroup(source.Name,H2PortType(data["inlet"]),H2PortType(data["outlet"]),cuts);
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker)||!H2FocusCurrent(doc,host,focus))return;
            if(!approved)
            {
                var cancelled=await worker.RequestAsync("h-group-cancel\0"+serial);
                if(!CurrentCanvasEdit(doc,host,old,ticket,worker))return;
                if(!cancelled.IsOk)throw new InvalidDataException(cancelled.RequestError);
                return;
            }
            var accepted=await worker.PromoteAndConfirmAsync("h-promote\0"+serial);
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker))return;
            if(!accepted.IsOk){if(H2FocusCurrent(doc,host,focus))CanvasNote(doc,host,accepted.RequestError);return;}
            var v2=worker.ConfirmedDraft;
            var root=await Task.Run(()=>CanvasHierarchyFrame.Decode(accepted,v2,1,0));
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker))return;
            var childReply=await worker.RequestAsync("h-view\0"+"1\0"+"1");
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker))return;
            var child=await Task.Run(()=>CanvasHierarchyFrame.Decode(childReply,v2,1,1));
            if(!CurrentCanvasEdit(doc,host,old,ticket,worker))return;
            root.ProveGroup(originalScene,child,selected,logical.ToString("D"),cuts);
            var typed=new NativeCanvasDocument(doc.Id,NativeCanvasOrigin.StagedHierarchy,root.Layout,v2,old.FrozenEnvelope,
                old.PublishedSource,null,root.Dt,root.End,root.Solver,true);
            typed.AdoptSuccessfulPromotion(old,ticket);
            host.Document=typed;
            host.HierarchyRoot=host.HierarchyView=root;
            host.Placement=null;
            old.Retire();
            CommitHierarchyPresentation(doc,host,true);
        }
        catch(Exception error)
        {
            if(CurrentCanvasEdit(doc,host,old,ticket,worker))
            {
                host.Worker=null;
                old.InvalidateWorker();
                LoseHierarchyFocus(host);
                ResetCanvasLive(host,false,false);
                BindCanvasView(host,false);
                if(worker!=null)ReleaseCanvasWorker(worker);
                CanvasNote(doc,host,Caption("Group was not verified. Only the last accepted flat draft was kept. ",
                    "分组未通过校验，仅保留上次确认的平面草稿。")+error.GetBaseException().Message);
            }
        }
        finally{old.Finish(ticket);if(!Disposing&&!IsDisposed)RefreshControls();}
    }

    private void CommitHierarchyPresentation(DocumentTab doc,NativeCanvasHost host,bool fit)
    {
        ResetCanvasLive(host,false,false);
        host.Note=null;
        doc.Revision++;
        ClearDocumentResult(doc);InvalidateDraftCheck(doc);InvalidateWorkspace(doc);
        InvalidateGainProperties(doc);InvalidateBindings(doc);InvalidateNativeDebug(doc);
        CancelScienceRevision(doc);
        host.View.Surface.ClearSelection(); // old render handles do not cross topology commits
        BindCanvasView(host,fit);SetTabTitle(doc);
        if(doc==Active)PresentNativeCanvas(doc);
    }

    private async Task PlaceNativeHierarchy(DocumentTab doc,NativeCanvasHost host,long token,uint definition)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||busy||host.Pages.SelectedIndex!=0||
            !HierarchyOnVerifiedRoot(host)||host.Live.InFlight||host.Worker==null||!host.Worker.IsUsable)return;
        var state=host.Document;var before=host.HierarchyRoot;var worker=host.Worker;var focus=host.HierarchyFocus;
        var ticket=state.Begin(token);
        if(ticket==null)return;
        RefreshControls();
        try
        {
            var reply=await worker.RequestAsync("h-place-options\0"+CanvasHierarchyFrame.N(before.Revision)+"\0"+CanvasHierarchyFrame.N(definition));
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker)||!H2FocusCurrent(doc,host,focus))return;
            if(!reply.IsOk){CanvasNote(doc,host,reply.RequestError);return;}
            var map=H2Map(JsonView.Parse(reply.Json),9);
            if(H2Number(map["schema"],1,1)!=1||H2Number(map["revision"],1)!=before.Revision||H2Number(map["definition"],1)!=definition)
                throw new InvalidDataException("Unowned placement options.");
            uint inlet=H2Number(map["inputAlias"],0,UInt16.MaxValue),outlet=H2Number(map["outputAlias"],0,UInt16.MaxValue);
            var feedList=JsonView.List(map["feeds"]);var receiverList=JsonView.List(map["receivers"]);
            if(feedList.Count==0||receiverList.Count==0||feedList.Count>4096||receiverList.Count>4096)
                throw new InvalidDataException("Both explicit placement picklists must be available and bounded.");
            var feeds=feedList.Cast<object>().Select(value=>{
                var f=H2Map(value,3);
                uint id=H2Number(f["node"],1);ushort slot=(ushort)H2Number(f["port"],0,UInt16.MaxValue);
                return new AuthoringChoice(H2Text(f["name"],48)+" #"+CanvasHierarchyFrame.N(id)+"."+CanvasHierarchyFrame.N(slot),id,slot,null);
            }).ToArray();
            var receivers=receiverList.Cast<object>().Select(value=>{
                var d=H2Map(value,3);var e=CanvasHierarchyFrame.AuthoringWire.Decode(d["edge"]);
                return new AuthoringChoice("#"+CanvasHierarchyFrame.N(e.Id)+" "+H2Text(d["fromName"],48)+"."+CanvasHierarchyFrame.N(e.Output)+
                    " → "+H2Text(d["toName"],48)+"."+CanvasHierarchyFrame.N(e.Input),0,0,e);
            }).ToArray();
            AuthoringChoice feed,receiver;
            if(!ChooseHierarchyWiring(feeds,receivers,H2PortType(map["inlet"]),H2PortType(map["outlet"]),out feed,out receiver))return;
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker)||!H2FocusCurrent(doc,host,focus))return;
            var place=before.Layout.Source.Nodes.Where(n=>before.Find(n.Id).Instance&&before.Find(n.Id).Definition==definition)
                .OrderBy(n=>n.X).ThenBy(n=>n.Y).FirstOrDefault();
            if(place==null)throw new InvalidDataException("Definition has no confirmed root instance.");
            int x=Math.Min(CanvasScene.CoordinateLimit,checked(place.X+192));
            int y=Math.Min(CanvasScene.CoordinateLimit,checked(place.Y+128));
            var edge=receiver.Edge;
            string verb="h-place\0"+String.Join("\0",new[]{before.Revision,definition,inlet,outlet,feed.Node,feed.Port,
                edge.Id,edge.From,edge.Output,edge.To,edge.Input}.Select(CanvasHierarchyFrame.N))+"\0"+
                x.ToString(CultureInfo.InvariantCulture)+"\0"+y.ToString(CultureInfo.InvariantCulture);
            var result=await worker.ApplyAndConfirmAsync(verb);
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker))return;
            if(!result.IsOk){if(H2FocusCurrent(doc,host,focus))CanvasNote(doc,host,result.RequestError);return;}
            var proof=H2Map(JsonView.Parse(result.Json),11);
            uint revision=checked(before.Revision+1);
            uint instance=H2Number(proof["instance"],1);
            if(H2Number(proof["schema"],1,1)!=1||H2Text(proof["kind"],16)!="place"||H2Number(proof["revision"],1)!=revision||
                H2Number(proof["definition"],1)!=definition||H2Number(proof["inlet"],0)!=inlet||H2Number(proof["outlet"],0)!=outlet||
                H2Number(proof["feedNode"],1)!=feed.Node||H2Number(proof["feedPort"],0)!=feed.Port||
                !edge.Matches(CanvasHierarchyFrame.AuthoringWire.Decode(proof["replaced"])))
                throw new InvalidDataException("Worker placement receipt differs from the chosen wiring.");
            string raw=worker.ConfirmedDraft;
            string frame=new System.Web.Script.Serialization.JavaScriptSerializer{MaxJsonLength=2*1024*1024,RecursionLimit=32}.Serialize(proof["frame"]);
            var after=await Task.Run(()=>CanvasHierarchyFrame.Decode(new CanvasWorkerReply(result.Id,frame,null),raw,revision,0));
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker))return;
            before.ProvePlacement(after,instance,definition,feed.Node,feed.Port,edge,inlet,outlet,x,y);
            if(!state.AcceptEdit(ticket,raw,after.Layout,after.Dt,after.End,after.Solver,after.Undo,after.Redo))return;
            host.HierarchyRoot=host.HierarchyView=after;
            host.Placement=new HierarchyPlacementWitness(before,after,worker);
            CommitHierarchyPresentation(doc,host,true);
        }
        catch(Exception error){if(CurrentCanvasEdit(doc,host,state,ticket,worker))RetireUnverifiedHierarchy(doc,host,worker,error);}
        finally{state.Finish(ticket);if(!Disposing&&!IsDisposed)RefreshControls();}
    }

    private async Task RestoreHierarchyPlacement(DocumentTab doc,NativeCanvasHost host,long token,bool undo)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||busy||host.Pages.SelectedIndex!=0||
            host.Live.InFlight||!CanRestoreHierarchyPlacement(host,undo))return;
        var witness=host.Placement;
        var state=host.Document;
        var ticket=state.Begin(token);
        if(ticket==null)return;
        var old=host.HierarchyRoot;var worker=host.Worker;var focus=host.HierarchyFocus;
        RefreshControls();
        try
        {
            var reply=await worker.ApplyAndConfirmAsync((undo?"h-undo-place":"h-redo-place")+"\0"+CanvasHierarchyFrame.N(old.Revision));
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker))return;
            if(!reply.IsOk){if(H2FocusCurrent(doc,host,focus))CanvasNote(doc,host,reply.RequestError);return;}
            var raw=worker.ConfirmedDraft;
            var restored=await Task.Run(()=>CanvasHierarchyFrame.Decode(reply,raw,checked(old.Revision+1),0));
            if(!CurrentCanvasEdit(doc,host,state,ticket,worker)||!Object.ReferenceEquals(witness,host.Placement))return;
            (undo?witness.Before:witness.After).RequireKnownTopology(restored);
            if(!state.AcceptEdit(ticket,raw,restored.Layout,restored.Dt,restored.End,restored.Solver,restored.Undo,restored.Redo))return;
            host.HierarchyRoot=host.HierarchyView=restored;
            witness.AtAfter=!undo;
            CommitHierarchyPresentation(doc,host,true);
        }
        catch(Exception error){if(CurrentCanvasEdit(doc,host,state,ticket,worker))RetireUnverifiedHierarchy(doc,host,worker,error);}
        finally{state.Finish(ticket);if(!Disposing&&!IsDisposed)RefreshControls();}
    }

    private void RetireUnverifiedHierarchy(DocumentTab doc,NativeCanvasHost host,CanvasWorker worker,Exception error)
    {
        host.Worker=null;
        host.Document.InvalidateWorker();LoseHierarchyFocus(host);
        ResetCanvasLive(host,false,false);
        BindCanvasView(host,false);
        if(worker!=null)ReleaseCanvasWorker(worker);
        CanvasNote(doc,host,Caption("The hierarchy worker ended. Only the last verified structure was kept. Return to root to save a new copy. ",
            "层级进程已结束。仅保留上次确认的层级；请返回根视图另存。")+error.GetBaseException().Message);
    }
}
