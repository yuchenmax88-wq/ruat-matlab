using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class FiberHeatDocument
    {
        internal SciencePreview Source;
        internal FiberHeatGrid Grid;
        internal string Failure;
        internal int Row=-1,Time=-1;
    }

    private readonly Button scienceHeat=new Button(),heatBack=new Button();
    private readonly ComboBox heatDistance=new ComboBox(),heatTime=new ComboBox();
    private readonly TextBox heatStatus=new TextBox(),heatCursor=new TextBox();
    private readonly FiberHeatmapPanel heatPlot=new FiberHeatmapPanel();
    private TabPage heatPage;
    private FiberHeatDocument heatBound;
    private bool syncingHeat;

    private void InstallFiberHeatmap(TabControl pages)
    {
        heatPage=new TabPage("Fiber heatmap");
        ButtonLabel(heatBack,"Back to CSV plot");heatBack.Width=134;
        var toolbar=new FlowLayoutPanel{Dock=DockStyle.Top,Height=40,Padding=new Padding(3),WrapContents=false,AutoScroll=true};
        var distanceLabel=new Label{AutoSize=true,Margin=new Padding(6,8,0,0)};
        var timeLabel=new Label{AutoSize=true,Margin=new Padding(6,8,0,0)};
        heatDistance.DropDownStyle=ComboBoxStyle.DropDownList;heatTime.DropDownStyle=ComboBoxStyle.DropDownList;
        heatDistance.Width=209;heatTime.Width=324;
        foreach(var c in new[]{heatDistance,heatTime})c.Margin=new Padding(3,6,3,3);
        toolbar.Controls.AddRange(new Control[]{heatBack,heatContour,distanceLabel,heatDistance,timeLabel,heatTime});
        ConfigureText(heatStatus,true);heatStatus.Dock=DockStyle.Bottom;heatStatus.Height=77;heatStatus.WordWrap=true;heatStatus.ScrollBars=ScrollBars.Vertical;
        ConfigureText(heatCursor,true);heatCursor.Dock=DockStyle.Bottom;heatCursor.Height=49;heatCursor.WordWrap=true;heatCursor.ScrollBars=ScrollBars.Vertical;
        heatPage.Controls.Add(heatPlot);heatPage.Controls.Add(heatStatus);heatPage.Controls.Add(heatCursor);heatPage.Controls.Add(toolbar);
        pages.TabPages.Add(heatPage);
        Translate(heatPage,"Fiber heatmap","光纤热力图");Translate(heatBack,"Back to CSV plot","返回 CSV 绘图");
        Translate(distanceLabel,"Distance:","距离：");Translate(timeLabel,"Time:","时刻：");
        TranslateAccessible(heatDistance,"Select an exact source distance, including cells too small to draw",
            "选择确切的源距离，包括窄于一个像素的单元");
        TranslateAccessible(heatTime,"Select an exact source observation time and column","选择确切的源测次时间和物理列");
        TranslateAccessible(heatStatus,"Frozen grid provenance, extent convention, status counts and observed range",
            "冻结网格来源、显示边界约定、状态计数和实测色标");
        TranslateAccessible(heatCursor,"Exact selected distance, time, raw reading, status and physical source",
            "所选单元的确切距离、时间、原值、状态和物理来源");
        heatBack.Click+=(s,e)=>resultPages.SelectedTab=sciencePage;
        heatPlot.Picked+=PickFiberHeat;
        heatDistance.SelectedIndexChanged+=(s,e)=>{
            if(!syncingHeat&&heatDistance.SelectedIndex>=0)
                PickFiberHeat(heatDistance.SelectedIndex,Math.Max(0,heatTime.SelectedIndex));
        };
        heatTime.SelectedIndexChanged+=(s,e)=>{
            if(!syncingHeat&&heatTime.SelectedIndex>=0)
                PickFiberHeat(Math.Max(0,heatDistance.SelectedIndex),heatTime.SelectedIndex);
        };
        pages.SelectedIndexChanged+=(s,e)=>{if(pages.SelectedTab==heatPage)PresentFiberHeat(Active);};
        PresentFiberHeat(Active);
    }

    private void SetupHeatShortcut()
    {
        ButtonLabel(scienceHeat,"Heatmap…");scienceHeat.Width=104;scienceHeat.Visible=false;
        Translate(scienceHeat,"Heatmap…","热力图…","Inspect the already loaded legacy fiber grid as a heatmap",
            "把已载入的旧光纤网格显示为热力图");
        scienceHeat.Click+=(s,e)=>{
            if(Active.Science.View==null||Active.Science.View.Legacy==null||pendingScience!=null||busy)return;
            RevealResultDock();resultPages.SelectedTab=heatPage;PresentFiberHeat(Active);heatPlot.Focus();
        };
    }

    private void RefreshHeatShortcut()
    {
        var source=Active.Science.View;
        scienceHeat.Visible=source!=null&&source.Legacy!=null;
        scienceHeat.Enabled=scienceHeat.Visible&&!busy&&pendingScience==null;
    }

    private static string HeatNumber(double v){return v.ToString("G17",CultureInfo.InvariantCulture);}

    private void PresentFiberHeat(DocumentTab doc)
    {
        if(heatPage==null||Disposing||IsDisposed||doc!=Active)return;
        var state=doc.Science.Heat;
        var snapshot=doc.Science.View;
        bool changed=state.Source!=snapshot;
        if(changed)
        {
            state.Source=snapshot;state.Grid=FiberHeatGrid.From(snapshot,out state.Failure);
            state.Row=state.Time=-1;
            if(state.Grid!=null&&doc.Science.Observation>=0)
            {state.Row=doc.Science.Channel;state.Time=doc.Science.Observation;}
        }
        if(heatBound!=state||changed)
        {
            heatBound=state;
            syncingHeat=true;
            try
            {
                heatDistance.Items.Clear();heatTime.Items.Clear();
                if(state.Grid!=null)
                {
                    foreach(var sensor in snapshot.Series)
                        heatDistance.Items.Add(HeatNumber(sensor.Distance.Value)+" m · #"+sensor.SourceRow.Value.ToString(CultureInfo.InvariantCulture));
                    foreach(var time in snapshot.Legacy.Observations)
                        heatTime.Items.Add(SciencePlotPanel.ExactTime(time.Time,true)+" · #"+
                            time.Column.ToString(CultureInfo.InvariantCulture)+" · "+time.Label);
                }
            }
            finally{syncingHeat=false;}
        }
        heatDistance.Enabled=heatTime.Enabled=state.Grid!=null;
        SyncHeatPick(state);DescribeFiberHeat(state);RefreshHeatShortcut();
    }

    private void SyncHeatPick(FiberHeatDocument state)
    {
        syncingHeat=true;
        try
        {
            heatDistance.SelectedIndex=state.Row;heatTime.SelectedIndex=state.Time;
            heatPlot.Bind(state.Grid,state.Row,state.Time);
        }
        finally{syncingHeat=false;}
    }

    private void PickFiberHeat(int row,int observation)
    {
        var doc=Active;var state=doc.Science.Heat;
        if(resultPages.SelectedTab!=heatPage||heatBound!=state||state.Grid==null||heatPlot.Grid!=state.Grid||
            state.Source!=doc.Science.View||row<0||row>=state.Grid.Distance.Samples.Count||
            observation<0||observation>=state.Grid.Time.Samples.Count)return;
        state.Row=row;state.Time=observation;
        SyncHeatPick(state);DescribeFiberHeat(state);
    }

    private void DescribeFiberHeat(FiberHeatDocument state)
    {
        var g=state.Grid;
        if(g==null)
        {
            heatCursor.Clear();
            heatStatus.Text=state.Failure=="budget"?Caption("Heatmap limit: 8192 source cells. The original 2D trace remains available.",
                "热力图上限是 8192 个源单元；仍可使用原二维图。"):
                state.Failure=="geometry"?Caption("Source centers or midpoint bounds cannot be distinguished on the display axis. Use the source trace.",
                    "源采样位置或中点边界无法在显示坐标中区分，请查看原始曲线。"):
                Caption("Load a legacy fiber CSV in the CSV plot page, then open its frozen heatmap.",
                    "请在 CSV 绘图页载入旧光纤 CSV，再打开冻结数据的热力图。");
            return;
        }
        var source=String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} · source rows {1}–{2} · {3} distances × {4} observations · [{5}] · frozen preview",
            "{0} · 源行 {1}–{2} · {3} 距离 × {4} 测次 · ［{5}］ · 冻结预览"),
            Path.GetFileName(g.Source.Path),g.Source.Legacy.FirstRow,g.Source.Legacy.LastRow,g.Distance.Samples.Count,g.Time.Samples.Count,g.Unit);
        var totals=String.Format(CultureInfo.InvariantCulture,Caption(
            "Observed {0} · Missing {1} · Raw outside threshold {2} · Explicit estimates {3}. Observed scale: {4}.",
            "实测 {0} · 缺测 {1} · 超阈值原值 {2} · 显式估计 {3}。原始实测色标：{4}。"),
            g.Observed,g.Missing,g.Suspect,g.Estimated,
            !g.Low.HasValue?Caption("none","无"):
                (g.Low==g.High?HeatNumber(g.Low.Value):HeatNumber(g.Low.Value)+" … "+HeatNumber(g.High.Value))+" "+g.Unit);
        heatStatus.Text=source+"\r\n"+totals+"\r\n"+Caption(
            "Cell edges use adjacent-center midpoints, clipped to sampled bounds. No interpolation or extrapolation by the heatmap.",
            "格界为相邻采样位置中点，截在采样范围内。热力图不做插值或外推。")+
            (g.Distance.Singleton||g.Time.Singleton?Caption(" A single-coordinate axis is a display band; it has no physical width.",
                " 单点轴仅以示意带显示，不代表物理宽度。"):"");
        if(state.Row>=0&&state.Time>=0)
        {
            var s=g.Source.Series[state.Row];var c=g.Cell(state.Row,state.Time);
            heatCursor.Text=HeatNumber(s.Distance.Value)+" m · "+g.Source.Legacy.PointCaption(s,c,appearance.Chinese)+
                " · UTC Unix s "+HeatNumber(c.Observation.Time);
        }
        else heatCursor.Text=Caption(
            "Click a cell, use arrows/Home/End, or select exact distance and time above. Tiny screen cells may need the selectors.",
            "点选单元、用方向键/Home/End 或选上方的确切距离及时刻。过小的屏幕单元可用选择列表查询。");
    }
}

