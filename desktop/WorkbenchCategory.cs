using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class CategoryDialog:Form
{
    private static readonly string[] Delimiters={"comma","tab","semicolon"};
    private readonly bool chinese;
    private readonly Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspector;
    private readonly TextBox file=new TextBox();
    private readonly CheckBox header=new CheckBox();
    private readonly ComboBox delimiter=new ComboBox(),column=new ComboBox();
    private readonly Button browse=new Button(),inspect=new Button(),apply=new Button();
    private readonly Label message=new Label();
    private MappedColumns layout;
    private CancellationTokenSource request;
    internal CategorySpec Spec {get;private set;}
    internal string FileName {get{return file.Text;}}
    private string T(string en,string zh){return chinese?zh:en;}

    internal CategoryDialog(bool zh,string initial,Func<string,string,bool,CancellationToken,Task<MappedColumns>> scan)
    {
        chinese=zh;inspector=scan;
        Text=T("Count exact text labels in one column","统计一列文本类别的频数");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(690,298);MinimumSize=new Size(570,292);
        MaximizeBox=false;MinimizeBox=false;ShowInTaskbar=false;
        var g=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),ColumnCount=3,RowCount=6};
        g.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,170));g.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        g.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,131));
        for(int i=0;i<4;i++)g.RowStyles.Add(new RowStyle(SizeType.Absolute,34));
        g.RowStyles.Add(new RowStyle(SizeType.Percent,100));g.RowStyles.Add(new RowStyle(SizeType.Absolute,36));
        file.ReadOnly=true;file.Text=initial??"";
        Field(g,0,T("Local table","本机表格"),file,"category-file",false);
        browse.Text=T("Choose file…","选择文件…");browse.Dock=DockStyle.Fill;g.Controls.Add(browse,2,0);
        delimiter.DropDownStyle=ComboBoxStyle.DropDownList;
        delimiter.Items.AddRange(new[]{T("Comma (CSV)","逗号（CSV）"),T("Tab (TSV)","制表符（TSV）"),T("Semicolon","分号")});
        delimiter.SelectedIndex=0;
        Field(g,1,T("Delimiter","分隔符"),delimiter,"category-delimiter",false);
        inspect.Text=T("Inspect columns","检查列");inspect.Dock=DockStyle.Fill;g.Controls.Add(inspect,2,1);
        header.Checked=true;header.Text=T("First physical line is the header","首个物理行是表头");
        Field(g,2,T("Header policy","表头规则"),header,"category-header");
        column.DropDownStyle=ComboBoxStyle.DropDownList;
        Field(g,3,T("Text category column","文本分类源列"),column,"category-column");
        message.Dock=DockStyle.Fill;g.Controls.Add(message,0,4);g.SetColumnSpan(message,3);
        var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),Width=87,DialogResult=DialogResult.Cancel};
        apply.Text=T("Count exact labels","统计原始标签");apply.Name="category-apply";apply.Width=146;
        footer.Controls.AddRange(new Control[]{cancel,apply});g.Controls.Add(footer,0,5);g.SetColumnSpan(footer,3);
        Controls.Add(g);AcceptButton=apply;CancelButton=cancel;
        browse.Click+=(s,e)=>{
            using(var f=new OpenFileDialog{Title=Text,Filter=T("Delimited text (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt",
                "分隔文本 (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt"),CheckFileExists=true,Multiselect=false})
                if(f.ShowDialog(this)==DialogResult.OK){file.Text=f.FileName;Reset();}
        };
        delimiter.SelectedIndexChanged+=(s,e)=>Reset();header.CheckedChanged+=(s,e)=>Reset();
        column.SelectedIndexChanged+=(s,e)=>RefreshChoice();
        inspect.Click+=async(s,e)=>await Inspect();
        apply.Click+=(s,e)=>{
            if(!apply.Enabled)return;
            Spec=new CategorySpec(Delimiters[delimiter.SelectedIndex],header.Checked,column.SelectedIndex+1,layout);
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
    private void Reset()
    {
        layout=null;column.Items.Clear();
        message.Text=T("Inspect the actual layout first. No column is inferred.",
            "请先检查实际列布局，不会自动猜测分类列。");
        RefreshChoice();
    }
    private void RefreshChoice()
    {
        bool free=request==null,ready=free&&layout!=null;
        browse.Enabled=delimiter.Enabled=header.Enabled=free;
        inspect.Enabled=free&&delimiter.SelectedIndex>=0&&!String.IsNullOrWhiteSpace(file.Text);
        column.Enabled=ready;
        apply.Enabled=ready&&column.SelectedIndex>=0;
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
            message.Text=T("Keep exact labels in first-seen order. Empty or ASCII-blank cells are missing; case, spacing and other Unicode are not merged.",
                "按首次出现排序。空字段或纯 ASCII 空白视为缺测；其他文本保留大小写、空格和 Unicode 差异。");
        }
        catch(OperationCanceledException){}
        catch(Exception error){if(!IsDisposed&&!c.IsCancellationRequested)message.Text=error.GetBaseException().Message;}
        finally{if(request==c)request=null;c.Dispose();if(!IsDisposed)RefreshChoice();}
    }
}

