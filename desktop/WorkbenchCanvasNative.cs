// W1 proposal only. UI-thread state; no process/file creation in this state class.
// Do not integrate before the native controller and actual same-window tests pass.
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Globalization;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private enum NativeCanvasOrigin { Blank, IndependentDraft, FrozenProject, StagedHierarchy }

    private sealed class NativeCanvasTicket
    {
        internal readonly Guid TabId;
        internal readonly long Generation, Revision, ViewToken, Id;
        internal readonly string ConfirmedText;

        internal NativeCanvasTicket(Guid tabId,long generation,long revision,long token,long id,string text)
        {
            TabId=tabId; Generation=generation; Revision=revision; ViewToken=token; Id=id; ConfirmedText=text;
        }
    }

    // This is not the worker's raw cache. LastAccepted changes only after the
    // accepted snapshot, exact confirmed draft and actual rendering model agree.
    // A caller fences membership in Workbench.documents and the same Canvas
    // owner before invoking any method that consumes a ticket.
    private sealed class NativeCanvasDocument
    {
        internal const int EnvelopeLimit=16*1024*1024;
        private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);

        internal readonly Guid TabId;
        internal readonly NativeCanvasOrigin Origin;
        internal readonly bool IsHierarchy;
        internal readonly string FrozenEnvelope, PublishedSource, PublishedCanvas;

        internal CanvasLayout Layout { get; private set; }
        internal string LastAccepted { get; private set; }
        internal string DraftPath { get; private set; }
        internal string Dt { get; private set; }
        internal string End { get; private set; }
        internal string Solver { get; private set; }
        internal bool CanUndo { get; private set; }
        internal bool CanRedo { get; private set; }

        private string lastDraftSave;
        private NativeCanvasTicket pending;
        private long generation=1, revision=0, viewToken=1, nextId=0;
        private bool retired;

        internal NativeCanvasDocument(Guid tabId,NativeCanvasOrigin origin,CanvasLayout layout,
            string canonical,string frozenEnvelope,string publishedSource,string draftPath,
            string dt,string end,string solver,bool hierarchy=false)
        {
            if(tabId==Guid.Empty||layout==null)throw new ArgumentException("The canvas lacks an identity or layout.");
            if(hierarchy&&origin!=NativeCanvasOrigin.FrozenProject&&origin!=NativeCanvasOrigin.StagedHierarchy||
                !hierarchy&&origin==NativeCanvasOrigin.StagedHierarchy)
                throw new InvalidDataException("A hierarchy needs verified v2 authority and a matching staged or frozen origin.");
            IsHierarchy=hierarchy;
            RequireBoundedDocument(canonical);
            if(origin==NativeCanvasOrigin.FrozenProject)
            {
                if(String.IsNullOrEmpty(frozenEnvelope)||String.IsNullOrEmpty(publishedSource)||
                    Utf8.GetByteCount(frozenEnvelope)>EnvelopeLimit||draftPath!=null)
                    throw new ArgumentException("The frozen project is unavailable within the canvas editor envelope limit.");
            }
            else if(origin==NativeCanvasOrigin.StagedHierarchy)
            {
                if(draftPath!=null||frozenEnvelope!=null&&(Utf8.GetByteCount(frozenEnvelope)>EnvelopeLimit||String.IsNullOrEmpty(publishedSource)))
                    throw new InvalidDataException("Invalid original envelope for staged hierarchy.");
            }
            else if(frozenEnvelope!=null||publishedSource!=null||
                (origin==NativeCanvasOrigin.IndependentDraft?String.IsNullOrEmpty(draftPath):draftPath!=null))
                throw new ArgumentException("The canvas origin does not match the supplied snapshot.");
            TabId=tabId; Origin=origin; FrozenEnvelope=frozenEnvelope; PublishedSource=publishedSource;
            PublishedCanvas=origin==NativeCanvasOrigin.FrozenProject?canonical:null;
            // An untouched blank is clean but has no file; an opened draft's
            // parsed canonical identity is the dirty baseline, not a rewrite.
            lastDraftSave=origin==NativeCanvasOrigin.FrozenProject||origin==NativeCanvasOrigin.StagedHierarchy?null:canonical;
            DraftPath=draftPath; LastAccepted=canonical; Layout=layout;
            Dt=dt; End=end; Solver=solver;
        }

        internal long ViewToken { get { return viewToken; } }
        internal long Revision { get { return revision; } }
        internal long WorkerGeneration { get { return generation; } }
        internal bool Busy { get { return pending!=null; } }
        internal bool HasUnpublishedCanvas {
            get { return PublishedCanvas==null||!String.Equals(LastAccepted,PublishedCanvas,StringComparison.Ordinal); }
        }
        internal bool UnsavedDraft {
            get { return HasUnpublishedCanvas&&!String.Equals(LastAccepted,lastDraftSave,StringComparison.Ordinal); }
        }
        internal bool CanUseFrozenProject {
            get { return !retired&&!Busy&&FrozenEnvelope!=null&&!HasUnpublishedCanvas; }
        }

        private void RequireBoundedDocument(string text)
        {
            string header=IsHierarchy?"ruat-graph-document 2\n":"ruat-graph-document 1\n";
            if(String.IsNullOrEmpty(text)||!text.StartsWith(header,StringComparison.Ordinal)||
                text.IndexOf('\0')>=0||Utf8.GetByteCount(text)>CanvasWorker.GraphDocumentLimit)
                throw new InvalidDataException("Expected a bounded confirmed canonical canvas document.");
        }

        // All Begin/Current/Publish/Finish calls run on the owning UI thread.
        // The view token belongs to the current rendered controls, not the
        // worker's transport ID (whose separate sequence starts over per PID).
        internal NativeCanvasTicket Begin(long token)
        {
            if(retired||pending!=null||token!=viewToken)return null;
            long id=checked(nextId+1);
            pending=new NativeCanvasTicket(TabId,generation,revision,viewToken,id,LastAccepted);
            nextId=id;
            return pending;
        }

        internal bool IsCurrent(NativeCanvasTicket ticket)
        {
            return !retired&&ticket!=null&&Object.ReferenceEquals(ticket,pending)&&ticket.TabId==TabId&&
                ticket.Generation==generation&&ticket.Revision==revision&&ticket.ViewToken==viewToken;
        }

        internal bool AcceptEdit(NativeCanvasTicket ticket,string confirmed,CanvasLayout layout,
            string dt,string end,string solver,bool canUndo,bool canRedo)
        {
            if(!IsCurrent(ticket))return false;
            RequireBoundedDocument(confirmed);
            if(layout==null)throw new InvalidDataException("A canvas edit has no same-revision layout.");
            long nextRevision=checked(revision+1),nextView=checked(viewToken+1);
            LastAccepted=confirmed; Layout=layout; Dt=dt; End=end; Solver=solver;
            CanUndo=canUndo; CanRedo=canRedo;
            revision=nextRevision; viewToken=nextView;
            return true;
        }

        internal bool AcceptHierarchyNavigation(NativeCanvasTicket ticket,CanvasLayout layout)
        {
            if(!IsHierarchy||!IsCurrent(ticket)||layout==null)return false;
            long next=checked(viewToken+1);Layout=layout;viewToken=next;return true;
        }

        internal bool AcceptDraftSave(NativeCanvasTicket ticket,string path,int publishedBytes)
        {
            if(!IsCurrent(ticket))return false;
            if(String.IsNullOrEmpty(path)||!String.Equals(Path.GetExtension(path),".canvas",StringComparison.OrdinalIgnoreCase)||
                Utf8.GetByteCount(ticket.ConfirmedText)!=publishedBytes)
                throw new InvalidDataException("The draft-save response differs from the saved request.");
            lastDraftSave=ticket.ConfirmedText;
            DraftPath=path;
            return true;
        }

        // Release by object identity only: accepting an edit advances its
        // content revision; a stale finally must not release another request.
        internal void Finish(NativeCanvasTicket ticket)
        {
            if(Object.ReferenceEquals(ticket,pending))pending=null;
        }

        // After a failure, do not replay requests. The app may explicitly
        // reattach a new worker from LastAccepted and announce lost undo state.
        // This method preserves the accepted draft and file-state baselines.
        internal void InvalidateWorker()
        {
            long g=checked(generation+1),v=checked(viewToken+1);
            generation=g; viewToken=v;
            pending=null;
            CanUndo=false; CanRedo=false;
        }

        internal void AdoptSuccessfulPromotion(NativeCanvasDocument previous,NativeCanvasTicket ticket)
        {
            if(previous.TabId!=TabId||previous.IsHierarchy||!IsHierarchy||Origin!=NativeCanvasOrigin.StagedHierarchy||
                !previous.IsCurrent(ticket)||!Object.ReferenceEquals(previous.FrozenEnvelope,FrozenEnvelope))
                throw new InvalidDataException("A group may adopt only the current same-tab flat authority.");
            revision=checked(previous.revision+1);viewToken=checked(previous.viewToken+1);
            generation=checked(previous.generation+1);nextId=previous.nextId;
        }

        internal void AdoptSuccessfulReopen(NativeCanvasDocument previous)
        {
            if(previous.TabId!=TabId||previous.IsHierarchy!=IsHierarchy||!String.Equals(previous.LastAccepted,LastAccepted,StringComparison.Ordinal))
                throw new InvalidDataException("A reopened project must own the exact accepted canvas.");
            revision=checked(previous.revision+1); viewToken=checked(previous.viewToken+1);
            generation=checked(previous.generation+1);nextId=previous.nextId;
            CanUndo=previous.CanUndo;CanRedo=previous.CanRedo;
        }

        internal void Retire()
        {
            if(retired)return;
            InvalidateWorker();
            retired=true;
        }
    }
}


