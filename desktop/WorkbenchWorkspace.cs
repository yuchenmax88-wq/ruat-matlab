using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class VariableInfo
    {
        internal string Name,Dtype,Unit;
        internal int Rows,Cols;
        internal string Shape {get{return Rows.ToString(CultureInfo.InvariantCulture)+" x "+Cols.ToString(CultureInfo.InvariantCulture);}}
        internal static VariableInfo Decode(object raw)
        {
            var item=JsonView.Map(raw);
            return new VariableInfo {Name=(string)item["name"],Dtype=(string)item["dtype"],Unit=(string)item["unit"],
                Rows=Positive(item,"rows"),Cols=Positive(item,"cols")};
        }
    }

    private sealed class VariableView
    {
        internal VariableInfo Info;
        internal int Row,Col,Rows,Cols;
        internal IList Real,Imag;

        internal static VariableView Decode(IDictionary<string,object> data)
        {
            var tile=new VariableView{Info=VariableInfo.Decode(data["item"]),
                Row=Positive(data,"row"),Col=Positive(data,"col"),Rows=Positive(data,"rows"),Cols=Positive(data,"cols"),
                Real=JsonView.List(data["real"]),Imag=data["imag"]==null?null:JsonView.List(data["imag"])};
            if(tile.Rows>8||tile.Cols>8||tile.Row+tile.Rows-1>tile.Info.Rows||
                tile.Col+tile.Cols-1>tile.Info.Cols||tile.Real.Count!=tile.Rows*tile.Cols||
                (tile.Imag!=null&&tile.Imag.Count!=tile.Real.Count))
                throw new InvalidDataException("Invalid bounded workspace view returned by the engine.");
            return tile;
        }

        internal string Cell(int r,int c)
        {
            int i=r*Cols+c;
            string real=(string)Real[i];
            if(Imag==null)return real;
            string im=(string)Imag[i];
            return im.StartsWith("-",StringComparison.Ordinal)?real+" - "+im.Substring(1)+"i":real+" + "+im+"i";
        }
    }

    private sealed class InspectionRequest : IDisposable
    {
        internal readonly DocumentTab Document;
        internal readonly long Revision;
        internal readonly CancellationTokenSource CancelSource=new CancellationTokenSource();
        internal InspectionRequest(DocumentTab doc){Document=doc; Revision=doc.Revision;}
        public void Dispose(){CancelSource.Dispose();}
    }

    // A value here is a read-only display, not a VariableView, ans, history entry,
    // or patch. Tab ownership comes from the weak key; no second source is saved.
    private sealed class ScalarWorkspaceView
    {
        internal string Input="",Expression,Value,Bits,Note,SourceDigest,SourcePath;
        internal long ValueRevision;
    }

    private sealed class ScalarWorkspaceRequest : IDisposable
    {
        internal readonly DocumentTab Document;
        internal readonly long Revision;
        internal readonly string Snapshot,Path,SourceDigest,Expression;
        internal readonly CancellationTokenSource Cancel=new CancellationTokenSource();
        internal ScalarWorkspaceRequest(DocumentTab doc,string text)
        {Document=doc;Revision=doc.Revision;Snapshot=doc.Snapshot;Path=doc.Path;SourceDigest=doc.BaseDigest;Expression=text;}
        public void Dispose(){Cancel.Dispose();}
    }

    private static int Positive(IDictionary<string,object> map,string key)
    {
        object value=map[key];
        if(!(value is int)||(int)value<1||(int)value>100000)throw new InvalidDataException("Invalid workspace shape.");
        return (int)value;
    }

    private readonly TextBox workspaceCommand=new TextBox(),workspaceInfo=new TextBox();
    private readonly Button workspaceList=new Button(),workspaceSubmit=new Button(),workspaceCancel=new Button();
    private readonly ListView workspaceVars=new ListView();
    private readonly DataGridView workspaceValues=new DataGridView();
    private TabPage workspacePage,workspaceScalarPage;
    private InspectionRequest pendingInspection;
    private ScalarWorkspaceRequest pendingScalarWorkspace;
    private bool renderingWorkspace,renderingScalarWorkspace,positioningWorkspaceStatus;
    private readonly ConditionalWeakTable<DocumentTab,ScalarWorkspaceView> scalarWorkspace=
        new ConditionalWeakTable<DocumentTab,ScalarWorkspaceView>();
    private readonly TextBox workspaceExpression=new TextBox(),workspaceScalarResult=new TextBox();
    private readonly Label workspaceScalarNote=new Label();
    private readonly Button workspaceEvaluate=new Button(),workspacePreviewEntry=new Button(),
        workspacePreviewBack=new Button(),workspacePreviewCancel=new Button();

    private void InstallWorkspacePanel(TabControl tabs)
    {
        workspacePage=new TabPage("Workspace");
        var actions=new TableLayoutPanel {Dock=DockStyle.Top,Height=37,ColumnCount=4,RowCount=1,Padding=new Padding(3)};
        actions.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        for(int i=0;i<3;i++)actions.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,83));
        ButtonLabel(workspaceList,"List");
        ButtonLabel(workspaceSubmit,"Inspect");
        ButtonLabel(workspaceCancel,"Cancel");
        workspaceList.AccessibleName="List saved workspace variables";
        workspaceSubmit.AccessibleName="Run a read-only workspace query";
        workspaceCancel.AccessibleName="Cancel pending workspace query";
        workspaceCommand.Dock=DockStyle.Fill;
        workspaceCommand.MaxLength=128;
        workspaceCommand.AccessibleName="Read-only workspace command";
        actions.Controls.Add(workspaceCommand,0,0);
        actions.Controls.Add(workspaceList,1,0);
        actions.Controls.Add(workspaceSubmit,2,0);
        actions.Controls.Add(workspaceCancel,3,0);
        foreach(var button in new[]{workspaceList,workspaceSubmit,workspaceCancel})button.Dock=DockStyle.Fill;

        // Keep the original 26px help band. Only its right end is a
        // navigation affordance; the preview never eats matrix-grid height.
        var help=new TableLayoutPanel{Dock=DockStyle.Top,Height=26,ColumnCount=2,RowCount=1,Margin=Padding.Empty};
        help.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        help.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,128));
        var usage=new Label{Name="WorkspaceCommandHelp",Dock=DockStyle.Fill,Padding=new Padding(6,4,0,0),AutoEllipsis=true};
        Translate(usage,"vars | show NAME [ROW COL ROWS COLS] (1-based, max 8 x 8)",
            "vars 或 show NAME [ROW COL ROWS COLS]（从 1 起，最多 8 × 8）");
        help.Controls.Add(usage,0,0);
        workspacePreviewEntry.Name="WorkspaceOpenScalarPreview";
        workspacePreviewEntry.Dock=DockStyle.Fill;workspacePreviewEntry.Margin=new Padding(3,0,3,1);
        Translate(workspacePreviewEntry,"Scalar preview...","标量预览…","Open the separate read-only scalar preview page","打开独立的只读标量预览页");
        help.Controls.Add(workspacePreviewEntry,1,0);
        workspacePreviewEntry.Click+=(s,e)=>{
            RevealResultDock();tabs.SelectedTab=workspaceScalarPage;
            if(workspaceExpression.Enabled)workspaceExpression.Focus();
        };
        ConfigureText(workspaceInfo,true);
        workspaceInfo.Dock=DockStyle.Bottom; workspaceInfo.Height=53;
        workspaceInfo.WordWrap=true; workspaceInfo.ScrollBars=ScrollBars.Vertical;
        workspaceInfo.AccessibleName="Workspace inspection status";

        var split=new SplitContainer { Dock=DockStyle.Fill, FixedPanel=FixedPanel.Panel1, SplitterWidth=5 };
        split.Size=new System.Drawing.Size(900,250);
        split.Panel1MinSize=120;
        split.Panel2MinSize=120;
        split.SplitterDistance=370;
        workspaceVars.Dock=DockStyle.Fill; workspaceVars.View=View.Details; workspaceVars.MultiSelect=false;
        workspaceVars.FullRowSelect=true; workspaceVars.HideSelection=false;
        workspaceVars.AccessibleName="Saved workspace variables";
        workspaceVars.Columns.Add("Name",115);
        workspaceVars.Columns.Add("Type",91);
        workspaceVars.Columns.Add("Shape",77);
        workspaceVars.Columns.Add("Unit",70);
        split.Panel1.Controls.Add(workspaceVars);
        workspaceValues.Dock=DockStyle.Fill; workspaceValues.ReadOnly=true;
        workspaceValues.AllowUserToAddRows=false; workspaceValues.AllowUserToDeleteRows=false;
        workspaceValues.AllowUserToOrderColumns=false;
        workspaceValues.AutoSizeColumnsMode=DataGridViewAutoSizeColumnsMode.DisplayedCells;
        workspaceValues.RowHeadersWidth=65;
        workspaceValues.AccessibleName="Selected workspace value window";
        split.Panel2.Controls.Add(workspaceValues);
        InstallWorkspaceMatrixControls(split.Panel2);

        workspacePage.Controls.Add(split);
        workspacePage.Controls.Add(workspaceInfo);
        workspacePage.Controls.Add(help);
        workspacePage.Controls.Add(actions);
        tabs.TabPages.Add(workspacePage);
        EventHandler adaptStatus=(s,e)=>PositionWorkspaceStatus(actions,help,split);
        workspacePage.SizeChanged+=adaptStatus;
        workspaceValues.ColumnHeadersHeightChanged+=adaptStatus;
        workspaceValues.FontChanged+=adaptStatus;
        PositionWorkspaceStatus(actions,help,split);
        InstallScalarWorkspacePanel(tabs);

        workspaceCommand.TextChanged+=(s,e)=>{if(!renderingWorkspace)Active.WorkspaceInput=workspaceCommand.Text;};
        workspaceCommand.KeyDown+=(s,e)=>{
            if(e.KeyCode==Keys.Enter&&workspaceSubmit.Enabled){e.SuppressKeyPress=true; workspaceSubmit.PerformClick();}
        };
        workspaceList.Click+=async (s,e)=>await Ui(()=>InspectWorkspace("vars"),true);
        workspaceSubmit.Click+=async (s,e)=>{
            var input=workspaceCommand.Text;
            await Ui(()=>InspectWorkspace(input),true);
        };
        workspaceCancel.Click+=(s,e)=>CancelWorkspaceInspection();
        workspaceVars.SelectedIndexChanged+=(s,e)=>{
            if(!renderingWorkspace)Active.WorkspaceSelection=workspaceVars.SelectedItems.Count==1?
                (string)workspaceVars.SelectedItems[0].Tag:null;
        };
        workspaceVars.ItemActivate+=async (s,e)=>{
            if(!workspaceSubmit.Enabled||workspaceVars.SelectedItems.Count!=1)return;
            string query="show "+(string)workspaceVars.SelectedItems[0].Tag;
            await Ui(()=>InspectWorkspace(query),true);
        };
        PresentWorkspace(Active);
    }

    private void PositionWorkspaceStatus(Control actions,Control help,SplitContainer split)
    {
        if(positioningWorkspaceStatus||Disposing||IsDisposed||workspacePage.ClientSize.Height<=0)return;
        int editorHeight=0;
        foreach(Control control in split.Panel2.Controls)
            if(control!=workspaceValues&&control.Dock==DockStyle.Bottom)editorHeight+=control.Height;
        int normalGridHeight=workspacePage.ClientSize.Height-actions.Height-help.Height-workspaceInfo.Height-editorHeight;
        int usableGridHeight=workspaceValues.ColumnHeadersHeight+workspaceValues.RowTemplate.Height+6;
        // Move the existing status (read-only text, scroll and copy) beside the
        // grid only when the normal full-width position would hide a whole row.
        Control target=normalGridHeight<usableGridHeight?(Control)split.Panel1:workspacePage;
        var previous=workspaceInfo.Parent;
        if(previous==target||previous==null)return;
        positioningWorkspaceStatus=true;
        workspacePage.SuspendLayout();split.Panel1.SuspendLayout();
        try
        {
            target.Controls.Add(workspaceInfo);
            target.Controls.SetChildIndex(workspaceInfo,target.Controls.Count-1);
        }
        finally
        {
            try {split.Panel1.ResumeLayout(true);workspacePage.ResumeLayout(true);}
            finally {positioningWorkspaceStatus=false;}
        }
    }

    private void InstallScalarWorkspacePanel(TabControl tabs)
    {
        workspaceScalarPage=new TabPage("Scalar preview"){Name="WorkspaceScalarPage"};
        Translate(workspaceScalarPage,"Scalar preview","标量预览");
        var panel=new TableLayoutPanel{Name="WorkspaceScalarPreview",Dock=DockStyle.Top,Height=80,ColumnCount=2,RowCount=3,
            Padding=new Padding(3,0,3,0)};
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        panel.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,133));
        panel.RowStyles.Add(new RowStyle(SizeType.Absolute,29));
        panel.RowStyles.Add(new RowStyle(SizeType.Absolute,25));
        panel.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        workspaceExpression.Name="WorkspaceScalarExpression";
        workspaceExpression.Dock=DockStyle.Fill;workspaceExpression.MaxLength=128;
        workspaceExpression.AccessibleName="Read-only scalar expression";
        workspaceEvaluate.Name="WorkspaceEvaluatePreview";workspaceEvaluate.Dock=DockStyle.Fill;
        ButtonLabel(workspaceEvaluate,"Evaluate preview");
        Translate(workspaceEvaluate,"Evaluate preview","求值预览","Evaluate one read-only scalar expression","仅预览单个只读标量表达式");
        workspaceScalarResult.Name="WorkspaceScalarResult";workspaceScalarResult.ReadOnly=true;
        workspaceScalarResult.Dock=DockStyle.Fill;
        workspaceScalarResult.AccessibleName="Read-only scalar preview; does not change the workspace";
        shellCaptions.Add(()=>PresentScalarWorkspace(Active));
        workspaceScalarNote.Name="WorkspaceScalarNote";workspaceScalarNote.Dock=DockStyle.Fill;workspaceScalarNote.AutoEllipsis=true;
        panel.Controls.Add(workspaceExpression,0,0);panel.Controls.Add(workspaceEvaluate,1,0);
        panel.Controls.Add(workspaceScalarResult,0,1);panel.SetColumnSpan(workspaceScalarResult,2);
        panel.Controls.Add(workspaceScalarNote,0,2);panel.SetColumnSpan(workspaceScalarNote,2);
        workspaceExpression.TextChanged+=(s,e)=>{
            if(!renderingScalarWorkspace)ScalarWorkspace(Active).Input=workspaceExpression.Text;
        };
        // F6 still focuses vars/show. Enter in that earlier input keeps
        // Inspect; the new expression never runs on Enter or textbox edits.
        workspaceExpression.KeyDown+=(s,e)=>{if(e.KeyCode==Keys.Enter)e.SuppressKeyPress=true;};
        var navigation=new FlowLayoutPanel{Dock=DockStyle.Top,Height=35,WrapContents=false,AutoScroll=true};
        workspacePreviewBack.Name="WorkspaceBackToMatrix";workspacePreviewCancel.Name="WorkspaceCancelScalarPreview";
        ButtonLabel(workspacePreviewBack,"Back to Workspace");workspacePreviewBack.Width=143;
        ButtonLabel(workspacePreviewCancel,"Cancel preview");
        Translate(workspacePreviewBack,"Back to Workspace","返回工作区");
        Translate(workspacePreviewCancel,"Cancel preview","取消预览");
        navigation.Controls.Add(workspacePreviewBack);navigation.Controls.Add(workspacePreviewCancel);
        workspacePreviewBack.Click+=(s,e)=>{
            tabs.SelectedTab=workspacePage;
            if(workspaceCommand.Enabled)workspaceCommand.Focus();
        };
        workspacePreviewCancel.Click+=(s,e)=>CancelScalarWorkspace();
        workspaceScalarPage.Controls.Add(panel);workspaceScalarPage.Controls.Add(navigation);
        tabs.TabPages.Add(workspaceScalarPage);
        workspaceEvaluate.Click+=async (s,e)=>{
            var doc=Active;
            string text=workspaceExpression.Text;
            await Ui(()=>EvaluateWorkspaceScalar(doc,text),true);
        };
        tabs.SelectedIndexChanged+=(s,e)=>{
            var q=pendingScalarWorkspace;
            if(q!=null&&tabs.SelectedTab!=workspaceScalarPage)
                AbandonScalarWorkspace(q,Caption("Preview canceled after leaving the scalar page.","离开标量预览页后已取消求值预览。"));
        };
        Disposed+=(s,e)=>{
            var q=pendingScalarWorkspace;
            if(q!=null)q.Cancel.Cancel();
        };
    }

    private ScalarWorkspaceView ScalarWorkspace(DocumentTab doc)
    {
        return scalarWorkspace.GetValue(doc,key=>new ScalarWorkspaceView());
    }

    private static bool CanPreviewWorkspaceScalar(DocumentTab doc)
    {
        if(doc.Path==null||doc.Snapshot==null||String.IsNullOrEmpty(doc.BaseDigest)||doc.Dirty||
            !doc.IsGraph||!doc.HasAttachedWorkspace||doc.HasReference||doc.WorkspacePatch!=null||
            Path.GetExtension(doc.Path).Equals(".rusp",StringComparison.OrdinalIgnoreCase)||doc.Inspection==null)
            return false;
        object raw;
        if(!doc.Inspection.TryGetValue("assets",out raw))return false;
        var assets=raw as IList;
        if(assets==null)return false;
        int attached=0;
        foreach(var asset in assets)
        {
            var entry=asset as IDictionary<string,object>;
            object role;
            if(entry==null||!entry.TryGetValue("role",out role)||!(role is string))return false;
            if((string)role=="canvas")return false;
            if((string)role=="workspace")attached++;
        }
        return attached==1;
    }

    private static bool IsWorkspaceScalarInput(string text)
    {
        if(String.IsNullOrWhiteSpace(text)||text.Length>128)return false;
        foreach(char c in text)
            if(c<' '||c>'~'||c=='='||c==';'||c=='%')return false;
        return true;
    }

    private bool HandleWorkspaceKey(Keys key)
    {
        if(key==Keys.F6&&!Active.IsScript)
        {
            RevealResultDock();
            resultPages.SelectedTab=workspacePage;
            if(workspaceCommand.Enabled)workspaceCommand.Focus();
            return true;
        }
        if(key==Keys.Escape&&resultPages.SelectedTab==workspaceScalarPage&&workspacePreviewCancel.Enabled)
        {
            CancelScalarWorkspace();
            return true;
        }
        if(key==Keys.Escape&&resultPages.SelectedTab==workspacePage&&workspaceCancel.Enabled)
        {
            CancelWorkspaceInspection();
            return true;
        }
        return false;
    }

    private static bool HasSavedWorkspaceRevision(DocumentTab doc)
    {
        return doc.Path!=null&&!doc.IsScript&&!doc.Dirty;
    }

    private void RefreshWorkspaceControls(DocumentTab doc)
    {
        bool ready=!busy&&HasSavedWorkspaceRevision(doc);
        workspaceCommand.Enabled=workspaceSubmit.Enabled=workspaceList.Enabled=ready;
        var pending=pendingInspection;
        var scalar=pendingScalarWorkspace;
        workspaceCancel.Enabled=pending!=null&&pending.Document==doc&&pending.Revision==doc.Revision&&
            !pending.CancelSource.IsCancellationRequested;
        workspacePreviewCancel.Enabled=scalar!=null&&CurrentScalarWorkspace(scalar);
        workspacePreviewEntry.Enabled=workspaceExpression.Enabled=workspaceEvaluate.Enabled=!busy&&
            CanPreviewWorkspaceScalar(doc)&&pendingInspection==null&&pendingScalarWorkspace==null;
        RefreshMatrixControls(doc);
    }

    private void InvalidateWorkspace(DocumentTab doc)
    {
        doc.WorkspaceVariables=null;
        doc.WorkspaceSelection=null;
        doc.WorkspaceValue=null;
        doc.WorkspaceMessage=null;
        if(pendingInspection!=null&&pendingInspection.Document==doc)pendingInspection.CancelSource.Cancel();
        if(pendingScalarWorkspace!=null&&pendingScalarWorkspace.Document==doc)pendingScalarWorkspace.Cancel.Cancel();
        ScalarWorkspaceView result;
        if(scalarWorkspace.TryGetValue(doc,out result))
        {
            result.Expression=result.Value=result.Bits=result.SourceDigest=result.SourcePath=result.Note=null;
            result.ValueRevision=0;
        }
        if(doc==Active)PresentWorkspace(doc);
    }

    private void CancelWorkspaceInspection()
    {
        var pending=pendingInspection;
        if(pending==null||pending.Document!=Active||pending.Revision!=Active.Revision)return;
        pending.CancelSource.Cancel();
        Active.WorkspaceMessage="Workspace inspection canceled; no result applied.";
        PresentWorkspace(Active);
    }

    private string Origin(string origin)
    {
        if(origin=="attached")return "Attached saved workspace";
        if(origin=="embedded")return "Workspace embedded in saved model";
        if(origin=="none")return "No saved workspace";
        throw new InvalidDataException("Invalid source kind for workspace inspection.");
    }

    private async Task InspectWorkspace(string command)
    {
        var doc=Active;
        if(!HasSavedWorkspaceRevision(doc)||pendingInspection!=null)return;
        var q=new InspectionRequest(doc);
        pendingInspection=q; doc.WorkspaceInput=command; doc.WorkspaceValue=null;
        doc.WorkspaceMessage="Inspecting the saved workspace...";
        resultPages.SelectedTab=workspacePage;
        PresentWorkspace(doc);
        try
        {
            var args=doc.WorkspacePatch==null?new[]{"session-workspace",command}:new[]{"session-workspace-stage",doc.WorkspacePatch,command};
            var result=await engine.Request(args,doc.Snapshot,q.CancelSource.Token);
            if(q.CancelSource.IsCancellationRequested||!OpenRevision(doc,q.Revision)||doc.Dirty)return;
            var json=JsonView.Parse(result.Text);
            if(result.Code!=0)
            {
                object msg;
                throw new InvalidDataException(json.TryGetValue("message",out msg)?(string)msg:"Engine rejected the workspace query.");
            }
            if(!Object.Equals(json["operation"],"workspace-query")||!Object.Equals(json["schema"],1)||
                !Object.Equals(json["status"],"ok"))throw new InvalidDataException("Use the matching workspace engine binary.");
            var data=JsonView.Map(json["result"]);
            var origin=(doc.WorkspacePatch==null?"":"Unsaved copy of ")+Origin((string)json["origin"]);
            switch((string)data["kind"])
            {
                case "variables":
                    var items=JsonView.List(data["items"]);
                    if(items.Count>128)throw new InvalidDataException("Workspace variable limit.");
                    var variables=new List<VariableInfo>(items.Count);
                    foreach(object item in items)variables.Add(VariableInfo.Decode(item));
                    doc.WorkspaceVariables=variables;
                    doc.WorkspaceMessage=origin+": "+variables.Count+
                        " variable(s). Activate a row to inspect it. A dash means the snapshot does not record a unit.";
                    break;
                case "slice":
                    var tile=VariableView.Decode(data);
                    doc.WorkspaceValue=tile;
                    doc.WorkspaceMessage=origin+": "+tile.Info.Name+" ("+tile.Info.Dtype+", "+tile.Info.Shape+
                        "), rows "+tile.Row+" through "+(tile.Row+tile.Rows-1)+
                        ", columns "+tile.Col+" through "+(tile.Col+tile.Cols-1)+
                        (tile.Info.Unit==null?". Unit not stored.":". Unit: "+tile.Info.Unit+".");
                    break;
                default: throw new InvalidDataException("Unknown workspace result from engine.");
            }
        }
        catch(Exception ex)
        {
            if(!q.CancelSource.IsCancellationRequested&&OpenRevision(doc,q.Revision))
                doc.WorkspaceMessage="Workspace query not completed: "+ex.GetBaseException().Message;
        }
        finally
        {
            pendingInspection=null; q.Dispose();
            if(doc==Active)PresentWorkspace(doc);
            else RefreshWorkspaceControls(Active);
        }
    }

    private bool CurrentScalarWorkspace(ScalarWorkspaceRequest request)
    {
        var doc=request.Document;
        return !Disposing&&!IsDisposed&&Object.ReferenceEquals(pendingScalarWorkspace,request)&&
            !request.Cancel.IsCancellationRequested&&doc==Active&&resultPages.SelectedTab==workspaceScalarPage&&
            OpenRevision(doc,request.Revision)&&Object.ReferenceEquals(doc.Snapshot,request.Snapshot)&&
            doc.Path==request.Path&&doc.BaseDigest==request.SourceDigest&&CanPreviewWorkspaceScalar(doc);
    }

    private void CancelScalarWorkspace()
    {
        var preview=pendingScalarWorkspace;
        if(preview!=null&&CurrentScalarWorkspace(preview))
            AbandonScalarWorkspace(preview,Caption("Preview canceled; no value applied.","已取消求值预览，未应用结果。"));
    }

    private void AbandonScalarWorkspace(ScalarWorkspaceRequest request,string notice)
    {
        if(request.Cancel.IsCancellationRequested)return;
        request.Cancel.Cancel();
        if(!OpenRevision(request.Document,request.Revision))return;
        ScalarWorkspace(request.Document).Note=notice;
        if(request.Document==Active&&!Disposing&&!IsDisposed)
        {
            PresentScalarWorkspace(request.Document);
            RefreshWorkspaceControls(request.Document);
        }
    }

    private static void DecodeScalarWorkspace(DriverResult answer,out string value,out string bits)
    {
        if(answer.Text==null||answer.Text.Length>4096)throw new InvalidDataException("Unbounded workspace preview reply.");
        var envelope=JsonView.Parse(answer.Text);
        if(answer.Code!=0)
        {
            object reason;
            string text=envelope.TryGetValue("message",out reason)?reason as string:null;
            throw new InvalidDataException(String.IsNullOrEmpty(text)?"Engine rejected the scalar preview.":text);
        }
        if(!Object.Equals(envelope["schema"],1)||!Object.Equals(envelope["operation"],"workspace-eval-preview")||
            !Object.Equals(envelope["status"],"ok")||!Object.Equals(envelope["origin"],"frozen_attached")||
            !Object.Equals(envelope["read_only"],true))
            throw new InvalidDataException("Use the matching read-only workspace preview engine.");
        var result=JsonView.Map(envelope["result"]);
        value=result["value"] as string;bits=result["binary64"] as string;
        ulong pattern;
        if(!Object.Equals(result["kind"],"real_scalar")||!Object.Equals(result["dtype"],"float64")||result["unit"]!=null||
            value==null||value.Length>32||
            !Regex.IsMatch(value,@"\A-?[0-9]+(?:\.[0-9]+)?(?:e-?[0-9]+)?\z",RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(100))||
            bits==null||!Regex.IsMatch(bits,@"\A[0-9a-f]{16}\z",RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(100))||
            !UInt64.TryParse(bits,NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture,out pattern)||
            (pattern&0x7ff0000000000000UL)==0x7ff0000000000000UL||
            value.StartsWith("-",StringComparison.Ordinal)!=((pattern>>63)!=0)||
            ((pattern&0x7fffffffffffffffUL)==0)!=(value=="0"||value=="-0"))
            throw new InvalidDataException("Invalid finite scalar result or unexpected unit.");
        // Keep the Rust-authored round-trip text and bit pattern without
        // converting on the CLR, which can round tiny values and loses -0.
    }

    private async Task EvaluateWorkspaceScalar(DocumentTab doc,string expression)
    {
        if(doc!=Active||resultPages.SelectedTab!=workspaceScalarPage||!CanPreviewWorkspaceScalar(doc)||
            pendingInspection!=null||pendingScalarWorkspace!=null)return;
        var view=ScalarWorkspace(doc);
        if(!IsWorkspaceScalarInput(expression))
        {
            view.Note=Caption("Enter one printable ASCII expression (1–128 characters), without assignment, semicolon or comment.",
                "请输入一条 1–128 字符的可打印 ASCII 表达式，不接受赋值、分号或注释。");
            PresentScalarWorkspace(doc);
            return;
        }
        var request=new ScalarWorkspaceRequest(doc,expression);
        pendingScalarWorkspace=request;
        view.Note=Caption("Evaluating a frozen workspace. No values will be changed.","正在预览已保存工作区；不会修改任何值。");
        PresentScalarWorkspace(doc);
        RefreshWorkspaceControls(doc);
        try
        {
            var response=await engine.Request(new[]{"session-workspace-preview",request.Expression},
                request.Snapshot,request.Cancel.Token);
            if(!CurrentScalarWorkspace(request))return;
            string value,bits;
            DecodeScalarWorkspace(response,out value,out bits);
            view.Expression=request.Expression;view.Value=value;view.Bits=bits;
            view.SourceDigest=request.SourceDigest;view.SourcePath=request.Path;view.ValueRevision=request.Revision;
            view.Note=Caption("Read-only preview. Unit not stored. Nothing was saved.","只读预览。没有记录单位，未保存任何内容。");
        }
        catch(Exception error)
        {
            if(CurrentScalarWorkspace(request))
                view.Note=Caption("Preview not completed: ","求值预览未完成：")+error.GetBaseException().Message;
        }
        finally
        {
            if(Object.ReferenceEquals(pendingScalarWorkspace,request))pendingScalarWorkspace=null;
            request.Dispose();
            if(!Disposing&&!IsDisposed)
            {
                if(doc==Active)PresentScalarWorkspace(doc);
                RefreshWorkspaceControls(Active);
            }
        }
    }

    private void PresentScalarWorkspace(DocumentTab doc)
    {
        var preview=ScalarWorkspace(doc);
        renderingScalarWorkspace=true;
        try {if(workspaceExpression.Text!=preview.Input)workspaceExpression.Text=preview.Input;}
        finally {renderingScalarWorkspace=false;}
        bool allowed=CanPreviewWorkspaceScalar(doc);
        bool current=allowed&&preview.Value!=null&&preview.ValueRevision==doc.Revision&&
            preview.SourceDigest==doc.BaseDigest&&preview.SourcePath==doc.Path;
        workspaceScalarResult.Text=current?Caption("Last preview: ","上次预览：")+preview.Expression+" = "+preview.Value:"";
        workspaceScalarNote.Text=allowed?
            preview.Note??Caption("One scalar expression. Click Evaluate preview; no script or save.","只预览单个标量表达式。请点击求值预览；不运行脚本、不保存。"):
            Caption("Scalar preview needs a clean graph with an independent saved workspace and no pinned reference or Canvas.",
                "标量预览仅适用带独立已保存工作区、无固定参考或画布的干净信号图。");
    }

    private void PresentWorkspace(DocumentTab doc)
    {
        var pending=pendingScalarWorkspace;
        if(pending!=null&&pending.Document!=doc)
            AbandonScalarWorkspace(pending,Caption("Preview canceled after switching documents.","切换文档后已取消求值预览。"));
        PresentScalarWorkspace(doc);
        renderingWorkspace=true;
        try
        {
            if(workspaceCommand.Text!=doc.WorkspaceInput)workspaceCommand.Text=doc.WorkspaceInput;
            string selected=doc.WorkspaceSelection;
            workspaceVars.BeginUpdate();
            try
            {
                workspaceVars.Items.Clear();
                if(!doc.Dirty&&doc.WorkspaceVariables!=null)
                    foreach(var item in doc.WorkspaceVariables)
                    {
                        var row=new ListViewItem(new[]{item.Name,item.Dtype,item.Shape,item.Unit??"\u2014"});
                        row.Tag=item.Name;
                        workspaceVars.Items.Add(row);
                        if(item.Name==selected)row.Selected=true;
                    }
            }
            finally {workspaceVars.EndUpdate();}
            workspaceValues.Columns.Clear();
            var tile=doc.Dirty?null:doc.WorkspaceValue;
            if(tile!=null)
            {
                for(int c=0;c<tile.Cols;c++)
                    workspaceValues.Columns.Add("c"+c,"Col "+(tile.Col+c).ToString(CultureInfo.InvariantCulture));
                for(int r=0;r<tile.Rows;r++)
                {
                    var cells=new object[tile.Cols];
                    for(int c=0;c<tile.Cols;c++)cells[c]=tile.Cell(r,c);
                    int i=workspaceValues.Rows.Add(cells);
                    workspaceValues.Rows[i].HeaderCell.Value=(tile.Row+r).ToString(CultureInfo.InvariantCulture);
                }
            }
            workspaceInfo.Text=doc.Path==null?"Open a project to inspect its saved workspace.":
                doc.Dirty?"Draft is unsaved. Save As and reopen it before inspecting workspace values.":
                doc.WorkspaceMessage??"Inspect a saved workspace using List or a read-only command. No script is executed.";
        }
        finally {renderingWorkspace=false;}
        RefreshMatrixInput(doc);
        RefreshWorkspaceControls(doc);
    }
}