internal sealed partial class Workbench
{
    private sealed class CategoryDocument
    {
        internal CategorySnapshot View;
        internal CategorySpec Choice;
        internal string ChosenFile,Note;
        internal int Selected=-1;
    }

    private sealed class CategoryRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly CategoryDocument Settings;
        internal readonly long Revision;
        internal readonly string Loading;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal CategoryRequest(DocumentTab doc,string loading)
        {Owner=doc;Settings=doc.Science.Category;Revision=doc.Revision;Loading=loading;}
        public void Dispose(){Stop.Dispose();}
    }

    private readonly Button scienceCategory=new Button(),catOpen=new Button(),catReload=new Button(),catCancel=new Button();
    private readonly TextBox catStatus=new TextBox(),catCursor=new TextBox();
    private readonly CategoryPlotPanel catPlot=new CategoryPlotPanel();
    private readonly ListView catList=new ListView();
    private CategorySnapshot listedCategory;
    private bool listingCategories;
    private CategoryRequest pendingCategory;
    private TabPage categoryPage;

    private void InstallCategory(TabControl pages)
    {
        categoryPage=new TabPage("Category bars");
        ButtonLabel(catOpen,"Map count column…");catOpen.Width=145;
        ButtonLabel(catReload,"Read / recount");ButtonLabel(catCancel,"Cancel");
        var bar=new FlowLayoutPanel{Dock=DockStyle.Top,Height=40,Padding=new Padding(3),WrapContents=false};
        bar.Controls.AddRange(new Control[]{catOpen,catReload,catCancel});
        ConfigureText(catStatus,true);catStatus.Dock=DockStyle.Bottom;catStatus.Height=65;catStatus.WordWrap=true;
        catStatus.ScrollBars=ScrollBars.Vertical;catCursor.ReadOnly=true;catCursor.Dock=DockStyle.Bottom;
        catList.Dock=DockStyle.Right;catList.Width=365;catList.View=View.Details;catList.FullRowSelect=true;
        catList.MultiSelect=false;catList.HideSelection=false;catList.HeaderStyle=ColumnHeaderStyle.Nonclickable;
        catList.Columns.Add("#",36);
        catList.Columns.Add("Exact label",153);
        catList.Columns.Add("Count",62);
        catList.Columns.Add("First row",79);
        TranslateHeaders(catList,new[]{"#","Exact label","Count","First row"},new[]{"#","精确标签","频数","首次行"});
        categoryPage.SizeChanged+=(s,e)=>catList.Width=Math.Min(365,Math.Max(142,categoryPage.ClientSize.Width/3));
        TranslateAccessible(catList,"Category list with exact label, count, and first physical row","类别列表：精确标签、频数、首次物理行");
        catList.SelectedIndexChanged+=(s,e)=>{
            if(listingCategories||catList.SelectedIndices.Count!=1||resultPages.SelectedTab!=categoryPage)return;
            PickCategory(Active,catList.SelectedIndices[0]);
        };
        categoryPage.Controls.Add(catPlot);categoryPage.Controls.Add(catList);categoryPage.Controls.Add(catStatus);categoryPage.Controls.Add(catCursor);
        categoryPage.Controls.Add(bar);pages.TabPages.Add(categoryPage);
        Translate(categoryPage,"Category bars","分类柱图");Translate(catOpen,"Map count column…","映射分类列…");
        Translate(catReload,"Read / recount","读取 / 重计数");Translate(catCancel,"Cancel","取消");
        TranslateAccessible(catStatus,"Frozen category source and complete row counts",
            "冻结分类图的来源和全部行计数");
        TranslateAccessible(catCursor,"Selected exact text label, count and first physical row","所选精确标签、频数及首次物理行");
        catOpen.Click+=async(s,e)=>await ChooseCategory();
        catReload.Click+=async(s,e)=>{var c=Active.Science.Category;await LoadCategory(c.ChosenFile,c.Choice);};
        catCancel.Click+=(s,e)=>CancelCategory(Active);
        pages.SelectedIndexChanged+=(s,e)=>{
            if(pages.SelectedTab!=categoryPage&&pendingCategory!=null)pendingCategory.Stop.Cancel();
            PresentCategory(Active);
        };
        catPlot.Picked+=i=>{
            var cfg=Active.Science.Category;
            if(resultPages.SelectedTab!=categoryPage||cfg.View!=catPlot.View)return;
            PickCategory(Active,i);
        };
        Disposed+=(s,e)=>{if(pendingCategory!=null)pendingCategory.Stop.Cancel();};
        PresentCategory(Active);
    }

    private void SetupCategoryShortcut()
    {
        ButtonLabel(scienceCategory,"Categories…");scienceCategory.Width=106;
        Translate(scienceCategory,"Categories…","分类柱图…","Count exact categories from one mapped column","统计一列原始文本的类别频数");
        scienceCategory.Click+=async(s,e)=>await ChooseCategory();
    }

    private void RefreshCategoryControls()
    {
        if(categoryPage==null||Disposing||IsDisposed)return;
        bool free=!busy&&pendingScience==null&&pendingScatter==null&&pendingHistogram==null&&pendingCategory==null;
        catOpen.Enabled=scienceCategory.Enabled=free;catReload.Enabled=free&&Active.Science.Category.Choice!=null;
        catCancel.Enabled=pendingCategory!=null&&pendingCategory.Owner==Active&&!pendingCategory.Stop.IsCancellationRequested;
    }
    private void CancelCategory(DocumentTab doc)
    {
        if(pendingCategory!=null&&pendingCategory.Owner==doc)
        {pendingCategory.Stop.Cancel();RefreshCategoryControls();}
    }

    private void PresentCategory(DocumentTab doc)
    {
        if(categoryPage==null||Disposing||IsDisposed)return;
        if(pendingCategory!=null&&pendingCategory.Owner!=doc)pendingCategory.Stop.Cancel();
        var cfg=doc.Science.Category;
        catPlot.Bind(cfg.View,cfg.Selected);SyncCategoryList(cfg);DescribeCategory(doc);RefreshCategoryControls();
    }

    private void PickCategory(DocumentTab doc,int index)
    {
        var cfg=doc.Science.Category;
        if(doc!=Active||cfg.View==null||cfg.View!=catPlot.View||index<0||index>=cfg.View.Counts.Count)return;
        cfg.Selected=index;catPlot.Bind(cfg.View,index);SyncCategoryList(cfg);DescribeCategory(doc);
    }

    private void SyncCategoryList(CategoryDocument cfg)
    {
        if(listingCategories)return;
        listingCategories=true;
        catList.BeginUpdate();
        try
        {
            if(listedCategory!=cfg.View)
            {
                catList.Items.Clear();listedCategory=cfg.View;
                if(listedCategory!=null)
                    for(int i=0;i<listedCategory.Counts.Count;i++)
                    {
                        var c=listedCategory.Counts[i];
                        catList.Items.Add(new ListViewItem(new[]{(i+1).ToString(CultureInfo.InvariantCulture),
                            CategorySnapshot.ShowLabel(c.Label),c.Count.ToString(CultureInfo.InvariantCulture),
                            c.FirstRow.ToString(CultureInfo.InvariantCulture)}));
                    }
            }
            int selected=catList.SelectedIndices.Count==1?catList.SelectedIndices[0]:-1;
            if(selected!=cfg.Selected)
            {
                if(selected>=0)catList.Items[selected].Selected=false;
                if(cfg.Selected>=0&&cfg.Selected<catList.Items.Count)
                {
                    var item=catList.Items[cfg.Selected];item.Selected=true;item.Focused=true;item.EnsureVisible();
                }
            }
        }
        finally{catList.EndUpdate();listingCategories=false;}
    }

    private void DescribeCategory(DocumentTab doc)
    {
        var cfg=doc.Science.Category;var view=cfg.View;string note=cfg.Note??"";
        if(view==null)
        {
            catStatus.Text=note.Length!=0?note:Caption("Choose a local table and an explicit text category column.",
                "选择本机表格并指定一个文本分类列。");catCursor.Text="";return;
        }
        var s=view.Spec;
        var source=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} · column {1}: {2} · exact labels in first-seen order.",
            "{0} · 物理列 {1}：{2} · 按首次出现排列精确类别。"),
            Path.GetFileName(view.Path),s.Column,CategorySnapshot.ShowLabel(s.Name));
        var totals=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} source rows = {1} counted + {2} missing. {3} categories. No sampling or normalization. Preview only.",
            "{0} 个源数据行 = 已计数 {1} + 缺测 {2}。共 {3} 类。不抽样、不归一化，仅预览。"),
            view.Rows,view.Counted,view.Missing,view.Counts.Count);
        catStatus.Text=(note.Length!=0?note+"\r\n":"")+source+"\r\n"+totals;
        if(cfg.Selected<0||cfg.Selected>=view.Counts.Count)
        {
            catCursor.Text=view.Rows==0?Caption("The source header has zero data rows.","只有源表头，数据行数为零。"):
                view.Counts.Count==0?Caption("All source data rows are missing.","所有数据行在此列均为缺测。"):
                Caption("Select a bar or its numbered list row to inspect the full label.","选择柱或编号行查看完整标签。");
            return;
        }
        var c=view.Counts[cfg.Selected];
        catCursor.Text=String.Format(CultureInfo.InvariantCulture,Caption(
            "#{0} {1} · count {2} · first physical row {3}, column {4}",
            "#{0} {1} · 共 {2} 条 · 首次位于物理行 {3}，列 {4}"),
            cfg.Selected+1,CategorySnapshot.ShowLabel(c.Label),c.Count,c.FirstRow,s.Column);
    }

    private async Task ChooseCategory()
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null)return;
        var doc=Active;var cfg=doc.Science.Category;long rev=doc.Revision;
        using(var dialog=new CategoryDialog(appearance.Chinese,cfg.ChosenFile,InspectMappedColumns))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||dialog.Spec==null||doc!=Active||doc.Revision!=rev||
                doc.Science.Category!=cfg)return;
            RevealResultDock();resultPages.SelectedTab=categoryPage;
            await LoadCategory(dialog.FileName,dialog.Spec);
        }
    }

    private bool CurrentCategory(CategoryRequest request)
    {
        return !Disposing&&!IsDisposed&&!busy&&pendingCategory==request&&!request.Stop.IsCancellationRequested&&
            request.Owner==Active&&request.Owner.Revision==request.Revision&&request.Owner.Science.Category==request.Settings&&
            resultPages.SelectedTab==categoryPage&&(request.Owner==emptyDocument||documents.Contains(request.Owner));
    }

    private async Task LoadCategory(string file,CategorySpec spec)
    {
        if(busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null||spec==null||
            resultPages.SelectedTab!=categoryPage)return;
        var doc=Active;var cfg=doc.Science.Category;
        try{file=LocalScienceFile(file,true);}
        catch(Exception error){cfg.Note=error.GetBaseException().Message;DescribeCategory(doc);return;}
        cfg.ChosenFile=file;cfg.Choice=spec;
        using(var request=new CategoryRequest(doc,Caption("Counting original text labels: ","正在计数原始文本标签：")+Path.GetFileName(file)))
        {
            pendingCategory=request;cfg.Note=request.Loading;DescribeCategory(doc);RefreshScienceControls();
            try
            {
                var reply=await engine.Request(spec.Arguments(file),null,request.Stop.Token);
                if(!CurrentCategory(request))return;
                RequireScienceReply(reply);
                cfg.View=new CategorySnapshot(file,spec,JsonView.Parse(reply.Text));cfg.Selected=-1;cfg.Note=null;
                PresentCategory(doc);
            }
            catch(OperationCanceledException){}
            catch(Exception error)
            {
                if(CurrentCategory(request))
                {
                    cfg.Note=Caption("Category not loaded: ","未应用分类柱图：")+error.GetBaseException().Message;
                    DescribeCategory(doc);
                }
            }
            finally
            {
                if(pendingCategory==request)pendingCategory=null;
                if(cfg.Note==request.Loading)
                    cfg.Note=Caption("Category read canceled. No new snapshot was applied.","已取消分类读取，不换用新图。");
                if(!Disposing&&!IsDisposed)
                {
                    if(doc==Active&&doc.Science.Category==cfg)DescribeCategory(doc);
                    RefreshScienceControls();
                }
            }
        }
    }
}