internal sealed partial class Workbench
{
    private readonly Button nativeCanvasNew=new Button(),nativeCanvasOpen=new Button();
    private int nativeCanvasWorkerSlots;
    private const int MaxNativeCanvasWorkers=2;

    private sealed class NativeCanvasPacket
    {
        internal CanvasLayout Layout;
        internal string Dt,End,Solver;
        internal bool Undo,Redo;
    }
    private sealed class NativeCanvasHost
    {
        internal NativeCanvasDocument Document;
        internal CanvasWorker Worker;
        internal CanvasEditorView View;
        internal NativeCanvasLive Live;
        internal TabPage SavedSourcePage;
        internal TabControl Pages;
        internal bool NativeShapes=true;
        internal CanvasHierarchyFrame HierarchyRoot,HierarchyView;
        internal HierarchyPlacementWitness Placement;
        internal long HierarchyFocus;
        internal string Note;
    }

    private void InstallNativeCanvas(FlowLayoutPanel toolbar)
    {
        ButtonLabel(nativeCanvasNew,"New Canvas"); nativeCanvasNew.Width=106;
        ButtonLabel(nativeCanvasOpen,"Edit Canvas"); nativeCanvasOpen.Width=106;
        nativeCanvasNew.Name="native-canvas-new"; nativeCanvasOpen.Name="native-canvas-edit";
        nativeCanvasNew.Click+=async (o,e)=>await Ui(()=>OpenIndependentCanvas(null));
        nativeCanvasOpen.Click+=async (o,e)=>await Ui(()=>EnterProjectCanvas(Active));
        toolbar.Controls.Add(nativeCanvasNew);toolbar.Controls.Add(nativeCanvasOpen);
    }

    private static bool NativeCanvasUnsaved(DocumentTab doc)
    {
        var host=doc.NativeCanvas;
        return host!=null&&(host.Document.UnsavedDraft||host.View.HasUnappliedInputs);
    }

    private static bool LegacyFrozenProjectAvailable(DocumentTab doc)
    {
        return doc.NativeCanvas==null||(!doc.NativeCanvas.Document.IsHierarchy&&doc.NativeCanvas.Document.CanUseFrozenProject&&!CanvasLiveBlocksLegacy(doc.NativeCanvas));
    }

    private bool NativeCanvasOwned(DocumentTab doc,NativeCanvasHost host)
    {
        return !Disposing&&!IsDisposed&&documents.Contains(doc)&&Object.ReferenceEquals(doc.NativeCanvas,host);
    }

    private void CanvasNote(DocumentTab doc,NativeCanvasHost host,string message)
    {
        if(!NativeCanvasOwned(doc,host))return;
        host.Note=message;doc.Status=message;
        if(doc==Active)state.Text=message;
    }

