using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

internal sealed class WorkbenchPalette
{
    internal readonly Color Shell,Surface,Text,Plot,Outline,Keyword,Comment,Caution,Selection,SelectionText;
    internal readonly bool HighContrast,Dark;
    internal WorkbenchPalette(bool dark,bool highContrast)
    {
        HighContrast=highContrast;
        Dark=dark&&!highContrast;
        if(highContrast)
        {
            Shell=SystemColors.Control;Surface=SystemColors.Window;Text=SystemColors.WindowText;
            Plot=Outline=Keyword=Comment=Caution=Text;
        }
        else if(Dark)
        {
            Shell=Color.FromArgb(40,45,54); Surface=Color.FromArgb(26,30,38); Text=Color.FromArgb(236,240,248);
            Plot=Color.FromArgb(115,198,255); Outline=Color.FromArgb(157,170,187);
            Keyword=Color.FromArgb(162,200,255); Comment=Color.FromArgb(145,214,160);
            Caution=Color.FromArgb(255,179,139);
        }
        else
        {
            Shell=SystemColors.Control; Surface=Color.White; Text=Color.FromArgb(24,34,45);
            Plot=Color.FromArgb(29,95,159); Outline=Color.FromArgb(83,104,126);
            Keyword=Color.FromArgb(24,65,145); Comment=Color.FromArgb(28,112,62);
            Caution=Color.DarkRed;
        }
        Selection=SystemColors.Highlight;SelectionText=SystemColors.HighlightText;
    }
}

internal sealed partial class Workbench
{
    private readonly Button appearanceButton=new Button();
    private readonly ContextMenuStrip appearanceMenu=new ContextMenuStrip();
    private readonly ToolStripMenuItem englishItem=new ToolStripMenuItem("English"), chineseItem=new ToolStripMenuItem("简体中文"),
        lightItem=new ToolStripMenuItem(),darkItem=new ToolStripMenuItem(),resetAppearanceItem=new ToolStripMenuItem(),
        appearanceMessage=new ToolStripMenuItem();
    private readonly List<Action> shellCaptions=new List<Action>();
    private AppearancePreference appearance=AppearancePreference.Default;
    private AppearanceStore appearanceStore;
    private WorkbenchPalette palette;
    private bool appearanceInstalled;
    private string appearanceWarning;
    private bool appearanceSaveFailed;
    private TabPage signalPage,diagnosticsPage;
    private string Caption(string en,string zh){return appearance.Chinese?zh:en;}

    private void Translate(Control control,string en,string zh,string accessibleEn=null,string accessibleZh=null)
    {
        shellCaptions.Add(()=>{
            control.Text=Caption(en,zh);
            if(accessibleEn!=null)control.AccessibleName=Caption(accessibleEn,accessibleZh);
        });
    }

    private void TranslateAccessible(Control control,string en,string zh)
    {
        shellCaptions.Add(()=>control.AccessibleName=Caption(en,zh));
    }

    private void TranslateHeaders(ListView list,string[] english,string[] chinese)
    {
        if(list.Columns.Count!=english.Length||english.Length!=chinese.Length)
            throw new InvalidOperationException("Incorrect workbench column localization.");
        shellCaptions.Add(()=>{
            string[] names=appearance.Chinese?chinese:english;
            for(int i=0;i<names.Length;i++)list.Columns[i].Text=names[i];
        });
    }

