using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Globalization;
using System.Linq;
using System.Windows.Forms;

internal enum CanvasEditorIntentKind
{
    New,Add,Configure,Rename,RemoveNode,Connect,Disconnect,Move,Undo,Redo,SetTime,SetSolver,SaveDraft,SaveProject,ShowSavedSource,Duplicate
}

internal sealed class CanvasEditorIntent
{
    internal readonly long Token;
    internal readonly CanvasEditorIntentKind Kind;
    internal readonly bool ManualConnection;
    internal readonly ReadOnlyCollection<uint> DuplicateNodes;
    internal readonly int DuplicateDx,DuplicateDy;
    internal readonly uint DuplicatePrimary;
    internal readonly long DuplicateSelectionVersion;
    private readonly string[] fields;
    internal string[] Fields {get{return (string[])fields.Clone();}}
    internal CanvasEditorIntent(long token,CanvasEditorIntentKind kind,params string[] values)
        :this(token,kind,false,values){}
    internal CanvasEditorIntent(long token,CanvasEditorIntentKind kind,bool manualConnection,params string[] values)
    {
        Token=token;Kind=kind;ManualConnection=manualConnection;fields=(string[])values.Clone();
        DuplicateNodes=Array.AsReadOnly(new uint[0]);
    }

    internal CanvasEditorIntent(long token,long version,uint primary,uint[] nodes,int dx,int dy)
    {
        if(nodes==null||nodes.Length==0||nodes.Length>CanvasScene.MaxNodes||primary==0||!nodes.Contains(primary)||
            nodes.Any(id=>id==0)||nodes.Distinct().Count()!=nodes.Length)
            throw new ArgumentException("Copy intent requires a bounded stable node selection.");
        Token=token;Kind=CanvasEditorIntentKind.Duplicate;fields=new string[0];
        DuplicateNodes=Array.AsReadOnly(nodes.OrderBy(id=>id).ToArray());
        DuplicateDx=dx;DuplicateDy=dy;DuplicatePrimary=primary;DuplicateSelectionVersion=version;
    }
}

// A view for one document, not a graph editor or a source of drafts. It keeps
// only field entries for the inspector; all engineering state is presented by
// its owner. The owner validates intents, handles files and publishes results.
internal sealed class CanvasEditorView : UserControl
{
    private readonly CanvasPanel canvas=new CanvasPanel{Name="CanvasSurface"};
    private readonly Dictionary<Control,string[]> text=new Dictionary<Control,string[]>();
    private readonly FlowLayoutPanel tools=new FlowLayoutPanel(),form=new FlowLayoutPanel();
    private readonly Label title=new Label{Name="CanvasTitle"},state=new Label{Name="CanvasStatus"};
    private readonly TextBox inspector=new TextBox{Name="CanvasInspector"};
    private TextBox nodeName,nodeKind,nodeUnit,nodeArgs,nodeX,nodeY,grid,from,outPort,to,inPort,dt,end,solver;
    private Button bNew,bUndo,bRedo,bSave,bProject,bSavedSource,bDiagnostic,bDuplicate,bAdd,bRename,bConfigure,bRemove,bLoad,bClear,
        bConnect,bDisconnect,bClearManual,bTime,bSolver,bLoadSettings;
    private CanvasLayout layout;
    private long token;
    private bool bound,editable,busy,undo,redo,save,project,chinese,updating;
    private readonly Dictionary<TextBox,long> dirty=new Dictionary<TextBox,long>();
    private Dictionary<TextBox,long> sentFields;
    private CanvasEditorIntent awaitingFormAck;
    private CanvasEditorIntent issuedDuplicate;
    private CanvasLayout duplicateBasis,duplicateReceiptLayout;
    private long inputSequence;
    private uint inspectNode,inspectWire,inputNode;
    private string modelDt="",modelEnd="",modelSolver="",note="",localNotice="";
    private CanvasHierarchyFrame hierarchyFrame;
    private Button enterHierarchy,returnHierarchy;
    private Button groupHierarchy,placeHierarchy,undoHierarchyPlace,redoHierarchyPlace;
    private bool showGroup,canGroup,canPlace,canUndoPlace,canRedoPlace,restoreLayoutFirst;
    internal event Action<long,uint> HierarchyNavigate;
    internal event Action<long,uint> HierarchyGroup,HierarchyPlace;
    internal event Action<long,bool> HierarchyHistory;
    internal event Action<CanvasEditorIntent> Intent;
    internal event Action<bool> InputDirtyChanged;
    internal bool HasUnappliedInputs {get{return dirty.Count!=0;}}
    private bool BlockDirty {get{return BlockFields().Any(f=>dirty.ContainsKey(f));}}
    internal CanvasPanel Surface {get{return canvas;}}