    private string NativeCanvasStatus(NativeCanvasHost host)
    {
        if(!String.IsNullOrEmpty(host.Note))return host.Note;
        var d=host.Document;
        if(d.IsHierarchy)
        {
            if(!HierarchyOnVerifiedRoot(host))
                return Caption("Inside a typed subsystem. Return to root to save or start a run.","正在查看类型化子系统。请返回根视图另存或开始仿真。");
            if(d.HasUnpublishedCanvas)
                return Caption("Hierarchy has unpublished changes. Use Save As for a new .ruaw.","层级尚有未发布的修改。请另存为新的 .ruaw 工程。");
            return Caption("Verified typed hierarchy. Drag to arrange blocks; the generated model is read-only.","已校验类型化层级。拖动可调整布局；生成模型只读。");
        }
        if(d.Origin==NativeCanvasOrigin.FrozenProject && d.HasUnpublishedCanvas)
            return Caption("Canvas differs from the frozen project. Save As to publish; old Run and Export are disabled.",
                "画布与冻结工程不同。请另存新工程后再运行；旧工程运行与导出暂不可用。");
        if(d.Origin!=NativeCanvasOrigin.FrozenProject)
            return Caption("Independent canvas draft. Save a new project before running.",
                "独立画布草稿。请先另存新工程再运行。");
        return Caption("Canvas matches the saved engineering project.","画布与已保存的工程匹配。");
    }

    private bool CanEnterNativeCanvas(DocumentTab doc)
    {
        return documents.Contains(doc)&&doc.Archive==null&&!doc.IsScript&&doc.Path!=null&&doc.IsGraph&&
            !doc.Dirty&&doc.WorkspacePatch==null&&!OwnsDebug(doc);
    }

    private void RefreshNativeCanvasCommands()
    {
        var doc=Active;
        var host=doc.NativeCanvas;
        nativeCanvasNew.Enabled=!busy&&nativeCanvasWorkerSlots<MaxNativeCanvasWorkers&&documents.Count<MaxTabs;
        nativeCanvasNew.Text=Caption("New Canvas","新建画布");
        nativeCanvasOpen.Text=Caption("Edit Canvas","编辑画布");
        nativeCanvasOpen.Enabled=!busy&&documents.Contains(doc)&&(host!=null||
            nativeCanvasWorkerSlots<MaxNativeCanvasWorkers&&CanEnterNativeCanvas(doc));
        foreach(var entry in documents)
        {
            var canvasHost=entry.NativeCanvas;
            if(canvasHost==null)continue;
            var d=canvasHost.Document;
            bool pending=busy||d.Busy;
            bool editable=!pending&&canvasHost.Worker!=null&&canvasHost.Worker.IsUsable;
            if(d.IsHierarchy&&canvasHost.Live!=null&&canvasHost.Live.InFlight)editable=false;
            bool undo=d.IsHierarchy?canvasHost.HierarchyView.Undo:d.CanUndo;
            bool redo=d.IsHierarchy?canvasHost.HierarchyView.Redo:d.CanRedo;
            canvasHost.View.SetUiState(editable,pending,editable&&undo,editable&&redo,
                !pending&&!d.IsHierarchy,!pending&&CanSaveCanvasProject(canvasHost),NativeCanvasStatus(canvasHost));
            if(d.IsHierarchy&&canvasHost.Live!=null)
                canvasHost.Live.View.SetStartAllowed(!pending&&HierarchyOnVerifiedRoot(canvasHost)&&
                    canvasHost.Worker!=null&&canvasHost.Worker.IsUsable);
            RefreshHierarchyAuthoring(entry,canvasHost,pending);
        }
        RefreshCanvasLiveResults(doc);
    }

    private void PresentNativeCanvas(DocumentTab doc)
    {
        var host=doc.NativeCanvas;
        if(host==null)return;
        host.View.Present(appearance.Chinese);
        state.Text=NativeCanvasStatus(host);
        if(host.Document.IsHierarchy)
        {
            RecoveryNote(doc,Caption("Save hierarchy changes as a new .ruaw; no text or .canvas draft is written.",
                "请将层级修改另存为新的 .ruaw；不会写入文本或 .canvas 草稿。"));
            return;
        }
        RecoveryNote(doc,Caption("Canvas drafts use explicit Save Draft As; private text recovery does not save them.",
            "画布草稿需显式另存；旧文本恢复不保存画布。"));
    }

    private static bool CanvasPathSuffix(string path)
    {
        return String.Equals(Path.GetExtension(path),".canvas",StringComparison.OrdinalIgnoreCase);
    }

