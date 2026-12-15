using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class HistogramDialog:Form
{
    private static readonly string[] Delimiters={"comma","tab","semicolon"};
    private readonly bool chinese;
    private readonly Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspector;
    private readonly TextBox file=new TextBox(),unit=new TextBox(),low=new TextBox(),high=new TextBox(),bins=new TextBox();
    private readonly CheckBox header=new CheckBox();
    private readonly ComboBox delimiter=new ComboBox(),column=new ComboBox();
    private readonly Button browse=new Button(),inspect=new Button(),apply=new Button();
    private readonly Label message=new Label();
    private MappedColumns layout;
    private CancellationTokenSource request;
    internal HistogramSpec Spec {get;private set;}
    internal string FileName {get{return file.Text;}}
    private string T(string en,string zh){return chinese?zh:en;}

    internal HistogramDialog(bool zh,string initial,Func<string,string,bool,CancellationToken,Task<MappedColumns>> scan)
    {
        chinese=zh;inspector=scan;
        Text=T("Count one numeric column into histogram bins","给一列数值分箱计数");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(690,442);MinimumSize=new Size(570,410);
        MaximizeBox=false;MinimizeBox=false;ShowInTaskbar=false;
        var g=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),ColumnCount=3,RowCount=10};
        g.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,170));g.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        g.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,131));
        for(int i=0;i<8;i++)g.RowStyles.Add(new RowStyle(SizeType.Absolute,34));
        g.RowStyles.Add(new RowStyle(SizeType.Percent,100));g.RowStyles.Add(new RowStyle(SizeType.Absolute,36));
        file.ReadOnly=true;file.Text=initial??"";
        Field(g,0,T("Local table","本机表格"),file,"hist-file",false);
        browse.Text=T("Choose file…","选择文件…");browse.Dock=DockStyle.Fill;g.Controls.Add(browse,2,0);
        delimiter.DropDownStyle=ComboBoxStyle.DropDownList;
        delimiter.Items.AddRange(new[]{T("Comma (CSV)","逗号（CSV）"),T("Tab (TSV)","制表符（TSV）"),T("Semicolon","分号")});
        delimiter.SelectedIndex=0;
        Field(g,1,T("Delimiter","分隔符"),delimiter,"hist-delimiter",false);
        inspect.Text=T("Inspect columns","检查列");inspect.Dock=DockStyle.Fill;g.Controls.Add(inspect,2,1);
        header.Checked=true;header.Text=T("First physical line is the header","首个物理行是表头");
        Field(g,2,T("Header policy","表头规则"),header,"hist-header");
        column.DropDownStyle=ComboBoxStyle.DropDownList;
        Field(g,3,T("Numeric source column","数值源列"),column,"hist-column");
        unit.MaxLength=96;low.MaxLength=high.MaxLength=64;bins.MaxLength=3;
        Field(g,4,T("Declared unit (e.g. V or 1)","声明单位（如 V 或 1）"),unit,"hist-unit");
        Field(g,5,T("Lower edge (inclusive)","下界（含）"),low,"hist-low");
        Field(g,6,T("Final upper edge (inclusive)","最终上界（含）"),high,"hist-high");
        Field(g,7,T("Number of bins (1–256)","箱数（1–256）"),bins,"hist-bins");
        message.Dock=DockStyle.Fill;g.Controls.Add(message,0,8);g.SetColumnSpan(message,3);
        var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),Width=87,DialogResult=DialogResult.Cancel};
        apply.Text=T("Count original rows","计数原始读数");apply.Name="hist-apply";apply.Width=146;
        footer.Controls.AddRange(new Control[]{cancel,apply});g.Controls.Add(footer,0,9);g.SetColumnSpan(footer,3);
        Controls.Add(g);AcceptButton=apply;CancelButton=cancel;
        browse.Click+=(s,e)=>{
            using(var f=new OpenFileDialog{Title=Text,Filter=T("Delimited text (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt",
                "分隔文本 (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt"),CheckFileExists=true,Multiselect=false})
                if(f.ShowDialog(this)==DialogResult.OK){file.Text=f.FileName;Reset();}
        };
        delimiter.SelectedIndexChanged+=(s,e)=>Reset();header.CheckedChanged+=(s,e)=>Reset();
        column.SelectedIndexChanged+=(s,e)=>RefreshChoice();
        foreach(var field in new[]{unit,low,high,bins})field.TextChanged+=(s,e)=>RefreshChoice();
        inspect.Click+=async(s,e)=>await Inspect();
        apply.Click+=(s,e)=>{
            int count;
            if(!apply.Enabled||!Count(out count))return;
            Spec=new HistogramSpec(Delimiters[delimiter.SelectedIndex],header.Checked,column.SelectedIndex+1,unit.Text.Trim(),
                low.Text.Trim(),high.Text.Trim(),count,layout);
            DialogResult=DialogResult.OK;
        };
        FormClosed+=(s,e)=>{if(request!=null)request.Cancel();};
        Reset();
    }

    private static void Field(TableLayoutPanel table,int row,string caption,Control ctrl,string id,bool span=true)
    {
        table.Controls.Add(new Label{Text=caption,TextAlign=ContentAlignment.MiddleLeft,Dock=DockStyle.Fill},0,row);
        ctrl.Dock=DockStyle.Fill;ctrl.Name=id;ctrl.AccessibleName=caption;
        table.Controls.Add(ctrl,1,row);if(span)table.SetColumnSpan(ctrl,2);
    }
    private bool Count(out int n){return Int32.TryParse(bins.Text.Trim(),NumberStyles.None,CultureInfo.InvariantCulture,out n)&&n>=1&&n<=256;}
    private void Reset()
    {
        layout=null;column.Items.Clear();
        message.Text=T("Inspect the column layout first. Bounds and units are never inferred.",
            "先检查实际源列，不推断上下界、箱数或单位。");
        RefreshChoice();
    }
    private void RefreshChoice()
    {
        bool free=request==null,ready=free&&layout!=null;
        browse.Enabled=delimiter.Enabled=header.Enabled=free;
        inspect.Enabled=free&&delimiter.SelectedIndex>=0&&!String.IsNullOrWhiteSpace(file.Text);
        column.Enabled=unit.Enabled=low.Enabled=high.Enabled=bins.Enabled=ready;
        int n;
        apply.Enabled=ready&&column.SelectedIndex>=0&&!String.IsNullOrWhiteSpace(unit.Text)&&
            !String.IsNullOrWhiteSpace(low.Text)&&!String.IsNullOrWhiteSpace(high.Text)&&Count(out n);
    }

    internal async Task Inspect()
    {
        if(request!=null||!inspect.Enabled)return;
        Reset();var c=new CancellationTokenSource();request=c;RefreshChoice();
        message.Text=T("Inspecting the first physical record…","正在检查第一物理行…");
        try
        {
            var got=await inspector(file.Text,Delimiters[delimiter.SelectedIndex],header.Checked,c.Token);
            if(c.IsCancellationRequested||IsDisposed||request!=c)return;
            layout=got;
            for(int i=0;i<got.Names.Length;i++)column.Items.Add((i+1).ToString(CultureInfo.InvariantCulture)+" · "+got.Names[i]);
            message.Text=T("Each bin includes its left edge; only the final bin also includes its right edge. Blanks and values outside are counted separately.",
                "每箱含左端，仅最后一箱还含右端。空白和区间外读数分开计数。");
        }
        catch(OperationCanceledException){}
        catch(Exception error){if(!IsDisposed&&!c.IsCancellationRequested)message.Text=error.GetBaseException().Message;}
        finally{if(request==c)request=null;c.Dispose();if(!IsDisposed)RefreshChoice();}
    }
}

