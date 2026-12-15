using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class ScatterDialog:Form
{
    private static readonly string[] Delimiters={"comma","tab","semicolon"};
    private readonly bool chinese;
    private readonly Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspector;
    private readonly TextBox file=new TextBox(),xUnit=new TextBox(),yUnit=new TextBox();
    private readonly CheckBox header=new CheckBox();
    private readonly ComboBox delim=new ComboBox(),x=new ComboBox(),y=new ComboBox();
    private readonly Button inspect=new Button(),apply=new Button(),browse=new Button();
    private readonly Label message=new Label();
    private MappedColumns columns;
    private CancellationTokenSource request;
    internal ScatterSpec Spec {get;private set;}
    internal string FileName {get{return file.Text;}}

    private string T(string en,string zh){return chinese?zh:en;}
    internal ScatterDialog(bool chinese,string initial,Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspectColumns)
    {
        this.chinese=chinese;inspector=inspectColumns;
        Text=T("Map two numeric columns to XY","指定 XY 散点的两列数值");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(680,411);MinimumSize=new Size(580,393);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        var grid=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),RowCount=9,ColumnCount=3};
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,165));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,135));
        for(int i=0;i<7;i++)grid.RowStyles.Add(new RowStyle(SizeType.Absolute,33));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent,100));grid.RowStyles.Add(new RowStyle(SizeType.Absolute,36));
        file.ReadOnly=true;file.Text=initial??"";
        Field(grid,0,T("Local table","本机表格"),file,"xy-file",false);
        browse.Text=T("Choose file…","选择文件…");browse.Dock=DockStyle.Fill;grid.Controls.Add(browse,2,0);
        foreach(var c in new[]{delim,x,y})c.DropDownStyle=ComboBoxStyle.DropDownList;
        delim.Items.AddRange(new[]{T("Comma (CSV)","逗号（CSV）"),T("Tab (TSV)","制表符（TSV）"),T("Semicolon","分号")});
        delim.SelectedIndex=0;
        Field(grid,1,T("Delimiter","分隔符"),delim,"xy-delimiter",false);
        inspect.Text=T("Inspect columns","检查列");inspect.Dock=DockStyle.Fill;grid.Controls.Add(inspect,2,1);
        header.Checked=true;header.Text=T("First physical line contains column labels","首个物理行是列名");
        Field(grid,2,T("Header policy","表头规则"),header,"xy-header");
        Field(grid,3,T("Physical X column","X 轴源列"),x,"xy-x-column");
        Field(grid,4,T("Physical Y column","Y 轴源列"),y,"xy-y-column");
        xUnit.MaxLength=yUnit.MaxLength=96;
        Field(grid,5,T("Declare X unit","声明 X 单位"),xUnit,"xy-x-unit");
        Field(grid,6,T("Declare Y unit","声明 Y 单位"),yUnit,"xy-y-unit");
        message.Dock=DockStyle.Fill;message.Name="xy-message";grid.Controls.Add(message,0,7);grid.SetColumnSpan(message,3);
        var bottom=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),Width=90,DialogResult=DialogResult.Cancel};
        apply.Text=T("Plot actual pairs","绘制实际配对");apply.Width=138;apply.Name="xy-apply";
        bottom.Controls.AddRange(new Control[]{cancel,apply});grid.Controls.Add(bottom,0,8);grid.SetColumnSpan(bottom,3);
        Controls.Add(grid);AcceptButton=apply;CancelButton=cancel;
        browse.Click+=(s,e)=>{
            using(var f=new OpenFileDialog{
                Title=Text,Filter=T("Delimited text (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt","分隔文本 (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt"),
                CheckFileExists=true,Multiselect=false})
                if(f.ShowDialog(this)==DialogResult.OK){file.Text=f.FileName;Reset();}
        };
        foreach(var box in new[]{x,y})box.SelectedIndexChanged+=(s,e)=>RefreshChoice();
        foreach(var unit in new[]{xUnit,yUnit})unit.TextChanged+=(s,e)=>RefreshChoice();
        delim.SelectedIndexChanged+=(s,e)=>Reset();header.CheckedChanged+=(s,e)=>Reset();
        inspect.Click+=async(s,e)=>await Inspect();
        FormClosed+=(s,e)=>{if(request!=null)request.Cancel();};
        apply.Click+=(s,e)=>{
            if(!apply.Enabled)return;
            Spec=new ScatterSpec(Delimiters[delim.SelectedIndex],header.Checked,x.SelectedIndex+1,y.SelectedIndex+1,
                xUnit.Text.Trim(),yUnit.Text.Trim(),columns);
            DialogResult=DialogResult.OK;
        };
        Reset();
    }

    private static void Field(TableLayoutPanel table,int row,string caption,Control ctrl,string id,bool span=true)
    {
        var label=new Label{Text=caption,TextAlign=ContentAlignment.MiddleLeft,Dock=DockStyle.Fill};
        table.Controls.Add(label,0,row);
        ctrl.Name=id;ctrl.AccessibleName=caption;ctrl.Dock=DockStyle.Fill;
        table.Controls.Add(ctrl,1,row);
        if(span)table.SetColumnSpan(ctrl,2);
    }

    private void Reset()
    {
        columns=null;x.Items.Clear();y.Items.Clear();
        message.Text=T("Inspect the physical columns before choosing axes. Units are never guessed.",
            "先检查源列再选择坐标轴，不猜测单位。");
        RefreshChoice();
    }

    private void RefreshChoice()
    {
        bool free=request==null;
        browse.Enabled=delim.Enabled=header.Enabled=free;
        inspect.Enabled=free&&delim.SelectedIndex>=0&&!String.IsNullOrWhiteSpace(file.Text);
        x.Enabled=y.Enabled=xUnit.Enabled=yUnit.Enabled=free&&columns!=null;
        apply.Enabled=x.Enabled&&x.SelectedIndex>=0&&y.SelectedIndex>=0&&x.SelectedIndex!=y.SelectedIndex&&
            !String.IsNullOrWhiteSpace(xUnit.Text)&&!String.IsNullOrWhiteSpace(yUnit.Text);
    }

    internal async Task Inspect()
    {
        if(request!=null||!inspect.Enabled)return;
        Reset();var token=new CancellationTokenSource();request=token;RefreshChoice();
        message.Text=T("Reading the first physical record…","正在读取第一物理行…");
        try
        {
            var got=await inspector(file.Text,Delimiters[delim.SelectedIndex],header.Checked,token.Token);
            if(token.IsCancellationRequested||IsDisposed||request!=token)return;
            columns=got;
            for(int i=0;i<got.Names.Length;i++)
            {
                string name=(i+1).ToString(CultureInfo.InvariantCulture)+" · "+got.Names[i];
                x.Items.Add(name);y.Items.Add(name);
            }
            message.Text=T("Blank coordinates omit only that pair. Non-numeric inputs are errors. No fitting or interpolation.",
                "空白坐标只导致该对缺测；非数值报错。不拟合、不插值。");
        }
        catch(OperationCanceledException){}
        catch(Exception error){if(!IsDisposed&&!token.IsCancellationRequested)message.Text=error.GetBaseException().Message;}
        finally{if(request==token)request=null;token.Dispose();if(!IsDisposed)RefreshChoice();}
    }
}