    private static string PlainLocalCanvasPath(string path,string extension,bool existing)
    {
        string full=Path.GetFullPath(path);
        if(full.StartsWith(@"\\",StringComparison.Ordinal)||
            !String.Equals(Path.GetExtension(full),extension,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Choose a local "+extension+" path.");
        DriveType type=new DriveInfo(Path.GetPathRoot(full)).DriveType;
        if(type!=DriveType.Fixed&&type!=DriveType.Removable&&type!=DriveType.Ram)
            throw new InvalidDataException("Canvas documents require a local drive.");
        var dir=new DirectoryInfo(Path.GetDirectoryName(full));
        for(var p=dir;p!=null;p=p.Parent)
            if(!p.Exists||(p.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new InvalidDataException("The canvas path must have existing, unredirected local directories.");
        if(existing && (!File.Exists(full)||(File.GetAttributes(full)&FileAttributes.ReparsePoint)!=0))
            throw new InvalidDataException("Choose a regular canvas document.");
        return full;
    }

    private string ReadCanvasDraft(string path)
    {
        var data=new byte[CanvasWorker.GraphDocumentLimit+1];
        int used=0;
        using(var file=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read))
        {
            if(file.Length>CanvasWorker.GraphDocumentLimit)throw new InvalidDataException("Canvas draft exceeds 384 KiB.");
            while(used<data.Length)
            {
                int n=file.Read(data,used,data.Length-used);
                if(n==0)break;
                used+=n;
            }
        }
        if(used>CanvasWorker.GraphDocumentLimit)throw new InvalidDataException("Canvas draft exceeds 384 KiB.");
        string text=engine.Utf8.GetString(data,0,used);
        if(text.IndexOf('\0')>=0||!text.TrimStart('\uFEFF').TrimStart().StartsWith("ruat-graph-document ",
            StringComparison.Ordinal))throw new InvalidDataException("A .canvas file requires an explicit graph-document header.");
        return text;
    }

    private async Task<string> CanvasSource(string envelope,bool requireStored=false)
    {
        if(envelope==null||engine.Utf8.GetByteCount(envelope)>NativeCanvasDocument.EnvelopeLimit)
            throw new InvalidDataException("The native Canvas editor currently accepts frozen projects up to 16 MiB. Ordinary project opening is unchanged.");
        var result=await engine.Request(new[]{"session-canvas-source"},envelope);
        if(result.Code!=0)throw new InvalidDataException(result.Text.Trim());
        const string stored="ruat-canvas-source 1 stored\n", derived="ruat-canvas-source 1 derived\n";
        if(result.Text.StartsWith(stored,StringComparison.Ordinal))return result.Text.Substring(stored.Length);
        if(!requireStored&&result.Text.StartsWith(derived,StringComparison.Ordinal))return result.Text.Substring(derived.Length);
        throw new InvalidDataException("No expected Canvas source frame; keep matching desktop and CLI builds together.");
    }

    private async Task<NativeCanvasPacket> DecodeNativeCanvas(NativeCanvasHost host,CanvasWorkerReply snapshot,
        bool requireNativeShapes=false)
    {
        if(requireNativeShapes&&!host.NativeShapes)throw new InvalidDataException("Copy requires authoritative native port shapes.");
        string shapes=null;
        if(host.NativeShapes)
        {
            var reply=await host.Worker.RequestAsync("native-port-shapes");
            if(reply.IsOk)shapes=reply.Json;
            else if(!requireNativeShapes&&String.Equals(reply.RequestError,"D_UI unknown canvas command",StringComparison.Ordinal))
                host.NativeShapes=false;
            else throw new InvalidDataException(reply.RequestError);
        }
        return await Task.Run(()=>{
            var parsed=JsonView.Parse(snapshot.Json);
            var dt=parsed["dt"] as string;var end=parsed["end"] as string;var solve=parsed["solver"] as string;
            if(dt==null||end==null||solve==null||!(parsed["undo"] is bool)||!(parsed["redo"] is bool))
                throw new InvalidDataException("The canvas snapshot has no expected simulation fields.");
            var geom=new CanvasLayout(CanvasScene.Decode(snapshot.Json,shapes));
            return new NativeCanvasPacket {Layout=geom,Dt=dt,End=end,Solver=solve,Undo=(bool)parsed["undo"],Redo=(bool)parsed["redo"]};
        });
    }

    private void ReleaseCanvasWorker(CanvasWorker worker)
    {
        if(worker==null){nativeCanvasWorkerSlots--;return;}
        // Its own Dispose has a bounded join. Never do it on the UI thread;
        // keep counting this worker until the direct child is really stopped.
        DisposeCanvasChild(worker);
    }

    private async void DisposeCanvasChild(CanvasWorker worker)
    {
        try{await Task.Run(()=>worker.Dispose());}
        catch(IOException){}
        catch(System.ComponentModel.Win32Exception){}
        finally
        {
            nativeCanvasWorkerSlots--;
            if(!IsDisposed&&!Disposing)RefreshControls();
        }
    }

    private async Task<NativeCanvasHost> PrepareCanvas(DocumentTab doc,NativeCanvasOrigin origin,
        string raw,string draftPath,string baseEnvelope,string publishedSource)
    {
        if(nativeCanvasWorkerSlots>=MaxNativeCanvasWorkers)
            throw new InvalidOperationException("Close a Canvas editor before opening another (two Canvas worker slots).");
        var host=new NativeCanvasHost();
        nativeCanvasWorkerSlots++;
        try
        {
            host.Worker=new CanvasWorker();
            var reply=await host.Worker.ApplyAndConfirmAsync(raw==null?"new":"load\0"+raw);
            if(!reply.IsOk)throw new InvalidDataException(reply.RequestError);
            string confirmed=host.Worker.ConfirmedDraft;
            var packet=await DecodeNativeCanvas(host,reply);
            host.Document=new NativeCanvasDocument(doc.Id,origin,packet.Layout,confirmed,baseEnvelope,publishedSource,draftPath,
                packet.Dt,packet.End,packet.Solver);
            host.View=new CanvasEditorView();
            return host;
        }
        catch
        {
            ReleaseCanvasWorker(host.Worker);
            throw;
        }
    }

    private void BindCanvasView(NativeCanvasHost host,bool fit)
    {
        var d=host.Document;
        host.View.Present(appearance.Chinese);
        host.View.SetHierarchyFrame(host.HierarchyView);
        host.View.BindLayout(d.Layout,d.ViewToken,fit);
        host.View.SetSimulationFields(d.Dt,d.End,d.Solver);
    }

    private void InstallTabCanvas(DocumentTab doc,NativeCanvasHost host,bool hasProject)
    {
        doc.NativeCanvas=host;
        host.View.Dock=DockStyle.Fill;
        host.Pages=new TabControl {Dock=DockStyle.Fill,Name="native-canvas-document-views"};
        var visual=new TabPage(Caption("Canvas","画布"));
        visual.Controls.Add(host.View);
        host.Pages.TabPages.Add(visual);
        host.Pages.SelectedIndexChanged+=(o,e)=>LoseHierarchyFocus(host);
        if(hasProject)
        {
            if(host.Document.IsHierarchy)
                host.SavedSourcePage=new TabPage(Caption("Generated model (read-only)","生成模型（只读）"));
            else host.SavedSourcePage=new TabPage(Caption("Saved source (read-only)","已保存源（只读）"));
            doc.Editor.ReadOnly=true;
            host.SavedSourcePage.Controls.Add(doc.Editor);
            host.Pages.TabPages.Add(host.SavedSourcePage);
        }
        doc.Page.Controls.Add(host.Pages);
        host.View.Intent+=async intent=>await HandleCanvasIntent(doc,host,intent);
        host.View.HierarchyNavigate+=async (token,scope)=>await NavigateHierarchy(doc,host,token,scope);
        host.View.HierarchyGroup+=async (token,node)=>await GroupNativeHierarchy(doc,host,token,node);
        host.View.HierarchyPlace+=async (token,definition)=>await PlaceNativeHierarchy(doc,host,token,definition);
        host.View.HierarchyHistory+=async (token,undo)=>await RestoreHierarchyPlacement(doc,host,token,undo);
        host.View.InputDirtyChanged+=changed=>{
            if(!NativeCanvasOwned(doc,host))return;
            SetTabTitle(doc);if(doc==Active)RefreshControls();
        };
        BindCanvasView(host,true);
        AttachCanvasLive(doc,host);
        InvalidateNativeDebug(doc);
    }

    private async Task OpenIndependentCanvas(string path)
    {
        if(path!=null)
        {
            path=PlainLocalCanvasPath(path,".canvas",true);
            foreach(var opened in documents)
            {
                var other=opened.NativeCanvas;
                if(other!=null&&other.Document.Origin!=NativeCanvasOrigin.FrozenProject&&
                    String.Equals(path,other.Document.DraftPath,StringComparison.OrdinalIgnoreCase))
                {documentTabs.SelectedTab=opened.Page;return;}
            }
        }
        CheckDocumentBudget(null,0);
        string raw=path==null?null:ReadCanvasDraft(path);
        var doc=new DocumentTab();
        ConfigureText(doc.Editor,true);
        doc.Editor.Revision=()=>doc.Revision;
        NativeCanvasHost host;
        try{host=await PrepareCanvas(doc,path==null?NativeCanvasOrigin.Blank:NativeCanvasOrigin.IndependentDraft,raw,path,null,null);}
        catch{doc.Editor.Dispose();throw;}
        if(IsDisposed||Disposing){ReleaseCanvasWorker(host.Worker);host.View.Dispose();doc.Editor.Dispose();return;}
        doc.Page=new TabPage {Tag=doc,Name="native-canvas-document"};
        InstallTabCanvas(doc,host,false);
        documents.Add(doc);
        documentTabs.TabPages.Add(doc.Page);documentTabs.SelectedTab=doc.Page;
        SetTabTitle(doc);DisplayActive();
    }

    private async Task EnterProjectCanvas(DocumentTab doc)
    {
        if(doc!=Active||!documents.Contains(doc))return;
        if(doc.NativeCanvas!=null)
        {doc.NativeCanvas.Pages.SelectedIndex=0;return;}
        if(!CanEnterNativeCanvas(doc))
            throw new InvalidOperationException("Canvas mode needs a clean, idle, saved signal graph.");
        long revision=doc.Revision;
        string envelope=doc.Snapshot;
        string raw=await CanvasSource(envelope);
        if(doc!=Active||!CanEnterNativeCanvas(doc)||doc.Revision!=revision||!Object.ReferenceEquals(doc.Snapshot,envelope))return;
        var host=await PrepareCanvas(doc,NativeCanvasOrigin.FrozenProject,raw,null,envelope,doc.Editor.Text);
        if(doc!=Active||!CanEnterNativeCanvas(doc)||doc.Revision!=revision||doc.NativeCanvas!=null||!Object.ReferenceEquals(doc.Snapshot,envelope))
        {
            ReleaseCanvasWorker(host.Worker);host.View.Dispose();return;
        }
        InstallTabCanvas(doc,host,true);
        DisplayActive();
    }
}


internal sealed partial class Workbench
{
    private static string CanvasVerb(string kind,int count)
    {
        string verb;int arity;
        switch(kind)
        {
            case "Add":verb="add";arity=6;break;
            case "Configure":verb="configure";arity=3;break;
            case "Rename":verb="rename";arity=2;break;
            case "RemoveNode":verb="remove";arity=1;break;
            case "Connect":verb="wire";arity=4;break;
            case "Disconnect":verb="disconnect";arity=1;break;
            case "Move":verb="move";arity=4;break;
            case "Undo":verb="undo";arity=0;break;
            case "Redo":verb="redo";arity=0;break;
            case "SetTime":verb="time";arity=2;break;
            case "SetSolver":verb="solver";arity=1;break;
            default:throw new InvalidDataException("Unknown native canvas edit intent.");
        }
        if(arity!=count)throw new InvalidDataException("Unexpected native canvas edit fields.");
        return verb;
    }

    private static uint CanvasStableId(string value)
    {
        uint id;
        if(!UInt32.TryParse(value,NumberStyles.None,CultureInfo.InvariantCulture,out id)||id==0)
            throw new InvalidDataException("Choose a real stable node or wire identity.");
        return id;
    }

    private static ushort CanvasPortIndex(string value)
    {
        ushort index;
        if(!UInt16.TryParse(value,NumberStyles.None,CultureInfo.InvariantCulture,out index))
            throw new InvalidDataException("Choose an explicit nonnegative port index.");
        return index;
    }

    private static string CanvasEditCommand(NativeCanvasHost host,CanvasEditorIntent intent)
    {
        string[] f=intent.Fields;
        var kind=intent.Kind.ToString();
        string verb=CanvasVerb(kind,f.Length);
        foreach(var value in f)
            if(value==null||value.Length>8192||value.IndexOf('\0')>=0)
                throw new InvalidDataException("Invalid canvas edit field.");
        var scene=host.Document.Layout.Source;
        if(verb=="wire")
        {
            uint id=CanvasStableId(f[0]),target=CanvasStableId(f[2]);
            int from=CanvasPortIndex(f[1]),to=CanvasPortIndex(f[3]);
            var a=scene.Nodes.FirstOrDefault(q=>q.Id==id);var b=scene.Nodes.FirstOrDefault(q=>q.Id==target);
            if(a==null||b==null)throw new InvalidDataException("The endpoints no longer belong to this canvas.");
            if(!intent.ManualConnection&&(a.Outputs<=from||b.Inputs<=to))
                throw new InvalidDataException("Connect actual known output and input handles, or explicitly enter the indices.");
        }
        if(verb=="move"||verb=="rename"||verb=="remove"||verb=="configure")
        {
            uint id=CanvasStableId(f[0]);
            if(!scene.Nodes.Any(q=>q.Id==id))throw new InvalidDataException("The selected node no longer belongs to this canvas.");
        }
        if(verb=="disconnect")
        {
            uint id=CanvasStableId(f[0]);
            if(!scene.Wires.Any(q=>q.Id==id))throw new InvalidDataException("The selected wire no longer belongs to this canvas.");
        }
        return f.Length==0?verb:verb+"\0"+String.Join("\0",f);
    }

    private bool CurrentCanvasEdit(DocumentTab doc,NativeCanvasHost host,NativeCanvasDocument working,
        NativeCanvasTicket ticket,CanvasWorker worker)
    {
        return NativeCanvasOwned(doc,host)&&Object.ReferenceEquals(working,host.Document)&&
            Object.ReferenceEquals(worker,host.Worker)&&working.IsCurrent(ticket);
    }

    private string ReadCanvasCut(IList<uint> ids)
    {
        if(ids.Count==0)return "0";
        var prefix=String.Join(", ",ids.Take(8).Select(id=>id.ToString(CultureInfo.InvariantCulture)));
        return ids.Count.ToString(CultureInfo.InvariantCulture)+" ["+prefix+(ids.Count>8?", …":"")+"]";
    }

    private void DescribeCanvasCopy(DocumentTab doc,NativeCanvasHost host,CanvasDuplicateReceipt receipt)
    {
        string count=receipt.Nodes.Count.ToString(CultureInfo.InvariantCulture);
        string inner=receipt.Connections.Count.ToString(CultureInfo.InvariantCulture);
        string incoming=ReadCanvasCut(receipt.OmittedIncoming),outgoing=ReadCanvasCut(receipt.OmittedOutgoing);
        CanvasNote(doc,host,Caption("Copied "+count+" blocks and "+inner+" internal wires. Not copied: incoming "+incoming+
            "; outgoing "+outgoing+". Reconnect the cut ports explicitly.",
            "已复制 "+count+" 个块和 "+inner+" 条内部连线。未复制：输入 "+incoming+"；输出 "+outgoing+"。请明确重新连接断开的端口。"));
    }

    private async Task HandleCanvasIntent(DocumentTab doc,NativeCanvasHost host,CanvasEditorIntent intent)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||intent.Token!=host.Document.ViewToken||host.Document.Busy||busy)return;
        string kind=intent.Kind.ToString();
        if(kind=="New"){await Ui(()=>OpenIndependentCanvas(null));return;}
        if(kind=="ShowSavedSource")
        {
            if(host.SavedSourcePage==null)CanvasNote(doc,host,Caption("No published source for this draft.","此草稿没有已发布源。"));
            else host.Pages.SelectedTab=host.SavedSourcePage;
            return;
        }
        if(kind=="SaveDraft"||kind=="SaveProject")
        {
            await Ui(()=>ChooseNativeCanvasSave(doc,host,kind=="SaveDraft"));return;
        }

        if(host.Document.IsHierarchy)
        {await HandleHierarchyLayoutIntent(doc,host,intent);return;}

        var working=host.Document;
        if(host.Worker==null||!host.Worker.IsUsable)
        {CanvasNote(doc,host,Caption("The worker ended. Save the last accepted draft and reopen it to continue.",
            "画布进程已结束。可先另存上次确认的草稿，再重开继续。"));RefreshControls();return;}
        bool duplicate=intent.Kind==CanvasEditorIntentKind.Duplicate;
        var activeScope=host.Live==null||host.Live.Run==null?null:host.Live.Run.Mark;
        if(duplicate&&(!host.NativeShapes||activeScope!=null&&activeScope.Status==CanvasWaveStatus.Running))
        {
            CanvasNote(doc,host,Caption("Copy needs a paused or stopped Canvas worker with verified ports.",
                "复制需暂停或停止画布，并已核验端口。"));return;
        }
        string command=null;
        if(!duplicate)
        {
            try{command=CanvasEditCommand(host,intent);}
            catch(InvalidDataException ex){CanvasNote(doc,host,ex.Message);return;}
        }
        var worker=host.Worker;
        var ticket=working.Begin(intent.Token);
        if(ticket==null)return;
        RefreshControls();
        try
        {
            CanvasDuplicatePlan copy=null;
            if(duplicate)
            {
                // No mutation was sent yet. A rejected plan leaves both history and Scope alone.
                try
                {
                    copy=CanvasDuplicatePlan.Create(working.Layout.Source,ticket.ConfirmedText,
                        intent.DuplicateNodes,intent.DuplicateDx,intent.DuplicateDy);
                    command=copy.Command;
                }
                catch(InvalidDataException ex){CanvasNote(doc,host,ex.Message);return;}
                catch(ArgumentException ex){CanvasNote(doc,host,ex.Message);return;}
            }
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            var reply=await worker.ApplyAndConfirmAsync(command);
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            if(!reply.IsOk){CanvasNote(doc,host,reply.RequestError);return;}
            string confirmed=worker.ConfirmedDraft;
            CanvasDuplicateReceipt copied=null;
            var response=reply;
            if(copy!=null)
            {
                // A copy reply is a receipt, never a scene, and the same worker
                // must also prove its exact post-edit snapshot and declared ports.
                copied=copy.ReadReceipt(reply);
                response=await worker.RequestAsync("snapshot");
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
                if(!response.IsOk)throw new InvalidDataException(response.RequestError);
            }
            var packet=await DecodeNativeCanvas(host,response,copy!=null);
            if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            IList<uint> cloneIds=copy==null?null:copy.Confirm(copied,packet.Layout.Source,confirmed);
            // A deterministic gate is only installed by the isolated native
            // harness. A normal Workbench never pauses publication here.
            var waitForTest=testCanvasCopyBeforePublish;
            if(copy!=null&&waitForTest!=null)
            {
                await waitForTest();
                if(!CurrentCanvasEdit(doc,host,working,ticket,worker))return;
            }
            // Normal field acknowledgements belong to the old binding token.
            // A copy never acknowledges unrelated unapplied field input.
            if(copy==null)host.View.Acknowledge(intent);
            if(!working.AcceptEdit(ticket,confirmed,packet.Layout,packet.Dt,packet.End,packet.Solver,packet.Undo,packet.Redo))return;
            ResetCanvasLive(host,false,false);
            host.Note=null;doc.Revision++;
            ClearDocumentResult(doc);InvalidateDraftCheck(doc);InvalidateWorkspace(doc);
            InvalidateGainProperties(doc);InvalidateBindings(doc);InvalidateNativeDebug(doc);
            CancelScienceRevision(doc);
            BindCanvasView(host,false);
            if(copy!=null)
            {
                // A focus/selection change is allowed to suppress only the
                // remap. The proven transaction remains in its original tab.
                if(doc==Active)host.View.SelectVerifiedCopies(working.ViewToken,intent,cloneIds);
                DescribeCanvasCopy(doc,host,copied);
            }
            SetTabTitle(doc);
            if(doc==Active)PresentNativeCanvas(doc);
        }
        catch(Exception ex)
        {
            if(CurrentCanvasEdit(doc,host,working,ticket,worker))
            {
                host.Worker=null;
                working.InvalidateWorker();host.View.ResetFocus();
                ResetCanvasLive(host,false,false);
                BindCanvasView(host,false);
                if(worker!=null)ReleaseCanvasWorker(worker);
                CanvasNote(doc,host,Caption("Canvas request failed. Only the last accepted draft was kept; this worker's run and undo history are unavailable. ",
                    "画布请求失败。仅保留上次确认的草稿；此工作进程的运行结果及撤销记录不可用。")+ex.GetBaseException().Message);
            }
        }
        finally
        {
            working.Finish(ticket);
            if(!IsDisposed&&!Disposing)RefreshControls();
        }
    }

    private async Task ChooseNativeCanvasSave(DocumentTab doc,NativeCanvasHost host,bool draft)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||host.Document.Busy)return;
        if(host.Document.IsHierarchy&&(draft||!HierarchyOnVerifiedRoot(host)))
        {CanvasNote(doc,host,Caption("Return to root to save the verified hierarchy as a new .ruaw.","请返回根视图，将已校验层级另存为新的 .ruaw。"));return;}
        long openingView=host.Document.ViewToken;
        var openingDocument=host.Document;
        if(host.View.HasUnappliedInputs&&MessageBox.Show(this,
            Caption("Unapplied fields are not part of the draft. Save only the last accepted canvas?",
                "尚未应用的填写不会写入。只另存上次确认的画布？"),Caption("Unapplied fields","尚未应用"),
                MessageBoxButtons.YesNo,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2)!=DialogResult.Yes)return;
        if(!draft&&host.Document.Layout.Source.Diagnostic!=null)
        {CanvasNote(doc,host,Caption("This draft is incomplete. Choose Save Draft As.","草稿未编译通过，请选择另存草稿。"));return;}
        string suffix=draft?".canvas":".ruaw";
        string stem=Path.GetFileNameWithoutExtension(host.Document.DraftPath??doc.Path??"canvas");
        using(var dialog=new SaveFileDialog
        {
            Filter=draft?Caption("Canvas drafts|*.canvas","画布草稿|*.canvas"):Caption("RUAT projects|*.ruaw","RUAT 工程|*.ruaw"),
            DefaultExt=suffix.Substring(1),AddExtension=true,OverwritePrompt=false,CheckPathExists=true,
            Title=draft?Caption("Save Draft As (new file only)","另存草稿（仅新文件）"):
                Caption("Save Canvas Project As (new file only)","另存画布工程（仅新文件）"),
            FileName=stem+(draft?"-draft":"-canvas")+suffix
        })
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK)return;
            if(!NativeCanvasOwned(doc,host)||doc!=Active||!Object.ReferenceEquals(openingDocument,host.Document)||
                openingView!=host.Document.ViewToken)return;
            await SaveNativeCanvas(doc,host,dialog.FileName,draft,ConfirmCanvasReferenceDetach);
        }
    }

    private bool ConfirmCanvasReferenceDetach()
    {
        return MessageBox.Show(this,Caption("The edited model no longer matches the pinned reference. Save the new copy without that reference? The original is not changed.",
            "修改后的模型不再适用固定参考。要仅在新副本中去掉参考吗？原工程不变。"),
            Caption("Reference for new project","新工程的参考"),MessageBoxButtons.YesNo,MessageBoxIcon.Warning,
            MessageBoxDefaultButton.Button2)==DialogResult.Yes;
    }

    private async Task<bool> SaveNativeCanvas(DocumentTab doc,NativeCanvasHost host,string destination,bool draft,Func<bool> confirmDetach)
    {
        if(!NativeCanvasOwned(doc,host)||doc!=Active||host.Document.Busy)return false;
        destination=PlainLocalCanvasPath(destination,draft?".canvas":".ruaw",false);
        foreach(var item in documents)
            if(item!=doc&&(String.Equals(item.Path,destination,StringComparison.OrdinalIgnoreCase)||
                (item.NativeCanvas!=null&&String.Equals(item.NativeCanvas.Document.DraftPath,destination,StringComparison.OrdinalIgnoreCase))))
                throw new InvalidOperationException("That destination already belongs to another open tab.");
        var original=host.Document;
        if(original.IsHierarchy&&(draft||!HierarchyOnVerifiedRoot(host)))return false;
        if(!draft&&!CanSaveCanvasProject(host))throw new InvalidOperationException("The current draft is not executable.");
        var ticket=original.Begin(original.ViewToken);
        if(ticket==null)return false;
        RefreshControls();
        try
        {
            if(draft)
            {
                var result=await engine.Request(new[]{"session-canvas-draft",destination},ticket.ConfirmedText);
                if(result.Code!=0)throw new InvalidDataException(result.Text.Trim());
                var saved=JsonView.Parse(result.Text);
                if(Convert.ToInt32(saved["schema"],CultureInfo.InvariantCulture)!=1||
                    (string)saved["operation"]!="canvas-draft-save"||(string)saved["status"]!="draft_saved"||
                    (string)saved["format"]!="ruat-graph-document 1")
                    throw new InvalidDataException("The draft save was not confirmed in the expected format.");
                if(!NativeCanvasOwned(doc,host)||!Object.ReferenceEquals(original,host.Document)||!original.IsCurrent(ticket))return true;
                original.AcceptDraftSave(ticket,destination,Convert.ToInt32(saved["bytes"],CultureInfo.InvariantCulture));
                CanvasNote(doc,host,original.HasUnpublishedCanvas?
                    Caption("Saved an independent draft; the frozen engineering project was not changed.","已另存独立草稿，冻结工程未改变。"):
                    Caption("Saved an independent copy of the canvas.","已另存画布草稿。"));
                SetTabTitle(doc);
                return true;
            }
            string archive=original.FrozenEnvelope??"";
            string frame=engine.Utf8.GetByteCount(archive).ToString(CultureInfo.InvariantCulture)+"\n"+archive+ticket.ConfirmedText;
            string action=original.IsHierarchy?"session-hierarchy-save":"session-canvas-save";
            var output=await engine.Request(new[]{action,destination},frame);
            if(output.Code!=0)
            {
                var failed=JsonView.Parse(output.Text);
                var message=failed.ContainsKey("message")?failed["message"] as string:null;
                if(message==null||!message.StartsWith("P_CANVAS_REFERENCE model edited:",StringComparison.Ordinal)||!doc.HasReference)
                    throw new InvalidDataException(output.Text.Trim());
                if(!NativeCanvasOwned(doc,host)||!Object.ReferenceEquals(original,host.Document)||!original.IsCurrent(ticket)||
                    !confirmDetach())return false;
                if(!NativeCanvasOwned(doc,host)||!Object.ReferenceEquals(original,host.Document)||!original.IsCurrent(ticket))return false;
                output=await engine.Request(new[]{action,destination,"--detach-reference"},frame);
                if(output.Code!=0)throw new InvalidDataException(output.Text.Trim());
            }
            try
            {
                var saved=JsonView.Parse(output.Text);
                if((string)saved["status"]!="saved"||(string)saved["model"]!="ruat-graph 1")
                    throw new InvalidDataException("Static Canvas project publication was not recognized.");
                await ReopenPublishedCanvas(doc,host,original,ticket,destination);
            }
            catch(Exception ex)
            {
                CanvasNote(doc,host,Caption("New copy was saved but could not be reopened; this draft is retained. ",
                    "新副本已保存但无法重开；当前草稿仍保留。")+ex.GetBaseException().Message);
            }
            return true;
        }
        finally
        {
            original.Finish(ticket);
            if(!IsDisposed&&!Disposing)RefreshControls();
        }
    }

    private async Task ReopenPublishedCanvas(DocumentTab doc,NativeCanvasHost host,NativeCanvasDocument prior,
        NativeCanvasTicket ticket,string path)
    {
        if(!NativeCanvasOwned(doc,host)||!Object.ReferenceEquals(prior,host.Document)||!prior.IsCurrent(ticket))return;
        var captured=await engine.Request(new[]{"snapshot",path},null);
        if(captured.Code!=0)throw new InvalidDataException(captured.Text.Trim());
        int size=engine.Utf8.GetByteCount(captured.Text);
        CheckDocumentBudget(doc,size);
        if(size>NativeCanvasDocument.EnvelopeLimit)
            throw new InvalidDataException("The saved copy cannot reopen within the native Canvas envelope limit.");
        var info=await engine.Request(new[]{"session-inspect"},captured.Text);
        if(info.Code!=0)throw new InvalidDataException("The new project's frozen model could not be validated.");
        string verified,mirror;
        if(prior.IsHierarchy)
        {
            if(!HierarchyOnVerifiedRoot(host))throw new InvalidDataException("The verified hierarchy root is no longer current.");
            verified=await HierarchySource(captured.Text);
            mirror=host.HierarchyRoot.RootSource;
        }
        else
        {
            var raw=await engine.Request(new[]{"session-source-framed"},captured.Text);
            if(raw.Code!=0||!raw.Text.StartsWith("ruat-source 1\n",StringComparison.Ordinal))
                throw new InvalidDataException("The new project's frozen model could not be validated.");
            verified=await CanvasSource(captured.Text,true);
            mirror=raw.Text.Substring("ruat-source 1\n".Length);
        }
        if(!String.Equals(verified,ticket.ConfirmedText,StringComparison.Ordinal))
            throw new InvalidDataException("The reopened static asset is not the exact published Canvas draft.");
        var report=JsonView.Parse(info.Text);
        if(!NativeCanvasOwned(doc,host)||!Object.ReferenceEquals(prior,host.Document)||!prior.IsCurrent(ticket))return;
        var newOwner=new NativeCanvasDocument(doc.Id,NativeCanvasOrigin.FrozenProject,prior.Layout,verified,
            captured.Text,mirror,null,prior.Dt,prior.End,prior.Solver,prior.IsHierarchy);
        newOwner.AdoptSuccessfulReopen(prior);
        try
        {
            host.Document=newOwner;
            host.Note=null;
            ApplyOpenedDocument(doc,path,null,captured.Text,mirror,report,info.Text,
                DraftStore.Key(path,null),DraftStore.Digest(captured.Text),size);
            EnsureSavedCanvasMirror(doc,host);
            ResetCanvasLive(host,false,false);
            BindCanvasView(host,false);
            host.Placement=null;
            CanvasNote(doc,host,Caption("Saved and reopened a matching new Canvas project.","已另存并重开匹配的新画布工程。"));
            SetTabTitle(doc);
        }
        catch
        {
            host.Document=prior;
            throw;
        }
    }

    private void EnsureSavedCanvasMirror(DocumentTab doc,NativeCanvasHost host)
    {
        if(host.SavedSourcePage==null)
        {
            host.SavedSourcePage=new TabPage(Caption("Saved source (read-only)","已保存源（只读）"));
            host.Pages.TabPages.Add(host.SavedSourcePage);
        }
        if(!Object.ReferenceEquals(doc.Editor.Parent,host.SavedSourcePage))
        {
            ConfigureText(doc.Editor,true);
            host.SavedSourcePage.Controls.Add(doc.Editor);
        }
        doc.Editor.ReadOnly=true;
    }

    private void RetireNativeCanvas(DocumentTab doc)
    {
        var host=doc.NativeCanvas;
        if(host==null)return;
        RetireCanvasLive(host);
        host.Document.Retire();host.View.ResetFocus();doc.NativeCanvas=null;
        if(host.Worker!=null){var worker=host.Worker;host.Worker=null;ReleaseCanvasWorker(worker);}
        if(host.SavedSourcePage==null)doc.Editor.Dispose();
    }

    private bool HandleCanvasHistoryKey(Keys keys)
    {
        var host=Active.NativeCanvas;
        return host!=null&&host.View.TryHandleHistoryKey(keys);
    }
}