internal sealed partial class Workbench
{
    private sealed class HistogramDocument
    {
        internal HistogramSnapshot View;
        internal HistogramSpec Choice;
        internal string ChosenFile,Note;
        internal int Selected=-1;
    }

    private sealed class HistogramRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly HistogramDocument Settings;
        internal readonly long Revision;
        internal readonly string Loading;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal HistogramRequest(DocumentTab doc,string loading)
        {Owner=doc;Settings=doc.Science.Histogram;Revision=doc.Revision;Loading=loading;}
        public void Dispose(){Stop.Dispose();}
    }

    private readonly Button scienceHistogram=new Button(),histOpen=new Button(),histReload=new Button(),histCancel=new Button();
    private readonly TextBox histStatus=new TextBox(),histCursor=new TextBox();
    private readonly HistogramPlotPanel histPlot=new HistogramPlotPanel();
    private HistogramRequest pendingHistogram;
    private TabPage histogramPage;

    private void InstallHistogram(TabControl pages)
    {
        histogramPage=new TabPage("Histogram");
        ButtonLabel(histOpen,"Map count column…");histOpen.Width=145;
        ButtonLabel(histReload,"Read / recount");ButtonLabel(histCancel,"Cancel");
        var bar=new FlowLayoutPanel{Dock=DockStyle.Top,Height=40,Padding=new Padding(3),WrapContents=false};
        bar.Controls.AddRange(new Control[]{histOpen,histReload,histCancel});
        ConfigureText(histStatus,true);histStatus.Dock=DockStyle.Bottom;histStatus.Height=65;histStatus.WordWrap=true;
        histStatus.ScrollBars=ScrollBars.Vertical;histCursor.ReadOnly=true;histCursor.Dock=DockStyle.Bottom;
        histogramPage.Controls.Add(histPlot);histogramPage.Controls.Add(histStatus);histogramPage.Controls.Add(histCursor);
        histogramPage.Controls.Add(bar);pages.TabPages.Add(histogramPage);
        Translate(histogramPage,"Histogram","直方图");Translate(histOpen,"Map count column…","映射计数列…");
        Translate(histReload,"Read / recount","读取 / 重计数");Translate(histCancel,"Cancel","取消");
        TranslateAccessible(histStatus,"Frozen histogram data source, full row accounting and range",
            "冻结直方图的来源、区间及各类记录计数");
        TranslateAccessible(histCursor,"Selected original histogram interval and count","所选直方箱的区间及真实计数");
        histOpen.Click+=async(s,e)=>await ChooseHistogram();
        histReload.Click+=async(s,e)=>{var c=Active.Science.Histogram;await LoadHistogram(c.ChosenFile,c.Choice);};
        histCancel.Click+=(s,e)=>CancelHistogram(Active);
        pages.SelectedIndexChanged+=(s,e)=>{
            if(pages.SelectedTab!=histogramPage&&pendingHistogram!=null)pendingHistogram.Stop.Cancel();
            PresentHistogram(Active);
        };
        histPlot.Picked+=i=>{
            var cfg=Active.Science.Histogram;
            if(resultPages.SelectedTab!=histogramPage||cfg.View!=histPlot.View)return;
            cfg.Selected=i;DescribeHistogram(Active);
        };
        Disposed+=(s,e)=>{if(pendingHistogram!=null)pendingHistogram.Stop.Cancel();};
        PresentHistogram(Active);
    }

    private void SetupHistogramShortcut()
    {
        ButtonLabel(scienceHistogram,"Histogram…");scienceHistogram.Width=106;
        Translate(scienceHistogram,"Histogram…","直方图…","Count one mapped column into explicit bins","为一列实际数值显式分箱计数");
        scienceHistogram.Click+=async(s,e)=>await ChooseHistogram();
    }

    private void RefreshHistogramControls()
    {
        if(histogramPage==null||Disposing||IsDisposed)return;
        bool free=!busy&&pendingScience==null&&pendingScatter==null&&pendingHistogram==null&&pendingCategory==null;
        histOpen.Enabled=scienceHistogram.Enabled=free;histReload.Enabled=free&&Active.Science.Histogram.Choice!=null;
        histCancel.Enabled=pendingHistogram!=null&&pendingHistogram.Owner==Active&&!pendingHistogram.Stop.IsCancellationRequested;
    }
    private void CancelHistogram(DocumentTab doc)
    {
        if(pendingHistogram!=null&&pendingHistogram.Owner==doc)
        {pendingHistogram.Stop.Cancel();RefreshHistogramControls();}
    }

    private void PresentHistogram(DocumentTab doc)
    {
        if(histogramPage==null||Disposing||IsDisposed)return;
        if(pendingHistogram!=null&&pendingHistogram.Owner!=doc)pendingHistogram.Stop.Cancel();
        var cfg=doc.Science.Histogram;
        histPlot.Bind(cfg.View,cfg.Selected);DescribeHistogram(doc);RefreshHistogramControls();
    }

    private void DescribeHistogram(DocumentTab doc)
    {
        var cfg=doc.Science.Histogram;var view=cfg.View;string note=cfg.Note??"";
        if(view==null)
        {
            histStatus.Text=note.Length!=0?note:Caption("Choose a local table, one numeric column, its unit and an interval.",
                "选择本机表格、一个数值列、单位和区间。");histCursor.Text="";return;
        }
        var s=view.Spec;
        var source=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} · column {1}: {2} [{3}] · declared interval [{4}, {5}], {6} bins.",
            "{0} · 源列 {1}：{2} [{3}] · 声明区间 [{4}, {5}]，{6} 箱。"),
            Path.GetFileName(view.Path),s.Column,s.Name,s.Unit,ScatterSnapshot.Exact(view.Edges[0]),
            ScatterSnapshot.Exact(view.Edges[view.Counts.Count]),view.Counts.Count);
        var totals=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} source rows = {1} in bins + {2} missing + {3} below + {4} above. No sampling or fill. Preview only.",
            "{0} 个源数据行 = 箱内 {1} + 缺测 {2} + 下方 {3} + 上方 {4}。不抽样、不补值，仅预览。"),
            view.Rows,view.Inside,view.Missing,view.Below,view.Above);
        histStatus.Text=(note.Length!=0?note+"\r\n":"")+source+"\r\n"+totals;
        if(cfg.Selected<0||cfg.Selected>=view.Counts.Count)
        {histCursor.Text=Caption("Select a bin for its exact interval and count.","选箱可查确切区间和计数。");return;}
        histCursor.Text=String.Format(CultureInfo.InvariantCulture,Caption("Bin {0}: {1} {2} · count {3}",
            "第 {0} 箱：{1} {2} · 共 {3} 条"),cfg.Selected+1,view.Interval(cfg.Selected),s.Unit,view.Counts[cfg.Selected]);
    }

    private async Task ChooseHistogram()
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null)return;
        var doc=Active;var cfg=doc.Science.Histogram;long rev=doc.Revision;
        using(var dialog=new HistogramDialog(appearance.Chinese,cfg.ChosenFile,InspectMappedColumns))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||dialog.Spec==null||doc!=Active||doc.Revision!=rev||
                doc.Science.Histogram!=cfg)return;
            RevealResultDock();resultPages.SelectedTab=histogramPage;
            await LoadHistogram(dialog.FileName,dialog.Spec);
        }
    }

    private bool CurrentHistogram(HistogramRequest request)
    {
        return !Disposing&&!IsDisposed&&!busy&&pendingHistogram==request&&!request.Stop.IsCancellationRequested&&
            request.Owner==Active&&request.Owner.Revision==request.Revision&&request.Owner.Science.Histogram==request.Settings&&
            resultPages.SelectedTab==histogramPage&&(request.Owner==emptyDocument||documents.Contains(request.Owner));
    }

    private async Task LoadHistogram(string file,HistogramSpec spec)
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null||spec==null||
            resultPages.SelectedTab!=histogramPage)return;
        var doc=Active;var cfg=doc.Science.Histogram;
        try{file=LocalScienceFile(file,true);}
        catch(Exception error){cfg.Note=error.GetBaseException().Message;DescribeHistogram(doc);return;}
        cfg.ChosenFile=file;cfg.Choice=spec;
        using(var request=new HistogramRequest(doc,Caption("Counting original numeric records: ","正在计数原始数值行：")+Path.GetFileName(file)))
        {
            pendingHistogram=request;cfg.Note=request.Loading;DescribeHistogram(doc);RefreshScienceControls();
            try
            {
                var reply=await engine.Request(spec.Arguments(file),null,request.Stop.Token);
                if(!CurrentHistogram(request))return;
                RequireScienceReply(reply);
                cfg.View=new HistogramSnapshot(file,spec,JsonView.Parse(reply.Text));cfg.Selected=-1;cfg.Note=null;
                PresentHistogram(doc);
            }
            catch(OperationCanceledException){}
            catch(Exception error)
            {
                if(CurrentHistogram(request))
                {
                    cfg.Note=Caption("Histogram not loaded: ","未应用直方图：")+error.GetBaseException().Message;
                    DescribeHistogram(doc);
                }
            }
            finally
            {
                if(pendingHistogram==request)pendingHistogram=null;
                if(cfg.Note==request.Loading)
                    cfg.Note=Caption("Histogram read canceled. No new snapshot was applied.","已取消直方图读取，不换用新图。");
                if(!Disposing&&!IsDisposed)
                {
                    if(doc==Active&&doc.Science.Histogram==cfg)DescribeHistogram(doc);
                    RefreshScienceControls();
                }
            }
        }
    }
}
