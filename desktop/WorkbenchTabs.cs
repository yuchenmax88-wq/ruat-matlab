using System;
using System.Collections.Generic;
using System.IO;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class DocumentTab
    {
        internal readonly Guid Id = Guid.NewGuid();
        internal readonly NativeSourceEditor Editor = new NativeSourceEditor();
        internal TabPage Page;
        internal string Path, Catalog, Snapshot, Initial, Status, Console, RecoveryMessage;
        internal bool Dirty, HasReference, IsGraph, IsScript;
        internal ScienceDocument Science=new ScienceDocument();
        internal ScienceProjectTab<ScienceLegacy> Archive;
        internal NativeCanvasHost NativeCanvas;
        internal long Revision;
        internal DraftCheck SourceCheck;
        internal long? CheckPendingAt;
        internal string WorkspaceInput="vars", WorkspaceMessage, WorkspaceSelection;
        internal List<VariableInfo> WorkspaceVariables;
        internal VariableView WorkspaceValue;
        internal bool HasAttachedWorkspace;
        internal string WorkspacePatch;
        internal BindingPage StoredBindings;
        internal GainPage Gains;
        internal string GainSelection,GainMessage;
        internal string DebugNote;
        internal string BindingNote;
        internal int SelectedBinding=-1;
        internal int SnapshotBytes, Channel;
        internal IDictionary<string, object> Inspection, View, RunReport;
        internal string DraftKey, BaseDigest, LastPersisted;
        internal Guid DraftId;
        internal DraftEntry OwnedDraft, RecoveredDraft;
        internal DateTime? DraftDue;
        internal long DraftScheduledRevision;
        internal int DraftRetries;
    }

    private enum Departure { Keep, Discard, Cancel }
    private const int MaxTabs=8;
    // Envelopes are immutable strings. Limit their aggregate UTF-8 size when
    // more than one document is open without reducing the single-file limit.
    private const long MultiSnapshotBytes=64L*1024*1024;
    private readonly List<DocumentTab> documents=new List<DocumentTab>();
    private readonly DocumentTab emptyDocument=new DocumentTab();
    private readonly TabControl documentTabs=new TabControl();
    private readonly Button closeTabButton=new Button(), undoTabButton=new Button();
    private DocumentTab displayed;
    private bool allowTabDuringRequest;
    private DocumentTab Active
    {
        get { return documentTabs.SelectedTab==null ? emptyDocument : (DocumentTab)documentTabs.SelectedTab.Tag; }
    }
    private TextBox source { get { return Active.Editor; } }
    private string current { get { return Active.Path; } }
    private string snapshot { get { return Active.Snapshot; } }
    private string initialSource { get { return Active.Initial; } }
    private bool dirty { get { return Active.Dirty; } set { Active.Dirty=value; } }
    private bool hasReference { get { return Active.HasReference; } }
    private bool isGraph { get { return Active.IsGraph; } }

    private void InstallDocuments(SplitterPanel editorHost, FlowLayoutPanel buttons)
    {
        ButtonLabel(undoTabButton,"Undo"); undoTabButton.Width=67;
        ButtonLabel(redoTabButton,"Redo"); redoTabButton.Width=67;
        ButtonLabel(closeTabButton,"Close Tab"); closeTabButton.Width=88;
        undoTabButton.Click+=(o,e)=>Active.Editor.UndoSource();
        redoTabButton.Click+=(o,e)=>Active.Editor.RedoSource();
        closeTabButton.Click+=(o,e)=>TryCloseTab(Active,AskDeparture);
        buttons.Controls.Add(undoTabButton);
        buttons.Controls.Add(redoTabButton);
        buttons.Controls.Add(closeTabButton);

        documentTabs.Dock=DockStyle.Fill;
        documentTabs.ShowToolTips=true;
        documentTabs.AccessibleName="Open engineering documents";
        documentTabs.SelectedIndexChanged+=(o,e)=>DisplayActive();
        editorHost.Controls.Add(documentTabs);
        emptyDocument.Status="Open a versioned project or a source model.";
        displayed=emptyDocument;
    }

    private void CheckDocumentBudget(DocumentTab replacing,int incoming)
    {
        if(replacing==null && documents.Count>=MaxTabs)
            throw new InvalidOperationException("Close a tab before opening another (8-tab limit).");
        long total=incoming;
        int count=1;
        foreach(var doc in documents)
        {
            if(doc==replacing)continue;
            total+=doc.Archive==null?doc.SnapshotBytes:doc.Archive.ChargedBytes; count++;
        }
        if(count>1 && total>MultiSnapshotBytes)
            throw new InvalidOperationException("Open documents would exceed the 64 MiB model/science budget. Close a tab first.");
    }

    private void SetTabTitle(DocumentTab doc)
    {
        if(doc.Page==null)return;
        if(doc.Archive!=null)
        {
            doc.Page.Text=ArchiveTitle(doc)+(doc.Archive.Unsaved?" *":"");
            doc.Page.ToolTipText=doc.Archive.SavedPath??Caption("Frozen in memory, not saved","已冻结在内存中，尚未保存");
            return;
        }
        if(doc.NativeCanvas!=null&&doc.NativeCanvas.Document.Origin==NativeCanvasOrigin.StagedHierarchy&&doc.Path==null)
        {
            doc.Page.Text=Caption("Untitled hierarchy","未命名层级")+(HasUnsaved(doc)?" *":"");
            doc.Page.ToolTipText=Caption("Unsaved typed hierarchy","未保存的类型化层级");
            return;
        }
        if(doc.NativeCanvas!=null&&doc.NativeCanvas.Document.Origin!=NativeCanvasOrigin.FrozenProject&&
            doc.NativeCanvas.Document.Origin!=NativeCanvasOrigin.StagedHierarchy)
        {
            string draft=doc.NativeCanvas.Document.DraftPath;
            doc.Page.Text=(draft==null?Caption("Untitled Canvas","未命名画布"):Path.GetFileName(draft))+(HasUnsaved(doc)?" *":"");
            doc.Page.ToolTipText=draft??Caption("Independent native Canvas draft","独立原生画布草稿");
            return;
        }
        string caption=Path.GetFileName(doc.Path);
        if(documents.Exists(other=>other!=doc&&String.Equals(Path.GetFileName(other.Path),caption,StringComparison.OrdinalIgnoreCase)))
        {
            string folder=Path.GetFileName(Path.GetDirectoryName(doc.Path));
            caption+=" ["+(String.IsNullOrEmpty(folder)?doc.Path:folder)+"]";
        }
        doc.Page.Text=caption+(HasUnsaved(doc)?" *":"");
        doc.Page.ToolTipText=doc.Catalog==null?doc.Path:doc.Path+" | Catalog: "+doc.Catalog;
    }

    private void RefreshTitles()
    {
        foreach(var openDoc in documents)SetTabTitle(openDoc);
    }

    private void ApplyOpenedDocument(DocumentTab doc,string path,string catalog,string envelope,string raw,
        IDictionary<string,object> inspection,string inspectedJson,string key,string digest,int byteCount,bool script=false,
        NativeCanvasHost incomingHierarchy=null)
    {
        if(doc!=null&&doc.Archive!=null)throw new InvalidOperationException("Cannot replace a scientific archive with a model.");
        bool created=doc==null||incomingHierarchy!=null;
        if(created)
        {
            if(doc==null)doc=new DocumentTab();
            ConfigureText(doc.Editor,false);
            doc.Editor.Revision=()=>doc.Revision;
            doc.Editor.HistoryStateChanged+=()=>{if(!Disposing&&!IsDisposed&&doc==Active)RefreshSourceHistoryControls();};
            doc.Editor.TextChanged+=(o,e)=>{if(!syncing)SourceChanged(doc);};
            doc.Page=new TabPage {Tag=doc};
            doc.Page.Controls.Add(doc.Editor);
            ApplyColors(doc.Page,palette);
        }
        bool wasSyncing=syncing;
        syncing=true;
        try
        {
            doc.Path=path; doc.Catalog=catalog; doc.Snapshot=envelope; doc.SnapshotBytes=byteCount;
            doc.Inspection=inspection; doc.IsScript=script;
            doc.HasReference=!script&&inspection["reference"]!=null;
            // Preserve the complete edited source; UTF-8 size is checked without truncating.
            doc.IsGraph=!script&&(string)inspection["model"]=="ruat-graph 1";
            doc.HasAttachedWorkspace=false;
            if(!script)foreach(object asset in JsonView.List(inspection["assets"]))
                if((string)JsonView.Map(asset)["role"]=="workspace")doc.HasAttachedWorkspace=true;
            doc.WorkspacePatch=null;
            ResetScienceDocument(doc);
            doc.Editor.Text=raw; doc.Editor.ResetHistory();
            doc.Initial=doc.Editor.Text; doc.Dirty=false; doc.Revision++;
            InvalidateDraftCheck(doc);
            InvalidateWorkspace(doc);
            InvalidateBindings(doc);
            InvalidateGainProperties(doc);
            InvalidateNativeDebug(doc);
            doc.DraftKey=key; doc.BaseDigest=digest; doc.DraftId=Guid.NewGuid();
            doc.DraftDue=null; doc.DraftRetries=0; doc.OwnedDraft=null; doc.RecoveredDraft=null;
            doc.LastPersisted=null; doc.RecoveryMessage=null;
            doc.View=null; doc.RunReport=null; doc.Channel=-1;
            doc.Status=Caption("Opened and validated: ","已打开并校验：")+Path.GetFileName(path)+Caption(". Not yet run.","。尚未运行。");
            doc.Console=inspectedJson;
            if(script){doc.Status=Caption("Opened script. Not run. ","已打开脚本，未运行。")+Path.GetFileName(path);doc.Console=ScriptKind;}
            SetTabTitle(doc);
        }
        finally { syncing=wasSyncing; }
        if(created)
        {
            if(incomingHierarchy!=null)InstallTabCanvas(doc,incomingHierarchy,true);
            documents.Add(doc);
            documentTabs.TabPages.Add(doc.Page);
            documentTabs.SelectedTab=doc.Page;
        }
        RefreshTitles();
        DisplayActive();
    }

    private void DisplayActive()
    {
        var doc=Active;
        // Preserve per-tab presentation, including legacy event handlers'
        // contextual notes, when leaving a genuinely displayed document.
        if(displayed!=null && displayed!=doc && documents.Contains(displayed))
        {
            displayed.Status=state.Text;
            displayed.Console=output.Text;
            displayed.RecoveryMessage=recoveryState.Text;
            displayed.Channel=channels.SelectedIndex;
        }
        if(displayed!=null&&displayed!=doc&&displayed.NativeCanvas!=null)LoseHierarchyFocus(displayed.NativeCanvas);
        if(pendingScript!=null&&pendingScript.Owner!=doc)
            CancelScriptRun(pendingScript.Owner,true);
        ArchiveDocumentChanged(doc);
        displayed=doc;
        bool wasSyncing=syncing;
        syncing=true;
        try
        {
            RenderTree(doc);
            PresentResult(doc);
            PresentDraftCheck(doc);
            PresentWorkspace(doc);
            PresentBindings(doc);
            PresentGainProperties(doc);
            PresentNativeDebug(doc);
            PresentScience(doc);
            if(doc.Archive!=null&&ArchiveAuxiliaryPage(resultPages.SelectedTab))resultPages.SelectedTab=sciencePage;
            ActiveSourceToolsChanged(doc);
            state.Text=doc.Path==null&&doc.Archive==null?Caption("Open a versioned project or a source model.","打开版本化工程或源模型。"):doc.Status??"";
            output.Text=doc.Console??"";
            RefreshDocumentCaption();
            if(doc.Archive!=null)RecoveryNote(doc,Caption("Science archive: no source draft recovery.","科学工程不使用源文件草稿恢复。"));
            else if(doc.NativeCanvas!=null)PresentNativeCanvas(doc);
            else DescribeRecovery(doc,doc.RecoveryMessage);
        }
        finally { syncing=wasSyncing; }
        RefreshControls();
    }

    private void RenderTree(DocumentTab doc)
    {
        tree.Nodes.Clear(); bindings=null;
        if(doc.Archive!=null){RenderArchiveTree(doc);return;}
        if(doc.IsScript)
        {
            var script=tree.Nodes.Add(Path.GetFileName(doc.Path));
            script.Nodes.Add(ScriptKind);
            script.Nodes.Add(Caption("Run explicitly in a fresh workspace.","仅在明确点击运行后使用全新工作区。"));
            script.Expand();
            return;
        }
        if(doc.Inspection==null)
        {
            AddCaptionNode(tree.Nodes,"No project","未打开工程");
            return;
        }
        var info=doc.Inspection;
        var item=tree.Nodes.Add(Path.GetFileName(doc.Path));
        AddCaptionNode(item.Nodes,"Model: "+info["model"],"模型："+info["model"]);
        AddCaptionNode(item.Nodes,"Graph modules: "+info["blocks"],"图模块："+info["blocks"]);
        var vars=AddCaptionNode(item.Nodes,"Workspace variables (saved): "+info["workspace_variables"],"已保存的工作区变量："+info["workspace_variables"]);
        foreach(object value in JsonView.List(info["variables"]))
        {
            var v=JsonView.Map(value);
            var node=vars.Nodes.Add(v["name"]+"   "+v["rows"]+" × "+v["cols"]);
            node.Nodes.Add("Real preview: "+FormatArray(JsonView.List(v["real"])));
            if(v["imag"]!=null)node.Nodes.Add("Imag preview: "+FormatArray(JsonView.List(v["imag"])));
        }
        bindings=AddCaptionNode(item.Nodes,"Bound parameters (run to inspect)","绑定参数（运行后查看）");
        var assets=AddCaptionNode(item.Nodes,"Stored assets","已存资源");
        foreach(object entry in JsonView.List(info["assets"]))
        {
            var map=JsonView.Map(entry);
            assets.Nodes.Add(map["role"]+"  ·  "+map["bytes"]+" B");
        }
        if(doc.HasReference)AddCaptionNode(item.Nodes,"Pinned comparison reference (not audited)","固定对照参考（未审计）");
        else AddCaptionNode(item.Nodes,"No independent reference attached","未附独立参考");
        item.Expand();
    }

    private void PresentResult(DocumentTab doc)
    {
        bool wasSyncing=syncing;
        syncing=true;
        try
        {
            preview=null; channels.Items.Clear(); wave.Clear();
            if(bindings!=null)
            {
                bindings.Nodes.Clear();
                bindings.Tag=new Func<string>(()=>Caption("Bound parameters (run to inspect)","绑定参数（运行后查看）"));
                bindings.Text=((Func<string>)bindings.Tag)();
            }
            if(doc.View==null||doc.RunReport==null)return;
            var report=JsonView.Map(doc.RunReport["engine"]);
            if(bindings!=null&&report.ContainsKey("parameters"))
            {
                foreach(object item in JsonView.List(report["parameters"]))
                {
                    var p=JsonView.Map(item);
                    var node=bindings.Nodes.Add(p["name"]+" = "+p["value"]+" "+p["unit"]);
                    node.Nodes.Add("Source: "+p["source"]);
                    if(p.ContainsKey("record"))node.Nodes.Add("Locked record: "+p["record"]);
                    if(p.ContainsKey("conditions"))node.Nodes.Add("Conditions: "+p["conditions"]);
                    if(p.ContainsKey("review"))
                    {
                        node.Nodes.Add("Declared review: "+p["review"]+" (not verified here)");
                        if(p.ContainsKey("evidence"))node.Nodes.Add("Evidence: "+p["evidence"]);
                    }
                }
                bindings.Tag=new Func<string>(()=>Caption("Bound parameters (last run)","绑定参数（上次运行）"));
                bindings.Text=((Func<string>)bindings.Tag)();
            }
            preview=doc.View;
            foreach(object item in JsonView.List(preview["channels"]))
            {
                var signal=JsonView.Map(item);
                channels.Items.Add(signal["name"]+" ["+signal["unit"]+"]");
            }
            if(channels.Items.Count!=0)
                channels.SelectedIndex=Math.Max(0,Math.Min(doc.Channel,channels.Items.Count-1));
        }
        finally { syncing=wasSyncing; }
    }

    private void ClearDocumentResult(DocumentTab doc)
    {
        doc.View=null; doc.RunReport=null; doc.Channel=-1;
        if(doc==Active)PresentResult(doc);
    }

    private static bool NeedsCanvasDeparture(DocumentTab doc)
    {
        var host=doc.NativeCanvas;
        return host!=null&&(host.Document.Origin==NativeCanvasOrigin.FrozenProject||
            host.Document.Origin==NativeCanvasOrigin.StagedHierarchy)&&host.Document.HasUnpublishedCanvas;
    }

    private Departure AskDeparture(DocumentTab doc)
    {
        if(doc.NativeCanvas!=null)
        {
            if(doc.NativeCanvas.Document.IsHierarchy)
            {
                var answerHierarchy=MessageBox.Show(this,Caption("Discard unpublished hierarchy changes? Cancel to return to root and save a new .ruaw.",
                    "丢弃未另存的层级修改？取消后可返回根视图另存新的 .ruaw。"),Caption("Hierarchy changes","层级修改"),
                    MessageBoxButtons.OKCancel,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2);
                return answerHierarchy==DialogResult.OK?Departure.Discard:Departure.Cancel;
            }
            string prompt=NativeCanvasUnsaved(doc)?Caption("Close and discard the unpublished inputs or unsaved Canvas draft? Cancel to save a draft or a new project first.",
                "关闭并放弃未提交输入或未保存画布？可取消，先另存草稿或新工程。"):
                Caption("A separate draft is saved, but the old project does not include it. Close without publishing a new project?",
                "独立草稿已另存，旧工程不包含这些改动。仍关闭而不另存新工程？");
            var answerCanvas=MessageBox.Show(this,prompt,Caption("Canvas changes","画布改动"),MessageBoxButtons.OKCancel,
                MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2);
            return answerCanvas==DialogResult.OK?Departure.Discard:Departure.Cancel;
        }
        if(doc.Archive!=null)
        {
            var choice=MessageBox.Show(this,Caption("Discard the unsaved scientific project? No automatic archive was saved.",
                "放弃未另存的科学工程？没有自动保存这份归档。"),Caption("Unsaved science project","科学工程未保存"),
                MessageBoxButtons.OKCancel,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2);
            return choice==DialogResult.OK?Departure.Discard:Departure.Cancel;
        }
        if(doc.WorkspacePatch!=null)
        {
            var discard=MessageBox.Show(this,Caption("Discard the unsaved matrix cell and close this tab? Matrix drafts are not autosaved.",
                "放弃未保存的单元格修改并关闭此标签页？矩阵草稿不会自动保存。"),
                Caption("Unsaved matrix cell","有未保存的单元格"),MessageBoxButtons.OKCancel,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2);
            return discard==DialogResult.OK?Departure.Discard:Departure.Cancel;
        }
        var answer=MessageBox.Show(this,
            String.Format(Caption("Keep edits to {0} as a private recovery copy?\n\nYes: keep a draft and close.\nNo: discard this tab's edits.\nCancel: leave the tab open.",
                "将对 {0} 的修改保留为私有恢复草稿？\n\n是：保存草稿并关闭。\n否：放弃此标签页的修改。\n取消：保留标签页。"),Path.GetFileName(doc.Path)),
            Caption("Unsaved changes","有未保存的修改"),MessageBoxButtons.YesNoCancel,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button3);
        if(answer==DialogResult.Yes)return Departure.Keep;
        if(answer==DialogResult.No)return Departure.Discard;
        return Departure.Cancel;
    }

    private bool FinalizeDeparture(DocumentTab doc,Departure action)
    {
        if(doc.NativeCanvas!=null)return action==Departure.Discard; // never delete files or text recovery
        if(doc.Archive!=null)return action==Departure.Discard;
        if(doc.WorkspacePatch!=null)return action==Departure.Discard;
        if(!doc.Dirty)return true;
        if(action==Departure.Keep)return PersistDraft(doc,true);
        if(action==Departure.Discard)
        {
            string problem=RemoveCopies(doc.DraftKey,doc.OwnedDraft,doc.RecoveredDraft);
            if(problem!=null){RecoveryNote(doc,problem);return false;}
            doc.OwnedDraft=null; doc.RecoveredDraft=null; doc.DraftDue=null;
            return true;
        }
        return false;
    }

    private bool TryCloseTab(DocumentTab doc,Func<DocumentTab,Departure> decide)
    {
        if(!documents.Contains(doc) || (busy&&!allowTabDuringRequest)||(doc.NativeCanvas!=null&&doc.NativeCanvas.Document.Busy))return false;
        if((HasUnsaved(doc)||NeedsScienceDeparture(doc)||NeedsCanvasDeparture(doc))&&!FinalizeDeparture(doc,decide(doc)))return false;
        if(archiveController!=null)archiveController.Close(doc.Id);
        CancelScienceRevision(doc);
        CancelScriptRun(doc,false); doc.Revision++; doc.DraftDue=null;
        doc.Editor.ResetHistory();
        InvalidateWorkspace(doc);
        InvalidateGainProperties(doc);
        InvalidateNativeDebug(doc);
        RetireNativeCanvas(doc);
        documents.Remove(doc);
        documentTabs.TabPages.Remove(doc.Page);
        doc.Page.Dispose();
        RefreshTitles();
        DisplayActive();
        return true;
    }

    private bool CloseAllDocuments(Func<DocumentTab,Departure> decide)
    {
        // Resolve every Cancel first, before removing any recovery record.
        if(documents.Exists(doc=>doc.NativeCanvas!=null&&doc.NativeCanvas.Document.Busy))return false;
        var actions=new List<KeyValuePair<DocumentTab,Departure>>();
        foreach(var doc in documents)
        {
            if(!HasUnsaved(doc)&&!NeedsScienceDeparture(doc)&&!NeedsCanvasDeparture(doc))continue;
            var chosen=decide(doc);
            if(chosen==Departure.Cancel)return false;
            actions.Add(new KeyValuePair<DocumentTab,Departure>(doc,chosen));
        }
        foreach(var pair in actions)
            if(pair.Value==Departure.Keep&&!FinalizeDeparture(pair.Key,pair.Value))return false;
        foreach(var pair in actions)
            if(pair.Value==Departure.Discard&&!FinalizeDeparture(pair.Key,pair.Value))return false;
        return true;
    }

    private void SwitchDocument(int direction)
    {
        if(!documentTabs.Enabled||documentTabs.TabCount<2)return;
        int count=documentTabs.TabCount;
        documentTabs.SelectedIndex=(documentTabs.SelectedIndex+count+direction)%count;
    }
}

