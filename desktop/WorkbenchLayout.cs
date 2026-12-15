using System;
using System.Drawing;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly LayoutStore layoutStore;
    private readonly Button layoutButton=new Button();
    private readonly ContextMenuStrip layoutMenu=new ContextMenuStrip();
    private readonly ToolStripMenuItem treeLayoutItem=new ToolStripMenuItem("Project tree");
    private readonly ToolStripMenuItem resultLayoutItem=new ToolStripMenuItem("Result dock");
    private readonly ToolStripMenuItem saveLayoutItem=new ToolStripMenuItem("Save layout");
    private readonly ToolStripMenuItem resetLayoutItem=new ToolStripMenuItem("Reset layout");
    private readonly ToolStripMenuItem layoutMessage=new ToolStripMenuItem();
    private SplitContainer projectSplit,resultSplit;
    private LayoutPreference layoutPreference=LayoutPreference.Default;
    private bool layoutReady,layoutApplying,layoutRevealed,treeDragging,resultDragging;
    private string layoutWarning;
    private bool surfaceDockFocus,surfaceDockManual;

    private void FitInitialWindow()
    {
        var screen=Screen.PrimaryScreen;
        var area=screen==null?SystemInformation.WorkingArea:screen.WorkingArea;
        int w=Math.Max(1,area.Width),h=Math.Max(1,area.Height);
        MinimumSize=new Size(Math.Min(820,w),Math.Min(580,h));
        Size=new Size(Math.Min(1240,w),Math.Min(820,h));
        StartPosition=FormStartPosition.CenterScreen;
    }

    private static Rectangle FitBounds(Rectangle bounds,Rectangle work)
    {
        if(work.Width<=0||work.Height<=0)return bounds;
        int w=Math.Max(1,Math.Min(bounds.Width,work.Width));
        int h=Math.Max(1,Math.Min(bounds.Height,work.Height));
        return new Rectangle(Bounded(bounds.X,work.Left,work.Right-w),
            Bounded(bounds.Y,work.Top,work.Bottom-h),w,h);
    }

    private void InstallLayout(SplitContainer root,SplitContainer body,FlowLayoutPanel buttons)
    {
        projectSplit=root;resultSplit=body;
        ButtonLabel(layoutButton,"Layout");
        layoutButton.AccessibleName="Show, save or reset workbench dock layout";
        layoutButton.Width=80;
        layoutMessage.Enabled=false;
        layoutMenu.Items.AddRange(new ToolStripItem[]{treeLayoutItem,resultLayoutItem,new ToolStripSeparator(),
            saveLayoutItem,resetLayoutItem,new ToolStripSeparator(),layoutMessage});
        layoutButton.Click+=(s,e)=>{UpdateLayoutMenu();layoutMenu.Show(layoutButton,new Point(0,layoutButton.Height));};
        buttons.Controls.Add(layoutButton);
        buttons.Controls.SetChildIndex(layoutButton,1);
        treeLayoutItem.Click+=(s,e)=>{
            var now=CaptureLayout();
            CommitLayout(new LayoutPreference(projectSplit.Panel1Collapsed,now.Results,now.Left,now.Top));
        };
        resultLayoutItem.Click+=(s,e)=>{
            var now=CaptureLayout();
            layoutRevealed=false;
            CommitLayout(new LayoutPreference(now.Tree,resultSplit.Panel2Collapsed,now.Left,now.Top));
        };
        saveLayoutItem.Click+=(s,e)=>{
            var now=CaptureLayout();
            layoutRevealed=false;
            CommitLayout(new LayoutPreference(!projectSplit.Panel1Collapsed,!resultSplit.Panel2Collapsed,now.Left,now.Top));
        };
        resetLayoutItem.Click+=(s,e)=>{layoutRevealed=false;CommitLayout(LayoutPreference.Default);};
        projectSplit.SplitterMoving+=(s,e)=>{if(layoutReady&&!layoutApplying)treeDragging=true;};
        resultSplit.SplitterMoving+=(s,e)=>{if(layoutReady&&!layoutApplying)resultDragging=true;};
        projectSplit.SplitterMoved+=(s,e)=>{
            bool save=treeDragging;treeDragging=false;
            if(save&&layoutReady&&!layoutApplying)CommitLayout(CaptureLayout());
        };
        resultSplit.SplitterMoved+=(s,e)=>{
            bool save=resultDragging;resultDragging=false;
            if(save&&layoutReady&&!layoutApplying)
            {
                surfaceDockManual=surfaceDockFocus;
                CommitLayout(CaptureLayout());
            }
        };
        ResizeEnd+=(s,e)=>{if(layoutReady&&!layoutApplying)ApplyLayoutPreference();};
        Shown+=(s,e)=>{
            var work=Screen.FromControl(this).WorkingArea;
            MinimumSize=new Size(Math.Min(MinimumSize.Width,work.Width),Math.Min(MinimumSize.Height,work.Height));
            Bounds=FitBounds(Bounds,work);
            layoutPreference=layoutStore.Load(out layoutWarning);
            layoutReady=true;
            ApplyLayoutPreference();
        };
        Disposed+=(s,e)=>layoutMenu.Dispose();
    }

    private void UpdateLayoutMenu()
    {
        treeLayoutItem.Checked=!projectSplit.Panel1Collapsed;
        resultLayoutItem.Checked=!resultSplit.Panel2Collapsed;
        treeLayoutItem.Text=Caption("Project tree","工程树");resultLayoutItem.Text=Caption("Result dock","结果面板");
        saveLayoutItem.Text=Caption("Save layout","保存布局");resetLayoutItem.Text=Caption("Reset layout","重置布局");
        layoutMessage.Text=layoutWarning??(layoutStore.Enabled?Caption("Local layout preferences","本机布局设置"):Caption("Layout not saved in this session","本次会话不保存布局"));
        layoutButton.Text=Caption("Layout","布局")+(layoutWarning==null?"":" !");
        layoutButton.AccessibleName=Caption("Show, save or reset workbench dock layout","显示、保存或重置工作台布局");
    }

    private static int Span(SplitContainer panel)
    {
        return Math.Max(0,(panel.Orientation==Orientation.Vertical?panel.ClientSize.Width:panel.ClientSize.Height)-panel.SplitterWidth);
    }

    private static int Bounded(int value,int min,int max)
    {
        return Math.Max(min,Math.Min(max,value));
    }

    private static int MeasuredRatio(SplitContainer panel,int fallback,int min,int max)
    {
        int span=Span(panel);
        if(span<=0||panel.Panel1Collapsed||panel.Panel2Collapsed)return fallback;
        return Bounded((int)Math.Round(panel.SplitterDistance*1000.0/span),min,max);
    }

    private static void PlaceSplit(SplitContainer panel,int ratio)
    {
        int span=Span(panel);
        if(panel.Panel1Collapsed||panel.Panel2Collapsed||span<panel.Panel1MinSize+panel.Panel2MinSize)return;
        int distance=Bounded((int)Math.Round(span*ratio/1000.0),panel.Panel1MinSize,span-panel.Panel2MinSize);
        if(panel.SplitterDistance!=distance)panel.SplitterDistance=distance;
    }

    private LayoutPreference CaptureLayout()
    {
        return new LayoutPreference(!projectSplit.Panel1Collapsed,layoutPreference.Results,
            MeasuredRatio(projectSplit,layoutPreference.Left,LayoutPreference.LeftMin,LayoutPreference.LeftMax),
            surfaceDockFocus&&!surfaceDockManual?layoutPreference.Top:
                MeasuredRatio(resultSplit,layoutPreference.Top,LayoutPreference.TopMin,LayoutPreference.TopMax));
    }

    private void ApplyLayoutPreference()
    {
        layoutApplying=true;
        try
        {
            projectSplit.Panel1Collapsed=!layoutPreference.Tree;
            resultSplit.Panel2Collapsed=!layoutPreference.Results&&!layoutRevealed;
            PlaceSplit(projectSplit,layoutPreference.Left);
            projectSplit.PerformLayout();
            PlaceSplit(resultSplit,surfaceDockFocus&&!surfaceDockManual?Math.Min(layoutPreference.Top,300):layoutPreference.Top);
            UpdateLayoutMenu();
        }
        finally {layoutApplying=false;treeDragging=resultDragging=false;}
    }

    private void CommitLayout(LayoutPreference next)
    {
        if(!layoutReady)return;
        layoutPreference=next;
        ApplyLayoutPreference();
        layoutWarning=layoutStore.Save(next);
        UpdateLayoutMenu();
    }

    private void FocusSurfaceDock(bool focus)
    {
        if(surfaceDockFocus==focus)return;
        surfaceDockFocus=focus;surfaceDockManual=false;
        if(layoutReady)ApplyLayoutPreference();
    }

    private void RevealResultDock()
    {
        if(!layoutReady||!resultSplit.Panel2Collapsed)return;
        layoutRevealed=true;
        ApplyLayoutPreference();
    }
}