    internal CanvasEditorView()
    {
        Name="CanvasEditor";Dock=DockStyle.Fill;
        var header=new TableLayoutPanel{Dock=DockStyle.Top,ColumnCount=1,RowCount=2,Height=65,Padding=new Padding(5,2,5,1)};
        header.RowStyles.Add(new RowStyle(SizeType.Absolute,24));header.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        title.Dock=DockStyle.Fill;title.TextAlign=ContentAlignment.MiddleLeft;
        Say(title,"Native graph canvas","原生图形画布");
        header.Controls.Add(title,0,0);
        tools.Dock=DockStyle.Fill;tools.AutoScroll=true;tools.WrapContents=false;
        header.Controls.Add(tools,0,1);

        bNew=Button(tools,"CanvasNew","New canvas","新建画布",()=>Emit(CanvasEditorIntentKind.New));
        Button(tools,"CanvasFit","Fit","适配全图",()=>canvas.Fit());
        bDuplicate=Button(tools,"CanvasDuplicate","Duplicate selected","复制所选模块",Duplicate);
        groupHierarchy=Button(tools,"CanvasHierarchyGroup","Review typed Group","核对并分组",()=>{
            var action=HierarchyGroup;
            if(groupHierarchy.Enabled&&action!=null&&canvas.SelectedNodeCount==1&&canvas.Selection.Kind==CanvasItemKind.Node)
                action(token,canvas.Selection.Id);
        });
        placeHierarchy=Button(tools,"CanvasHierarchyPlace","Place selected definition","放置选中定义",()=>{
            var choice=hierarchyFrame==null?null:hierarchyFrame.Find(canvas.Selection.Id);
            var action=HierarchyPlace;
            if(placeHierarchy.Enabled&&action!=null&&choice!=null&&choice.Instance)action(token,choice.Definition);
        });
        undoHierarchyPlace=Button(tools,"CanvasHierarchyUndoPlace","Undo last placement","撤销最近放置",()=>{
            var action=HierarchyHistory;if(undoHierarchyPlace.Enabled&&action!=null)action(token,true);
        });
        redoHierarchyPlace=Button(tools,"CanvasHierarchyRedoPlace","Redo last placement","重做最近放置",()=>{
            var action=HierarchyHistory;if(redoHierarchyPlace.Enabled&&action!=null)action(token,false);
        });
        bDiagnostic=Button(tools,"CanvasLocateDiagnostic","Locate in inspector","在检查器定位",Locate);
        bUndo=Button(tools,"CanvasUndo","Undo","撤销",()=>Emit(CanvasEditorIntentKind.Undo));
        bRedo=Button(tools,"CanvasRedo","Redo","重做",()=>Emit(CanvasEditorIntentKind.Redo));
        bSave=Button(tools,"CanvasSaveDraft","Save draft as…","另存草稿…",()=>Emit(CanvasEditorIntentKind.SaveDraft));
        bProject=Button(tools,"CanvasSaveProject","Save project as…","另存工程…",()=>Emit(CanvasEditorIntentKind.SaveProject));
        bSavedSource=Button(tools,"CanvasShowSavedSource","Saved source (read-only)","已保存的源（只读）",()=>Emit(CanvasEditorIntentKind.ShowSavedSource));

        var body=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2,RowCount=1};
        body.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        body.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,296));
        form.Dock=DockStyle.Fill;form.WrapContents=false;form.FlowDirection=FlowDirection.TopDown;
        form.AutoScroll=true;form.Padding=new Padding(6,2,2,4);
        body.Controls.Add(canvas,0,0);body.Controls.Add(form,1,0);

        Label(form,"Selection / diagnostic","选择 / 诊断");
        inspector.Multiline=true;inspector.ReadOnly=true;inspector.WordWrap=true;inspector.ScrollBars=ScrollBars.Vertical;
        inspector.Size=new Size(249,78);form.Controls.Add(inspector);
        Label(form,"Block fields (geometry is model units)","模块字段（位置为模型坐标）");
        nodeName=Field("CanvasBlockName","Name","名称");
        nodeKind=Field("CanvasBlockKind","Kind (Add)","类型（添加）");
        nodeUnit=Field("CanvasBlockUnit","Unit","单位");
        nodeArgs=Field("CanvasBlockArgs","Arguments","参数",8192);
        nodeX=Field("CanvasBlockX","X","X 坐标",12);
        nodeY=Field("CanvasBlockY","Y","Y 坐标",12);
        grid=Field("CanvasGrid","Move grid","拖动网格",8);
        var blockTools=Row();
        bAdd=Button(blockTools,"CanvasAdd","Add","添加",AddBlock);
        bRename=Button(blockTools,"CanvasRename","Rename","改名",
            ()=>EmitForNode(CanvasEditorIntentKind.Rename,nodeName.Text.Trim()));
        bConfigure=Button(blockTools,"CanvasConfigure","Configure","配置",
            ()=>EmitForNode(CanvasEditorIntentKind.Configure,nodeUnit.Text.Trim(),nodeArgs.Text.Trim()));
        bRemove=Button(blockTools,"CanvasRemoveNode","Remove","移除",
            ()=>{if(inspectNode!=0&&canvas.SelectedNodeCount<=1)Emit(CanvasEditorIntentKind.RemoveNode,Id(inspectNode));});
        var blockRead=Row();
        bLoad=Button(blockRead,"CanvasLoadSelected","Load selected fields","载入所选字段",()=>LoadBlock(inspectNode,true));
        bClear=Button(blockRead,"CanvasClearBlock","Clear fields for add","清空字段以添加",()=>LoadBlock(0,true));

        Label(form,"Manual connection (unchecked indices)","手填连接（索引待验证）");
        from=Field("CanvasFromId","Source ID","源节点 ID",12);
        outPort=Field("CanvasOutIndex","Output index","输出索引",6);
        to=Field("CanvasToId","Target ID","目标节点 ID",12);
        inPort=Field("CanvasInIndex","Input index","输入索引",6);
        var wires=Row();
        bConnect=Button(wires,"CanvasConnect","Connect","连接",Connect);
        bDisconnect=Button(wires,"CanvasDisconnect","Disconnect","断开",
            ()=>{if(inspectWire!=0)Emit(CanvasEditorIntentKind.Disconnect,Id(inspectWire));});
        bClearManual=Button(Row(),"CanvasClearManualConnection","Clear manual connection","清空手填连接",ClearManualConnection);

        Label(form,"Simulation fields","仿真字段");
        dt=Field("CanvasStep","Step","步长");end=Field("CanvasEnd","Stop time","结束时间");
        solver=Field("CanvasSolver","Solver spec","求解器设置",8192);
        var timing=Row();
        bTime=Button(timing,"CanvasSetTime","Set time","设置时间",SetTime);
        bSolver=Button(timing,"CanvasSetSolver","Set solver","设置求解器",
            ()=>EmitWithFields(CanvasEditorIntentKind.SetSolver,new[]{solver},solver.Text.Trim()));
        var settings=Row();
        bLoadSettings=Button(settings,"CanvasLoadSettings","Load graph settings","载入图中设置",ReloadSettings);

        state.Dock=DockStyle.Bottom;state.Height=38;state.AutoEllipsis=true;state.Padding=new Padding(5,2,4,1);
        Controls.Add(body);Controls.Add(state);Controls.Add(header);

        foreach(var field in BlockFields().Concat(new[]{dt,end,solver,from,outPort,to,inPort}))
            field.TextChanged+=(s,e)=>RecordEntry((TextBox)s);
        grid.TextChanged+=(s,e)=>{
            int value;
            if(Int32.TryParse(grid.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out value)&&
                value>=1&&value<=CanvasScene.CoordinateLimit)canvas.Grid=value;
        };
        canvas.SelectionChanged+=AcceptSelection;
        canvas.MoveIntent+=(id,x,y,spacing)=>{
            int authored;
            if(!Int32.TryParse(grid.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out authored)||authored!=spacing)
            {
                Explain(T("Use a move grid between 1 and 1000000.","拖动网格须为 1–1000000 的整数。"));
                return;
            }
            Emit(CanvasEditorIntentKind.Move,Id(id),Id(x),Id(y),Id(spacing));
        };
        canvas.WireIntent+=(a,p,b,q)=>Emit(CanvasEditorIntentKind.Connect,Id(a),Id(p),Id(b),Id(q));
        canvas.KeyDown+=(s,e)=>{
            if(TryHandleHistoryKey(e.KeyData))e.Handled=e.SuppressKeyPress=true;
        };
        ClearInputs();
        Present(false);
    }

    internal void SetHierarchyAuthoring(bool groupVisible,bool groupEnabled,bool placeEnabled,bool undoPlace,bool redoPlace,bool restoreLayout)
    {
        showGroup=groupVisible;canGroup=groupEnabled;canPlace=placeEnabled;
        canUndoPlace=undoPlace;canRedoPlace=redoPlace;restoreLayoutFirst=restoreLayout;
        RefreshState();
    }

    internal void SetHierarchyFrame(CanvasHierarchyFrame frame)
    {
        if(frame==null&&hierarchyFrame==null)return;
        var previous=hierarchyFrame;
        hierarchyFrame=frame;
        canvas.AllowWire=frame==null;
        if(frame!=null&&enterHierarchy==null)
        {
            enterHierarchy=Button(tools,"CanvasHierarchyEnter","Open selected subsystem","进入所选子系统",()=>{
                var choice=hierarchyFrame==null?null:hierarchyFrame.Find(canvas.Selection.Id);
                var next=HierarchyNavigate;
                if(!busy&&choice!=null&&choice.Instance&&canvas.Selection.Kind==CanvasItemKind.Node&&
                    canvas.SelectedNodeCount==1&&next!=null)next(token,choice.Id);
            });
            returnHierarchy=Button(tools,"CanvasHierarchyRoot","Return to root","返回根视图",()=>{
                var next=HierarchyNavigate;
                if(!busy&&hierarchyFrame!=null&&hierarchyFrame.Scope!=0&&next!=null)next(token,0);
            });
            tools.Controls.SetChildIndex(enterHierarchy,0);
            tools.Controls.SetChildIndex(returnHierarchy,1);
        }
        if(previous!=null&&frame!=null&&previous.Scope!=frame.Scope)canvas.ClearSelection();
        Present(chinese);
    }

    internal void Present(bool useChinese)
    {
        chinese=useChinese;
        foreach(var pair in text)pair.Key.Text=pair.Value[chinese?1:0];
        canvas.AccessibleName=T("Canvas: Ctrl-click a block to toggle selection, drag blocks or outputs, middle-drag pan, wheel zoom, Home fit.",
            "画布：Ctrl 加点按切换选中，拖动模块或输出端口，中键平移，滚轮缩放，Home 适配。");
        bDuplicate.AccessibleDescription=T("Copy selected blocks in this canvas; only internal wires are copied.",
            "在当前画布复制所选模块，只复制两端均选中的连线。");
        inspector.AccessibleName=T("Read-only source selection and diagnostic","只读来源选择和诊断");
        UpdateInspector();
        RefreshState();
    }

    internal void BindLayout(CanvasLayout value,long presentedToken,bool fit=false)
    {
        if(value==null||presentedToken==token&&value!=layout)ForgetDuplicate();
        if(presentedToken!=token)
        {
            awaitingFormAck=null;sentFields=null;
            if(value!=null&&presentedToken>token&&issuedDuplicate!=null&&issuedDuplicate.Token==token&&
                duplicateBasis==layout&&issuedDuplicate.DuplicateSelectionVersion==canvas.SelectionVersion)
                duplicateReceiptLayout=value;
            else ForgetDuplicate();
        }
        layout=value;token=presentedToken;bound=true;localNotice="";
        if(layout==null||layout.Block(inspectNode)==null)inspectNode=0;
        if(layout==null||layout.Routes.All(r=>r.Wire.Id!=inspectWire))inspectWire=0;
        if(!BlockDirty)LoadBlock(inspectNode,false);
        canvas.BindLayout(value,fit);
        UpdateInspector();
        RefreshState();
    }

    internal void SetUiState(bool canEdit,bool isBusy,bool canUndo,bool canRedo,bool canSaveDraft,bool canSaveProject,string status)
    {
        editable=canEdit;busy=isBusy;undo=canUndo;redo=canRedo;save=canSaveDraft;project=canSaveProject;
        note=status??"";
        if(busy)localNotice="";
        RefreshState();
    }

    internal void SetSimulationFields(string step,string stop,string spec)
    {
        modelDt=step??"";modelEnd=stop??"";modelSolver=spec??"";
        bool prior=updating;updating=true;
        try
        {
            if(!dirty.ContainsKey(dt)&&!dirty.ContainsKey(end)){dt.Text=modelDt;end.Text=modelEnd;}
            if(!dirty.ContainsKey(solver))solver.Text=modelSolver;
        }
        finally{updating=prior;}
        RefreshState();
    }

    // Only a new owner that is reusing this view may explicitly clear old
    // form entries. A same-document authoritative refresh does not do so.
    internal void ClearInputs()
    {
        ForgetDuplicate();canvas.ClearSelection();
        inspectNode=inspectWire=0;
        awaitingFormAck=null;sentFields=null;
        bool before=HasUnappliedInputs;
        dirty.Clear();NotifyDirty(before);
        modelDt=modelEnd=modelSolver="";
        LoadBlock(0,true);
        SetSimulationFields("","","");
        var prior=updating;updating=true;
        try{from.Text=to.Text="";outPort.Text=inPort.Text="0";grid.Text="16";}
        finally{updating=prior;}
        UpdateInspector();
        RefreshState();
    }

    // Only the owner can acknowledge a successful, same-token edit after its
    // Rust save confirmation. Unrelated fields (and later keystrokes) stay dirty.
    internal void Acknowledge(CanvasEditorIntent exactIntent)
    {
        if(exactIntent==null||exactIntent!=awaitingFormAck||exactIntent.Token!=token)return;
        bool before=HasUnappliedInputs;
        foreach(var p in sentFields)
        {
            long version;
            if(dirty.TryGetValue(p.Key,out version)&&version==p.Value)dirty.Remove(p.Key);
        }
        awaitingFormAck=null;sentFields=null;
        NotifyDirty(before);RefreshState();
    }

    private void NotifyDirty(bool before)
    {
        var onChange=InputDirtyChanged;
        if(onChange!=null&&before!=HasUnappliedInputs)onChange(HasUnappliedInputs);
    }
    private void RecordEntry(TextBox field)
    {
        if(updating)return;
        bool before=HasUnappliedInputs;
        dirty[field]=++inputSequence;localNotice="";
        NotifyDirty(before);RefreshState();
    }
    private void ClearDirty(IEnumerable<TextBox> fields)
    {
        bool before=HasUnappliedInputs;
        foreach(var f in fields)dirty.Remove(f);
        NotifyDirty(before);
    }
    internal void ResetFocus()
    {ForgetDuplicate();canvas.CancelGesture();if(canvas.CanFocus)canvas.Focus();}

    internal bool TryHandleHistoryKey(Keys key)
    {
        if(!canvas.Focused)return false;
        if(key==(Keys.Control|Keys.Z)){if(bUndo.Enabled)Emit(CanvasEditorIntentKind.Undo);return true;}
        if(key==(Keys.Control|Keys.Y)||key==(Keys.Control|Keys.Shift|Keys.Z)){if(bRedo.Enabled)Emit(CanvasEditorIntentKind.Redo);return true;}
        return false;
    }

    private static string Id(uint id){return id.ToString(CultureInfo.InvariantCulture);}
    private static string Id(int id){return id.ToString(CultureInfo.InvariantCulture);}
    private string T(string en,string zh){return chinese?zh:en;}
    private void Say(Control target,string en,string zh){text.Add(target,new[]{en,zh});target.Text=en;}
    private Button Button(Control parent,string name,string en,string zh,Action action)
    {
        var b=new Button{Name=name,AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,
            Margin=new Padding(2,2,2,1),MinimumSize=new Size(39,24)};
        Say(b,en,zh);
        b.Click+=(s,e)=>action();
        parent.Controls.Add(b);
        return b;
    }
    private void Label(Control parent,string en,string zh)
    {
        var label=new Label{Width=246,Height=20,Margin=new Padding(3,6,2,0),
            TextAlign=ContentAlignment.MiddleLeft,AutoEllipsis=true};
        Say(label,en,zh);parent.Controls.Add(label);
    }
    private FlowLayoutPanel Row()
    {
        var row=new FlowLayoutPanel{Width=255,AutoSize=true,AutoSizeMode=AutoSizeMode.GrowAndShrink,
            MinimumSize=new Size(255,27),MaximumSize=new Size(255,0),WrapContents=true,Margin=new Padding(0,1,0,3)};
        form.Controls.Add(row);
        return row;
    }
    private TextBox Field(string name,string en,string zh,int limit=96)
    {
        var line=new TableLayoutPanel{Width=252,Height=26,Margin=new Padding(1,0,0,1),ColumnCount=2,RowCount=1};
        line.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,95));line.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        var caption=new Label{Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleLeft,AutoEllipsis=true};
        Say(caption,en,zh);
        var field=new TextBox{Name=name,AccessibleName=en,MaxLength=limit,Dock=DockStyle.Fill,Margin=new Padding(3,1,1,1)};
        line.Controls.Add(caption,0,0);line.Controls.Add(field,1,0);
        form.Controls.Add(line);
        return field;
    }
    private TextBox[] BlockFields(){return new[]{nodeName,nodeKind,nodeUnit,nodeArgs,nodeX,nodeY};}

    private void AcceptSelection(CanvasSelection selection)
    {
        ForgetDuplicate();
        inspectNode=selection.Kind==CanvasItemKind.Node?selection.Id:0;
        inspectWire=selection.Kind==CanvasItemKind.Wire?selection.Id:0;
        if(!BlockDirty)LoadBlock(inspectNode,false);
        UpdateInspector();RefreshState();
    }
    private void LoadBlock(uint id,bool explicitLoad)
    {
        if(BlockDirty&&!explicitLoad)return;
        var block=layout==null?null:layout.Block(id);
        var n=block==null?null:block.Node;
        inputNode=n==null?0:n.Id;
        bool prior=updating;updating=true;
        try
        {
            nodeName.Text=n==null?"":n.Name;
            nodeKind.Text=n==null?"":n.Kind;
            nodeUnit.Text=n==null?"V":n.Unit;
            nodeArgs.Text=n==null?"":n.Args;
            nodeX.Text=n==null?"0":Id(n.X);
            nodeY.Text=n==null?"96":Id(n.Y);
        }
        finally{updating=prior;}
        ClearDirty(BlockFields());
        if(explicitLoad)localNotice="";
        RefreshState();
    }
    private void ClearManualConnection()
    {
        if(busy)return;
        bool prior=updating;updating=true;
        try{from.Text=to.Text="";outPort.Text=inPort.Text="0";}
        finally{updating=prior;}
        // A later keystroke gets a new sequence stamp in RecordEntry.
        // Acknowledging an older Connect can never clear that newer input.
        ClearDirty(new[]{from,outPort,to,inPort});
        localNotice="";
        RefreshState();
    }

    private void ReloadSettings()
    {
        ClearDirty(new[]{dt,end,solver});
        localNotice="";
        SetSimulationFields(modelDt,modelEnd,modelSolver);
    }

    private CanvasDiagnostic Diagnostic {get{return layout==null?null:layout.Source.Diagnostic;}}
    private void Locate()
    {
        var d=Diagnostic;
        if(d==null||layout==null)return;
        if(d.PortNode!=0&&layout.Block(d.PortNode)!=null){inspectNode=d.PortNode;inspectWire=0;}
        else if(d.TargetKind=="node"&&layout.Block(d.Target)!=null){inspectNode=d.Target;inspectWire=0;}
        else if(d.TargetKind=="wire"&&layout.Routes.Any(r=>r.Wire.Id==d.Target)){inspectNode=0;inspectWire=d.Target;}
        UpdateInspector();
        canvas.Fit();ResetFocus();
        RefreshState();
    }

    private void UpdateInspector()
    {
        var block=layout==null?null:layout.Block(inspectNode);
        CanvasRoute edge=layout==null?null:layout.Routes.FirstOrDefault(r=>r.Wire.Id==inspectWire);
        string result=block!=null?T("Node #","节点 #")+Id(block.Node.Id)+" · "+block.Node.Name+" · "+block.Node.Kind+" ["+block.Node.Unit+"]":
            edge!=null?T("Wire #","连接 #")+Id(edge.Wire.Id)+" · "+Id(edge.Wire.From)+"."+Id(edge.Wire.Output)+" → "+
                Id(edge.Wire.To)+"."+Id(edge.Wire.Input):
            T("No node or wire selected.","未选择模块或连线。");
        if(canvas.SelectedNodeCount>1||canvas.SelectedNodeCount==1&&canvas.Selection.Id!=inspectNode)
            result=T("Selected for copy: ","已选待复制：")+Id(canvas.SelectedNodeCount)+
                T(" · primary #"," · 主选 #")+Id(canvas.Selection.Id)+"\r\n"+result;
        var d=Diagnostic;
        if(d!=null)
        {
            if(d.PortNode!=0)
                result+="\r\n"+T("Diagnostic node #","诊断节点 #")+Id(d.PortNode)+" · "+
                    (d.Side==CanvasPortSide.Input?T("input ","输入 "):T("output ","输出 "))+Id(d.Index);
            result+="\r\n"+d.Message;
        }
        var scoped=hierarchyFrame==null?null:hierarchyFrame.Find(inspectNode);
        if(scoped!=null)
        {
            result=T("Stable ID #","稳定编号 #")+Id(scoped.Id)+" | "+(scoped.Instance?T("Instance","实例"):T("Primitive","基本块"))+"\r\n"+result;
            if(!scoped.Instance&&block!=null&&!String.IsNullOrEmpty(block.Node.Args))
                result+="\r\n"+T("Parameters: ","参数：")+block.Node.Args;
            var aliases=hierarchyFrame.Aliases.Where(a=>scoped.Instance?a.Instance==scoped.Id:
                hierarchyFrame.Scope!=0&&a.Instance==hierarchyFrame.Scope&&a.Node==scoped.Id);
            foreach(var alias in aliases)
                result+="\r\n"+(alias.Output?"out ":"in ")+Id(alias.Alias)+" -> #"+Id(alias.Node)+"."+Id(alias.Port)+
                    " "+alias.Kind+" ×"+Id(alias.Width)+" ["+String.Join(",",alias.Dimension)+"]";
        }
        inspector.Text=result;
    }

    private bool CanChange {get{return bound&&editable&&!busy;}}
    private bool OwnsBlockFields {get{return inspectNode!=0&&inputNode==inspectNode&&canvas.SelectedNodeCount<=1;}}
    private void RefreshState()
    {
        bool current=layout!=null,edit=CanChange;
        bool typed=hierarchyFrame!=null;
        canvas.Editable=edit&&current;
        bNew.Enabled=edit;
        bDuplicate.Enabled=edit&&current&&canvas.SelectedNodeCount>0;
        bUndo.Enabled=edit&&undo;bRedo.Enabled=edit&&redo;
        bSave.Enabled=bound&&!busy&&save;bProject.Enabled=bound&&!busy&&project;
        bSavedSource.Enabled=bound&&!busy;
        bDiagnostic.Enabled=Diagnostic!=null;
        bAdd.Enabled=edit&&current;
        bRename.Enabled=bConfigure.Enabled=edit&&current&&OwnsBlockFields;
        bRemove.Enabled=edit&&current&&inspectNode!=0&&canvas.SelectedNodeCount<=1;
        bLoad.Enabled=inspectNode!=0&&!busy&&canvas.SelectedNodeCount<=1;bClear.Enabled=bClearManual.Enabled=!busy;
        bConnect.Enabled=edit&&current;bDisconnect.Enabled=edit&&current&&inspectWire!=0;
        bTime.Enabled=bSolver.Enabled=edit&&current;bLoadSettings.Enabled=current&&!busy;
        foreach(var f in BlockFields().Concat(new[]{from,outPort,to,inPort,dt,end,solver}))f.ReadOnly=!edit||typed;
        if(enterHierarchy!=null)
        {
            enterHierarchy.Visible=returnHierarchy.Visible=typed;
            if(typed)
            {
                var selected=hierarchyFrame.Find(inspectNode);
                enterHierarchy.Enabled=!busy&&hierarchyFrame.Scope==0&&selected!=null&&selected.Instance&&canvas.SelectedNodeCount==1;
                returnHierarchy.Enabled=!busy&&hierarchyFrame.Scope!=0;
                bNew.Enabled=bDuplicate.Enabled=bAdd.Enabled=bRename.Enabled=bConfigure.Enabled=bRemove.Enabled=false;
                bLoad.Enabled=bClear.Enabled=bConnect.Enabled=bDisconnect.Enabled=bClearManual.Enabled=false;
                bTime.Enabled=bSolver.Enabled=bLoadSettings.Enabled=bSave.Enabled=false;
            }
        }
        bool root=typed&&hierarchyFrame.Scope==0;
        groupHierarchy.Visible=showGroup&&!typed;
        groupHierarchy.Enabled=canGroup&&edit&&current&&canvas.SelectedNodeCount==1&&canvas.Selection.Kind==CanvasItemKind.Node;
        placeHierarchy.Visible=undoHierarchyPlace.Visible=redoHierarchyPlace.Visible=root;
        var chosen=root&&canvas.Selection.Kind==CanvasItemKind.Node?hierarchyFrame.Find(canvas.Selection.Id):null;
        placeHierarchy.Enabled=canPlace&&!busy&&chosen!=null&&chosen.Instance&&canvas.SelectedNodeCount==1;
        undoHierarchyPlace.Enabled=canUndoPlace&&!busy;redoHierarchyPlace.Enabled=canRedoPlace&&!busy;
        string mode=busy?T("Working…","处理中…"):!editable?T("Read-only canvas.","只读画布。"):"";
        if(BlockDirty&&inputNode!=inspectNode)
            mode+=(mode.Length==0?"":" ")+T("Block fields kept. Load selected fields explicitly.","已保留输入。请明确载入所选模块字段。");
        if(canvas.SelectedNodeCount>1)
            mode+=(mode.Length==0?"":" ")+T("Choose one block to edit its fields.","若要编辑模块字段，请只选一个模块。");
        string topology=restoreLayoutFirst&&!busy?T("Restore the earlier layout first to undo or redo the last placement.","请先恢复原布局，再撤销或重做最近放置。"):"";
        state.Text=String.Join("  ",new[]{mode,localNotice,note,topology}.Where(s=>!String.IsNullOrEmpty(s)));
    }

    private void ForgetDuplicate()
    {issuedDuplicate=null;duplicateBasis=duplicateReceiptLayout=null;}

    private void Duplicate()
    {
        if(!CanChange||layout==null||canvas.Scene!=layout.Source||canvas.SelectedNodeCount==0)return;
        var action=Intent;if(action==null)return;
        // A local placement offset is a proposal only. Rust is responsible
        // for coordinates, counts, copied topology, history and acceptance.
        const int Offset=48;
        var requested=new CanvasEditorIntent(token,canvas.SelectionVersion,canvas.Selection.Id,canvas.SelectedNodeIds.ToArray(),Offset,Offset);
        issuedDuplicate=requested;duplicateBasis=layout;duplicateReceiptLayout=null;
        action(requested);
    }

    // Only call after the same-owner host has proved the Rust receipt,
    // confirmed bytes and new layout. A stale selection never applies even
    // if an otherwise valid asynchronous edit was accepted by that host.
    internal bool SelectVerifiedCopies(long presentedToken,CanvasEditorIntent exactIntent,IEnumerable<uint> cloneIds)
    {
        if(IsDisposed||Disposing||!bound||presentedToken!=token||exactIntent==null||
            !Object.ReferenceEquals(exactIntent,issuedDuplicate)||duplicateBasis==null||
            duplicateReceiptLayout==null||layout!=duplicateReceiptLayout||
            exactIntent.DuplicateSelectionVersion!=canvas.SelectionVersion||
            !canvas.SelectedNodeIds.SequenceEqual(exactIntent.DuplicateNodes))return false;
        CanvasLayout before=duplicateBasis;ForgetDuplicate();
        if(cloneIds==null)return false;
        var copies=cloneIds.Take(CanvasScene.MaxNodes+1).ToArray();
        if(copies.Length!=exactIntent.DuplicateNodes.Count||
            !copies.SequenceEqual(copies.OrderBy(id=>id))||copies.Any(id=>before.Block(id)!=null))return false;
        int index=exactIntent.DuplicateNodes.IndexOf(exactIntent.DuplicatePrimary);
        return index>=0&&canvas.SelectExistingNodes(copies,copies[index]);
    }

    private void Explain(string message){localNotice=message;RefreshState();}
    private static bool Coordinates(string text,out int coordinate)
    {
        return Int32.TryParse(text.Trim(),NumberStyles.AllowLeadingSign,CultureInfo.InvariantCulture,out coordinate)&&
            coordinate>=-CanvasScene.CoordinateLimit&&coordinate<=CanvasScene.CoordinateLimit;
    }
    private void AddBlock()
    {
        int x,y;
        if(String.IsNullOrWhiteSpace(nodeName.Text)||String.IsNullOrWhiteSpace(nodeKind.Text)||
            String.IsNullOrWhiteSpace(nodeUnit.Text)||!Coordinates(nodeX.Text,out x)||!Coordinates(nodeY.Text,out y))
        {Explain(T("Enter a block name, kind, unit and bounded integer X/Y.","填写模块名称、类型、单位及范围内的整数 X/Y。"));return;}
        EmitWithFields(CanvasEditorIntentKind.Add,BlockFields(),nodeName.Text.Trim(),nodeKind.Text.Trim(),
            nodeUnit.Text.Trim(),nodeArgs.Text.Trim(),Id(x),Id(y));
    }
    private void EmitForNode(CanvasEditorIntentKind kind,params string[] fields)
    {
        if(!OwnsBlockFields||fields.Length==0||String.IsNullOrWhiteSpace(fields[0]))
        {Explain(T("Load the selected fields and provide a name or unit.","请载入所选字段，并填写名称或单位。"));return;}
        EmitWithFields(kind,kind==CanvasEditorIntentKind.Rename?new[]{nodeName}:new[]{nodeUnit,nodeArgs},
            new[]{Id(inspectNode)}.Concat(fields).ToArray());
    }
    private void Connect()
    {
        uint a,b;ushort p,q;
        if(!UInt32.TryParse(from.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out a)||a==0||
           !UInt32.TryParse(to.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out b)||b==0||
           !UInt16.TryParse(outPort.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out p)||
           !UInt16.TryParse(inPort.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out q))
        {Explain(T("Enter numeric source/target IDs and output/input indices (0–65535).","填写数字源/目标 ID 和输出/输入索引（0–65535）。"));return;}
        EmitWithFields(CanvasEditorIntentKind.Connect,new[]{from,outPort,to,inPort},Id(a),Id(p),Id(b),Id(q));
    }
    private void SetTime()
    {
        if(String.IsNullOrWhiteSpace(dt.Text)||String.IsNullOrWhiteSpace(end.Text))
        {Explain(T("Provide both step and stop time.","同时填写步长与结束时间。"));return;}
        EmitWithFields(CanvasEditorIntentKind.SetTime,new[]{dt,end},dt.Text.Trim(),end.Text.Trim());
    }
    private void Emit(CanvasEditorIntentKind kind,params string[] fields)
    {EmitWithFields(kind,new TextBox[0],fields);}

    private void EmitWithFields(CanvasEditorIntentKind kind,TextBox[] participants,params string[] fields)
    {
        if(hierarchyFrame!=null&&kind!=CanvasEditorIntentKind.Move&&kind!=CanvasEditorIntentKind.Undo&&
            kind!=CanvasEditorIntentKind.Redo&&kind!=CanvasEditorIntentKind.SaveProject&&kind!=CanvasEditorIntentKind.ShowSavedSource)return;
        bool file=kind==CanvasEditorIntentKind.SaveDraft||kind==CanvasEditorIntentKind.SaveProject||kind==CanvasEditorIntentKind.ShowSavedSource;
        if(!bound||busy||(!file&&!editable)||(kind==CanvasEditorIntentKind.SaveDraft&&!save)||
            (kind==CanvasEditorIntentKind.SaveProject&&!project)||(kind==CanvasEditorIntentKind.Undo&&!undo)||
            (kind==CanvasEditorIntentKind.Redo&&!redo)||(!file&&kind!=CanvasEditorIntentKind.New&&layout==null))return;
        if(fields.Any(f=>f==null||f.IndexOf('\0')>=0))
        {Explain(T("A field contains an invalid separator.","字段内包含无效分隔符。"));return;}
        var action=Intent;
        if(action==null)return;
        var intent=new CanvasEditorIntent(token,kind,kind==CanvasEditorIntentKind.Connect&&participants.Length>0,fields);
        if(participants.Length>0)
        {
            awaitingFormAck=intent;
            sentFields=participants.Where(f=>dirty.ContainsKey(f)).ToDictionary(f=>f,f=>dirty[f]);
        }
        action(intent);
    }
}