    private void InstallAppearance(AppearanceStore store,FlowLayoutPanel toolbar)
    {
        appearanceStore=store;
        ButtonLabel(appearanceButton,"Appearance");appearanceButton.Width=97;
        appearanceMessage.Enabled=false;
        appearanceMenu.Items.AddRange(new ToolStripItem[]{englishItem,chineseItem,new ToolStripSeparator(),
            lightItem,darkItem,new ToolStripSeparator(),resetAppearanceItem,appearanceMessage});
        appearanceButton.Click+=(s,e)=>ShowAppearanceMenu();
        englishItem.Click+=(s,e)=>CommitAppearance(new AppearancePreference(false,appearance.Dark));
        chineseItem.Click+=(s,e)=>CommitAppearance(new AppearancePreference(true,appearance.Dark));
        lightItem.Click+=(s,e)=>CommitAppearance(new AppearancePreference(appearance.Chinese,false));
        darkItem.Click+=(s,e)=>CommitAppearance(new AppearancePreference(appearance.Chinese,true));
        resetAppearanceItem.Click+=(s,e)=>CommitAppearance(AppearancePreference.Default);
        toolbar.Controls.Add(appearanceButton);toolbar.Controls.SetChildIndex(appearanceButton,2);
        Disposed+=(s,e)=>appearanceMenu.Dispose();

        Translate(open,"Open…","打开…","Open an engineering project or model","打开工程或模型");
        Translate(save,"Save As…","另存为…","Save a new engineering project","另存为新工程");
        Translate(run,"Run","运行");Translate(export,"Export…","导出…");
        Translate(modelLibraryButton,"Model Library…","模型库…","Model Library (Ctrl+L)","模型库（Ctrl+L）");
        Translate(undoTabButton,"Undo","撤销","Undo the latest source edit (Ctrl+Z)","撤销最后一次源编辑（Ctrl+Z）");
        Translate(redoTabButton,"Redo","重做","Redo the last source undo (Ctrl+Y)","重做刚撤销的源编辑（Ctrl+Y）");
        Translate(closeTabButton,"Close Tab","关闭标签","Close active document","关闭当前文档");
        Translate(recovery,"Recovery…","草稿恢复…");
        Translate(signalPage,"Waveforms","波形");Translate(diagnosticsPage,"Result and diagnostics","结果与诊断");
        Translate(draftCheckPage,"Draft check","草稿检查");Translate(workspacePage,"Workspace","工作区");
        Translate(syntaxPage,"Syntax preview","语法预览");Translate(databasePane,"Database","数据库");
        Translate(debugPage,"Live debug","实时调试");
        TranslateAccessible(documentTabs,"Open engineering documents","已打开的工程文档");
        TranslateAccessible(resultPages,"Workbench results and tools","工作台结果和工具");
        TranslateAccessible(tree,"Project tree","工程树");
        TranslateAccessible(output,"Engine output as reported","引擎原始输出");
        TranslateAccessible(channels,"Recorded waveform channel","已记录波形的通道");
        Translate(checkDraftButton,"Check Draft","检查草稿","Check draft source (F7)","检查草稿源码（F7）");
        Translate(jumpToDraftButton,"Go to source","定位到源码","Go to draft error position (F8)","定位到草稿错误（F8）");
        Translate(completeAtCaret,"Complete","补全","Suggest graph statement at the source caret (Control J)","在源码光标处建议语句（Ctrl+J）");
        Translate(workspaceList,"List","列出","List saved workspace variables","列出已保存的工作区变量");
        Translate(workspaceSubmit,"Inspect","查看","Run a read-only workspace query","运行只读工作区查询");
        Translate(workspaceCancel,"Cancel","取消","Cancel pending workspace query","取消正在等待的工作区查询");
        Translate(stageCell,"Stage cell","暂存单元格","Stage the selected matrix cell as an unsaved change","把所选单元格暂存为未保存的修改");
        Translate(undoCell,"Undo cell","撤销单元格","Undo the unsaved matrix cell change","撤销未保存的单元格修改");
        Translate(inspectBindings,"Inspect","查看","Inspect stored engineering inputs without running","不运行模型，查看已存的工程输入");
        Translate(previousBindings,"Previous","上一页","Previous page of stored inputs","上一页工程输入");
        Translate(nextBindings,"Next","下一页","Next page of stored inputs","下一页工程输入");
        Translate(debugStart,"Start / Reset","启动 / 重置","Start an isolated live debugger for the shown graph source","启动独立的信号图实时调试");
        Translate(debugStep,"Next boundary","下一边界","Commit one real graph boundary","执行到下一个实际仿真边界");
        Translate(debugContinue,"Continue","继续");
        Translate(debugPause,"Pause","暂停","Request pause after the current batch","在当前一批边界完成后暂停");
        Translate(debugStop,"Stop","停止","Cancel and discard the current graph debugger","取消并退出当前信号图调试");
        TranslateHeaders(workspaceVars,new[]{"Name","Type","Shape","Unit"},new[]{"名称","类型","形状","单位"});
        TranslateHeaders(bindingList,new[]{"Alias","Exact revision","Value","Unit","Review"},new[]{"别名","精确修订","数值","单位","审核"});

        appearance=appearanceStore.Load(out appearanceWarning);
        appearanceInstalled=true;
        ApplyAppearance();
    }

    private void ShowAppearanceMenu()
    {
        UpdateAppearanceMenu();
        appearanceMenu.Show(appearanceButton,new Point(0,appearanceButton.Height));
    }

    private void UpdateAppearanceMenu()
    {
        englishItem.Checked=!appearance.Chinese;chineseItem.Checked=appearance.Chinese;
        lightItem.Checked=!appearance.Dark;darkItem.Checked=appearance.Dark;
        lightItem.Text=Caption("Light","浅色");darkItem.Text=Caption("Dark","深色");
        resetAppearanceItem.Text=Caption("Reset appearance","重置外观");
        if(appearanceWarning!=null)
        {
            string prefix=appearanceSaveFailed?Caption("Applied, not saved: ","已应用，未保存："):
                Caption("Default used; existing setting kept: ","已使用默认值，保留原设置：");
            appearanceMessage.Text=prefix+appearanceWarning;
        }
        else if(SystemInformation.HighContrast)
            appearanceMessage.Text=Caption("Windows high contrast overrides theme colors","Windows 高对比度已覆盖主题颜色");
        else appearanceMessage.Text=appearanceStore.Enabled?Caption("Local appearance preferences","本机外观设置"):
            Caption("Not saved in this session","本次会话不保存外观");
        appearanceButton.Text=Caption("Appearance","外观")+(appearanceWarning==null?"":" !");
        appearanceButton.AccessibleName=Caption("Language and theme (Ctrl+Shift+T)","语言和主题（Ctrl+Shift+T）");
    }