internal sealed partial class Workbench
{
    private sealed class ScatterDocument
    {
        internal ScatterSnapshot View;
        internal ScatterSpec Choice;
        internal string ChosenFile,Note;
        internal int Selected=-1;
    }

    private sealed class ScatterRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly ScatterDocument Settings;
        internal readonly long Revision;
        internal readonly string Loading;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal ScatterRequest(DocumentTab owner,string loading)
        {Owner=owner;Settings=owner.Science.Scatter;Revision=owner.Revision;Loading=loading;}
        public void Dispose(){Stop.Dispose();}
    }

    private readonly Button scienceScatter=new Button(),scatterOpen=new Button(),scatterReload=new Button(),scatterCancel=new Button();
    private readonly Button scatterPng=new Button(),scatterSvg=new Button(),scatterPolar=new Button();
    private readonly TextBox scatterStatus=new TextBox(),scatterCursor=new TextBox();
    private readonly ScatterPlotPanel scatterPlot=new ScatterPlotPanel();
    private ScatterRequest pendingScatter;
    private TabPage scatterPage;

    private void InstallScatter(TabControl pages)
    {
        scatterPage=new TabPage("XY scatter");
        ButtonLabel(scatterOpen,"Map XY columns…");scatterOpen.Width=135;
        ButtonLabel(scatterReload,"Read / replot");ButtonLabel(scatterCancel,"Cancel");
        var controls=new FlowLayoutPanel{Dock=DockStyle.Top,Height=43,WrapContents=false,AutoScroll=true,Padding=new Padding(3)};
        ButtonLabel(scatterPng,"PNG…");ButtonLabel(scatterSvg,"SVG…");scatterPng.Width=scatterSvg.Width=71;
        ButtonLabel(scatterPolar,"Polar view…");scatterPolar.Name="xy-polar";scatterPolar.Width=104;
        controls.Controls.AddRange(new Control[]{scatterOpen,scatterReload,scatterCancel,scatterPolar,scatterPng,scatterSvg});
        ConfigureText(scatterStatus,true);scatterStatus.Height=59;scatterStatus.Dock=DockStyle.Bottom;
        scatterStatus.WordWrap=true;scatterStatus.ScrollBars=ScrollBars.Vertical;
        scatterCursor.ReadOnly=true;scatterCursor.Dock=DockStyle.Bottom;
        scatterPage.Controls.Add(scatterPlot);scatterPage.Controls.Add(scatterStatus);
        scatterPage.Controls.Add(scatterCursor);scatterPage.Controls.Add(controls);
        pages.TabPages.Add(scatterPage);
        Translate(scatterPage,"XY scatter","XY 散点");
        Translate(scatterOpen,"Map XY columns…","映射 XY 列…");
        Translate(scatterReload,"Read / replot","读取 / 重绘");
        Translate(scatterCancel,"Cancel","取消");
        Translate(scatterPolar,"Polar view…","极坐标查看…","View the same frozen pairs with X as angle (deg/rad) and Y as radius",
            "使用同一批冻结数对：X 为角度 (deg/rad)，Y 为半径。");
        Translate(scatterPng,"PNG…","导出 PNG…","Export this frozen XY scatter to a new 2400 × 1600 PNG",
            "把当前冻结 XY 散点另存为新 2400 × 1600 PNG");
        Translate(scatterSvg,"SVG…","导出 SVG…","Export this frozen XY scatter to a new vector SVG",
            "把当前冻结 XY 散点另存为新矢量 SVG");
        TranslateAccessible(scatterCursor,"Exact readout and physical row of the selected XY observation",
            "所选 XY 实测点的精确读数和物理源行");
        TranslateAccessible(scatterStatus,"Frozen XY data source, paired and missing row counts",
            "冻结 XY 来源、配对和缺测计数");
        scatterOpen.Click+=async(s,e)=>await ChooseScatter();
        scatterReload.Click+=async(s,e)=>{var cfg=Active.Science.Scatter;await LoadScatter(cfg.ChosenFile,cfg.Choice);};
        scatterCancel.Click+=(s,e)=>{
            CancelScatter(Active);
            if(pendingFiberPng!=null&&pendingFiberPng.Input.Scatter!=null&&pendingFiberPng.Owner==Active)CancelFiberPng();
        };
        scatterPolar.Click+=(s,e)=>{
            var view=Active.Science.Scatter.View;
            if(!scatterPolar.Enabled||view==null||resultPages.SelectedTab!=scatterPage)return;
            using(var dialog=new PolarScatterDialog(view,palette,appearance.Chinese){Opacity=Opacity})dialog.ShowDialog(this);
        };
        scatterPng.Click+=async(s,e)=>await ChooseFiberPng(false,true);
        scatterSvg.Click+=async(s,e)=>await ChooseFiberPng(true,true);
        pages.SelectedIndexChanged+=(s,e)=>{
            if(pages.SelectedTab!=scatterPage&&pendingScatter!=null)pendingScatter.Stop.Cancel();
            PresentScatter(Active);
        };
        scatterPlot.Picked+=index=>{
            var cfg=Active.Science.Scatter;
            if(resultPages.SelectedTab!=scatterPage||cfg.View!=scatterPlot.View)return;
            if(cfg.Selected!=index&&pendingFiberPng!=null&&pendingFiberPng.Input.Scatter!=null&&pendingFiberPng.Owner==Active)
                CancelFiberPng();
            cfg.Selected=index;DescribeScatter(Active);
        };
        Disposed+=(s,e)=>{if(pendingScatter!=null)pendingScatter.Stop.Cancel();};
        PresentScatter(Active);
    }

    private void SetupScatterShortcut()
    {
        ButtonLabel(scienceScatter,"XY scatter…");scienceScatter.Width=104;
        Translate(scienceScatter,"XY scatter…","XY 散点…","Select two numeric columns for an actual scatter plot","为实际散点图选择两列数值");
        scienceScatter.Click+=async(s,e)=>await ChooseScatter();
    }

    private void RefreshScatterControls()
    {
        if(scatterPage==null||Disposing||IsDisposed)return;
        bool free=!busy&&pendingScience==null&&pendingScatter==null&&pendingHistogram==null&&pendingCategory==null;
        var cfg=Active.Science.Scatter;
        scatterOpen.Enabled=scienceScatter.Enabled=free;
        scatterReload.Enabled=free&&cfg.Choice!=null;
        scatterPolar.Enabled=free&&cfg.View!=null;
        scatterCancel.Enabled=(pendingScatter!=null&&pendingScatter.Owner==Active&&!pendingScatter.Stop.IsCancellationRequested)||
            (pendingFiberPng!=null&&pendingFiberPng.Input.Scatter!=null&&pendingFiberPng.Owner==Active&&!pendingFiberPng.Stop.IsCancellationRequested);
        scatterPng.Enabled=scatterSvg.Enabled=CanExportFiberPng(Active,true);
    }

    private void CancelScatter(DocumentTab doc)
    {
        if(pendingScatter!=null&&pendingScatter.Owner==doc)
        {pendingScatter.Stop.Cancel();RefreshScatterControls();}
    }

    private void PresentScatter(DocumentTab doc)
    {
        if(scatterPage==null||Disposing||IsDisposed)return;
        if(pendingScatter!=null&&pendingScatter.Owner!=doc)pendingScatter.Stop.Cancel();
        var cfg=doc.Science.Scatter;
        scatterPlot.Bind(cfg.View,cfg.Selected);
        DescribeScatter(doc);
        RefreshScatterControls();
    }

    private void DescribeScatter(DocumentTab doc)
    {
        var cfg=doc.Science.Scatter;var view=cfg.View;
        string note=cfg.Note??"";
        if(view==null)
        {
            scatterStatus.Text=note.Length>0?note:Caption("Select a local CSV, TSV or TXT and two explicitly named axes.",
                "选择本机 CSV、TSV 或 TXT，明确指定两条轴。");
            scatterCursor.Text="";return;
        }
        string state=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0}: {1} complete pairs of {2} source rows. Missing X only {3}, Y only {4}, both {5}. No sampling, smoothing or connecting lines.",
            "{0}：{2} 个源数据行中有 {1} 对完整读数。仅缺 X {3}，仅缺 Y {4}，两者皆缺 {5}。不抽样、拟合或连线。"),
            Path.GetFileName(view.Path),view.Pairs.Count,view.Rows,view.MissingX,view.MissingY,view.MissingBoth);
        scatterStatus.Text=(note.Length==0?"":note+"\r\n")+state+"\r\n"+
            Caption("PNG and SVG use this frozen scatter. Point inspection shows the original physical rows.",
                "PNG 和 SVG 使用当前冻结散点。查看读数时保留原文件物理行。");
        if(cfg.Selected<0||cfg.Selected>=view.Pairs.Count)
        {
            scatterCursor.Text=Caption("Click a point or use arrow keys to inspect exact values.",
                "点击散点或用左右键查看精确值。");return;
        }
        var p=view.Pairs[cfg.Selected];
        int overlap=view.Coincident(p);
        scatterCursor.Text=Caption("Source row ","源文件第 ")+p.Row.ToString(CultureInfo.InvariantCulture)+Caption(" · X "," 行 · X ")+
            ScatterSnapshot.Exact(p.X)+" "+view.Spec.XUnit+" · Y "+ScatterSnapshot.Exact(p.Y)+" "+view.Spec.YUnit+
            (overlap<=1?"":Caption(" · coincident rows at this coordinate: "," · 此坐标的重合行数：")+overlap.ToString(CultureInfo.InvariantCulture));
    }

    private async Task ChooseScatter()
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null)return;
        if(pendingFiberPng!=null&&pendingFiberPng.Input.Scatter!=null)CancelFiberPng();
        var doc=Active;var cfg=doc.Science.Scatter;long rev=doc.Revision;
        using(var dialog=new ScatterDialog(appearance.Chinese,cfg.ChosenFile,InspectMappedColumns))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||dialog.Spec==null||doc!=Active||doc.Science.Scatter!=cfg||doc.Revision!=rev)return;
            RevealResultDock();resultPages.SelectedTab=scatterPage;
            await LoadScatter(dialog.FileName,dialog.Spec);
        }
    }

    private bool CurrentScatter(ScatterRequest request)
    {
        return !Disposing&&!IsDisposed&&!busy&&pendingScatter==request&&!request.Stop.IsCancellationRequested&&
            request.Owner==Active&&request.Owner.Revision==request.Revision&&request.Owner.Science.Scatter==request.Settings&&
            resultPages.SelectedTab==scatterPage&&(request.Owner==emptyDocument||documents.Contains(request.Owner));
    }

    private async Task LoadScatter(string file,ScatterSpec spec)
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null||spec==null||resultPages.SelectedTab!=scatterPage)return;
        var doc=Active;var cfg=doc.Science.Scatter;
        try{file=LocalScienceFile(file,true);}
        catch(Exception error){cfg.Note=error.GetBaseException().Message;DescribeScatter(doc);return;}
        if(pendingFiberPng!=null&&pendingFiberPng.Input.Scatter!=null)CancelFiberPng();
        cfg.ChosenFile=file;cfg.Choice=spec;
        using(var request=new ScatterRequest(doc,Caption("Reading paired numeric rows: ","正在读取配对数值行：")+Path.GetFileName(file)))
        {
            pendingScatter=request;cfg.Note=request.Loading;DescribeScatter(doc);RefreshScienceControls();
            try
            {
                var reply=await engine.Request(spec.Arguments(file),null,request.Stop.Token);
                if(!CurrentScatter(request))return;
                RequireScienceReply(reply);
                cfg.View=new ScatterSnapshot(file,spec,JsonView.Parse(reply.Text));cfg.Selected=-1;cfg.Note=null;
                PresentScatter(doc);
            }
            catch(OperationCanceledException){}
            catch(Exception error)
            {
                if(CurrentScatter(request))
                {
                    cfg.Note=Caption("XY data not loaded: ","未读取 XY 数据：")+error.GetBaseException().Message;
                    DescribeScatter(doc);
                }
            }
            finally
            {
                if(pendingScatter==request)pendingScatter=null;
                if(cfg.Note==request.Loading)
                    cfg.Note=Caption("XY read canceled. No new snapshot was applied.","已取消 XY 读取，旧图不变。");
                if(!Disposing&&!IsDisposed)
                {
                    if(doc==Active&&doc.Science.Scatter==cfg)DescribeScatter(doc);
                    RefreshScienceControls();
                }
            }
        }
    }
}