    private void CommitAppearance(AppearancePreference preference)
    {
        appearance=preference;
        appearanceWarning=appearanceStore.Save(preference);
        appearanceSaveFailed=appearanceWarning!=null;
        ApplyAppearance();
    }

    private void RefreshDocumentCaption()
    {
        string name=Caption("RUAT Workbench","RUAT 工作台");
        Text=Active.Path==null?name:name+" · "+System.IO.Path.GetFileName(Active.Path);
    }

    private TreeNode AddCaptionNode(TreeNodeCollection parent,string en,string zh)
    {
        Func<string> label=()=>Caption(en,zh);
        var node=parent.Add(label());
        node.Tag=label;
        return node;
    }

    private static void RefreshTreeCaptions(TreeNodeCollection nodes)
    {
        foreach(TreeNode node in nodes)
        {
            var label=node.Tag as Func<string>;
            if(label!=null)node.Text=label();
            RefreshTreeCaptions(node.Nodes);
        }
    }

    private void ApplyAppearance()
    {
        SuspendLayout();
        try
        {
            foreach(var update in shellCaptions)update();
            UpdateAppearanceMenu();
            UpdateLayoutMenu();
            RefreshDocumentCaption();
            RefreshTreeCaptions(tree.Nodes);
            if(Active.Path==null)state.Text=Caption("Open a versioned project or a source model.","打开版本化工程或源模型。");
            RefreshPalette();
        }
        finally {ResumeLayout(true);}
    }

    protected override void OnSystemColorsChanged(EventArgs e)
    {
        base.OnSystemColorsChanged(e);
        if(appearanceInstalled&&!Disposing&&!IsDisposed)
        {
            UpdateAppearanceMenu();
            RefreshPalette();
        }
    }

    private void RefreshPalette()
    {
        palette=new WorkbenchPalette(appearance.Dark,SystemInformation.HighContrast);
        ApplyColors(this,palette);
        foreach(ListViewItem row in bindingList.Items)
            row.ForeColor=BindingColor((string)row.Tag);
        wave.SetPresentation(palette,appearance.Chinese);
        CancelFiberPng();
        sciencePlot.Present(palette,appearance.Chinese);
        scienceSurface.Present(palette,appearance.Chinese);
        overlayPlot.Present(palette,appearance.Chinese);
        scatterPlot.Present(palette,appearance.Chinese);
        histPlot.Present(palette,appearance.Chinese);
        catPlot.Present(palette,appearance.Chinese);
        heatPlot.Present(palette,appearance.Chinese);
        PresentFiberHeat(Active);
        contourPlot.Present(palette,appearance.Chinese);
        PresentContour(Active);
        PresentScatter(Active);PresentHistogram(Active);PresentCategory(Active);
        PresentScienceSurface(Active);
        QueueSyntax(Active);
        Invalidate(true);
    }

    private Color BindingColor(string severity)
    {
        return severity=="caution"?palette.Caution:palette.Text;
    }

    private static void ApplyColors(Control control,WorkbenchPalette colors)
    {
        // No owner-draw, font change, Text assignment, control replacement
        // or process/UI culture changes. Edit messages and IME stay native.
        var grid=control as DataGridView;
        if(grid!=null)
        {
            grid.BackgroundColor=colors.Surface;grid.GridColor=colors.Outline;
            grid.EnableHeadersVisualStyles=colors.HighContrast||!colors.Dark;
            foreach(var style in new[]{grid.DefaultCellStyle,grid.RowHeadersDefaultCellStyle,grid.ColumnHeadersDefaultCellStyle})
            {
                style.BackColor=colors.Surface;style.ForeColor=colors.Text;
                style.SelectionBackColor=colors.Selection;style.SelectionForeColor=colors.SelectionText;
            }
        }
        else if(control is Button)
        {
            // Leave standard button and focus rendering in the OS palette,
            // rather than inheriting dark foreground onto a native light face.
            var button=(Button)control;
            button.ForeColor=SystemColors.ControlText;
            button.BackColor=SystemColors.Control;
            button.UseVisualStyleBackColor=true;
        }
        else if(control is TextBoxBase||control is TreeView||control is ListView||control is ComboBox)
        {
            control.BackColor=colors.Surface;control.ForeColor=colors.Text;
        }
        else if(control is Form||control is Panel||control is SplitContainer||control is TabPage||control is Label)
        {
            control.BackColor=colors.Shell;
            control.ForeColor=colors.HighContrast?SystemColors.ControlText:colors.Text;
        }
        foreach(Control child in control.Controls)ApplyColors(child,colors);
    }

    private bool HandleAppearanceKey(Keys keys)
    {
        if(keys!=(Keys.Control|Keys.Shift|Keys.T))return false;
        ShowAppearanceMenu();
        return true;
    }
}
