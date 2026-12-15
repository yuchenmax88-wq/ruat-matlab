using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class FiberContourDocument
    {
        internal FiberHeatGrid Source;
        internal FiberContourSnapshot View;
        internal string Level="",Note;
        internal int Selected=-1;
    }
    private sealed class FiberContourRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly FiberContourDocument State;
        internal readonly long Revision;
        internal readonly FiberHeatGrid Source;
        internal readonly string Level,Loading;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();

        internal FiberContourRequest(DocumentTab doc,string level,string loading)
        {
            Owner=doc;State=doc.Science.Contour;Revision=doc.Revision;Source=State.Source;
            Level=level;Loading=loading;
        }
        public void Dispose(){Stop.Dispose();}
    }

    private readonly Button heatContour=new Button(),contourBack=new Button(),contourApply=new Button(),contourCancel=new Button(),contour3D=new Button();
    private readonly TextBox contourLevel=new TextBox(),contourStatus=new TextBox(),contourCursor=new TextBox();
    private readonly NumericUpDown contourIndex=new NumericUpDown();
    private readonly Label contourUnit=new Label();
    private readonly FiberContourPanel contourPlot=new FiberContourPanel();
    private TabPage contourPage;
    private FiberContourRequest pendingContour;
    private bool syncingContour;

    private void InstallFiberContour(TabControl pages)
    {
        contourPage=new TabPage("Fiber contour");
        ButtonLabel(heatContour,"Contour…");heatContour.Width=102;
        ButtonLabel(contourBack,"Back to heatmap");contourBack.Width=127;
        ButtonLabel(contourApply,"Draw level");contourApply.Width=96;
        ButtonLabel(contourCancel,"Cancel");contourCancel.Width=72;
        ButtonLabel(contour3D,"3D level…");contour3D.Width=99;contour3D.Name="contour-3d";
        var bar=new FlowLayoutPanel{Dock=DockStyle.Top,Height=40,Padding=new Padding(3),WrapContents=false,AutoScroll=true};
        var levelLabel=new Label{AutoSize=true,Margin=new Padding(8,8,0,1)};
        var indexLabel=new Label{AutoSize=true,Margin=new Padding(8,8,0,1)};
        contourUnit.AutoSize=true;contourUnit.Margin=new Padding(4,8,4,1);
        contourLevel.Width=106;contourLevel.MaxLength=64;contourLevel.Margin=new Padding(3,6,2,1);
        contourIndex.Width=72;contourIndex.Minimum=0;contourIndex.Maximum=0;contourIndex.ReadOnly=true;
        contourIndex.Margin=new Padding(3,6,2,1);
        bar.Controls.AddRange(new Control[]{contourBack,levelLabel,contourLevel,contourUnit,contourApply,contourCancel,contour3D,indexLabel,contourIndex});
        ConfigureText(contourStatus,true);contourStatus.Dock=DockStyle.Bottom;contourStatus.Height=74;
        contourStatus.WordWrap=true;contourStatus.ScrollBars=ScrollBars.Vertical;
        ConfigureText(contourCursor,true);contourCursor.Dock=DockStyle.Bottom;contourCursor.Height=57;
        contourCursor.WordWrap=true;contourCursor.ScrollBars=ScrollBars.Vertical;
        contourPage.Controls.Add(contourPlot);contourPage.Controls.Add(contourStatus);contourPage.Controls.Add(contourCursor);
        contourPage.Controls.Add(bar);pages.TabPages.Add(contourPage);

        Translate(contourPage,"Fiber contour","光纤等高线");
        Translate(heatContour,"Contour…","等高线…","Draw an explicit contour from this same frozen grid","用同一冻结网格绘制指定等值线");
        Translate(contourBack,"Back to heatmap","返回热力图");Translate(contourApply,"Draw level","绘制等值线");
        Translate(contourCancel,"Cancel","取消");
        Translate(contour3D,"3D level…","三维等值线…","View the existing frozen contour at its actual level; no surface overlay",
            "以原等值高度查看冻结的等高线，不叠加曲面。");
        Translate(levelLabel,"Level:","等值：");Translate(indexLabel,"Segment:","线段：");
        TranslateAccessible(contourLevel,"One explicit finite level in the original unit","使用原始单位指定一个有限等值");
        TranslateAccessible(contourIndex,"Select an interpolated segment number","选择插值线段编号");
        TranslateAccessible(contourStatus,"Displayed level, method, masks and path count","当前等值、算法、掩膜和路径数");
        TranslateAccessible(contourCursor,"Interpolation source quadrilateral, four original values and calculated endpoints",
            "插值使用的源四角格、四个原值和计算端点");

        heatContour.Click+=(s,e)=>{
            if(!heatContour.Enabled)return;
            RevealResultDock();resultPages.SelectedTab=contourPage;PresentContour(Active);contourLevel.Focus();
        };
        contourBack.Click+=(s,e)=>resultPages.SelectedTab=heatPage;
        contourApply.Click+=async(s,e)=>await GenerateContour();
        contourCancel.Click+=(s,e)=>CancelFiberContour(Active);
        contour3D.Click+=(s,e)=>{
            var doc=Active;
            var view=doc.Science.Contour.View;
            if(!contour3D.Enabled||resultPages.SelectedTab!=contourPage||view==null||view.Grid!=doc.Science.Heat.Grid)return;
            using(var dialog=new FiberContour3DDialog(view,palette,appearance.Chinese,i=>ReadContourSegment(view,i)){Opacity=Opacity})
                dialog.ShowDialog(this);
        };
        contourLevel.KeyDown+=async(s,e)=>{
            if(e.KeyCode!=Keys.Enter||e.Modifiers!=Keys.None)return;
            e.Handled=true;e.SuppressKeyPress=true;
            await GenerateContour();
        };
        contourLevel.TextChanged+=(s,e)=>{
            if(syncingContour)return;
            var state=Active.Science.Contour;
            CancelFiberContour(Active);
            state.Level=contourLevel.Text;
            if(state.View!=null)state.Note=Caption("Edited level is not applied. The previous result is still displayed.",
                "新等值尚未应用，当前仍显示上一结果。");
            DescribeContour(state);UpdateContourControls();
        };
        contourIndex.ValueChanged+=(s,e)=>{if(!syncingContour&&contourIndex.Value>0)PickContour((int)contourIndex.Value-1);};
        contourPlot.Picked+=PickContour;
        pages.SelectedIndexChanged+=(s,e)=>{
            if(pages.SelectedTab!=contourPage&&pendingContour!=null)pendingContour.Stop.Cancel();
            if(pages.SelectedTab==contourPage)PresentContour(Active);
        };
        Disposed+=(s,e)=>{if(pendingContour!=null)pendingContour.Stop.Cancel();};
        PresentContour(Active);
    }

    private static bool ContourEligible(FiberHeatGrid grid)
    {
        return grid!=null&&grid.Time.Samples.Count>=2&&grid.Distance.Samples.Count>=2;
    }

    private void UpdateContourControls()
    {
        if(contourPage==null||Disposing||IsDisposed)return;
        var doc=Active;var slot=doc.Science.Contour;
        bool eligible=ContourEligible(slot.Source),free=!busy&&pendingScience==null&&pendingContour==null;
        heatContour.Enabled=eligible&&free;
        contourLevel.Enabled=eligible&&!busy&&pendingScience==null;
        contourApply.Enabled=eligible&&free&&!String.IsNullOrWhiteSpace(slot.Level);
        contourCancel.Enabled=pendingContour!=null&&pendingContour.Owner==doc&&!pendingContour.Stop.IsCancellationRequested;
        contourIndex.Enabled=slot.View!=null&&slot.View.Segments.Count>0;
        contour3D.Enabled=free&&slot.View!=null;
        contourUnit.Text=eligible?"["+slot.Source.Unit+"]":"";
    }

    private void PresentContour(DocumentTab doc)
    {
        if(contourPage==null||doc!=Active||Disposing||IsDisposed)return;
        if(pendingContour!=null&&pendingContour.Owner!=doc)pendingContour.Stop.Cancel();
        var state=doc.Science.Contour;var source=doc.Science.Heat.Grid;
        if(state.Source!=source)
        {
            CancelFiberContour(doc);state.Source=source;state.View=null;state.Selected=-1;state.Note=null;state.Level="";
        }
        syncingContour=true;
        try{contourLevel.Text=state.Level;}
        finally{syncingContour=false;}
        SyncContourPick(state);DescribeContour(state);UpdateContourControls();
    }

    private void SyncContourPick(FiberContourDocument state)
    {
        syncingContour=true;
        try
        {
            contourIndex.Maximum=state.View==null?0:state.View.Segments.Count;
            contourIndex.Value=state.Selected+1;
            contourPlot.Bind(state.View,state.Selected);
        }
        finally{syncingContour=false;}
    }

    private void PickContour(int index)
    {
        var doc=Active;var state=doc.Science.Contour;
        if(resultPages.SelectedTab!=contourPage||state.View==null||state.View!=contourPlot.View||
            state.Source!=doc.Science.Heat.Grid||index<0||index>=state.View.Segments.Count)return;
        state.Selected=index;SyncContourPick(state);DescribeContour(state);
    }

    private void CancelFiberContour(DocumentTab doc)
    {
        if(pendingContour!=null&&pendingContour.Owner==doc)
        {
            pendingContour.Stop.Cancel();UpdateContourControls();
        }
    }

    private bool CurrentContour(FiberContourRequest req)
    {
        return !Disposing&&!IsDisposed&&!busy&&resultPages.SelectedTab==contourPage&&pendingContour==req&&
            !req.Stop.IsCancellationRequested&&req.Owner==Active&&req.Owner.Revision==req.Revision&&
            (req.Owner==emptyDocument||documents.Contains(req.Owner))&&req.State==req.Owner.Science.Contour&&
            req.Source==req.Owner.Science.Heat.Grid&&req.Level==req.State.Level.Trim();
    }

    private async Task GenerateContour()
    {
        if(Disposing||IsDisposed||!contourApply.Enabled||resultPages.SelectedTab!=contourPage)return;
        var doc=Active;var state=doc.Science.Contour;
        using(var req=new FiberContourRequest(doc,state.Level.Trim(),Caption("Computing one level from frozen observations…","正在从冻结实测值计算单条等值线…")))
        {
            pendingContour=req;state.Note=req.Loading;DescribeContour(state);UpdateContourControls();
            try
            {
                var reply=await engine.Request(new[]{"science-fiber-contour",req.Level},FiberContourSnapshot.Input(req.Source),req.Stop.Token);
                if(!CurrentContour(req))return;
                RequireScienceReply(reply);
                state.View=new FiberContourSnapshot(req.Source,req.Level,JsonView.Parse(reply.Text));
                state.Selected=-1;state.Note=null;SyncContourPick(state);DescribeContour(state);
            }
            catch(OperationCanceledException){}
            catch(Exception error)
            {
                if(CurrentContour(req))
                {
                    state.Note=Caption("Contour not applied: ","未应用等高线：")+error.GetBaseException().Message;
                    DescribeContour(state);
                }
            }
            finally
            {
                if(pendingContour==req)pendingContour=null;
                if(state.Note==req.Loading)state.Note=Caption("Contour request canceled; no new line was applied.","等高线请求已取消，没有应用新线。");
                if(!Disposing&&!IsDisposed&&doc==Active){DescribeContour(state);UpdateContourControls();}
            }
        }
    }

    private static string ContourN(double v){return v.ToString("G17",CultureInfo.InvariantCulture);}
    private static string ContourEndpoint(FiberContourSnapshot s,FiberContourPoint p)
    {
        var x=s.Grid.Time.Samples;var y=s.Grid.Distance.Samples;
        double elapsed=p.X*(x[x.Count-1]-x[0]);
        double distance=y[0]+p.Y*(y[y.Count-1]-y[0]);
        return "("+ContourN(elapsed)+" s, "+ContourN(distance)+" m)";
    }
    private void DescribeContour(FiberContourDocument state)
    {
        string note=state.Note==null?"":state.Note+"\r\n";
        var s=state.View;
        if(s==null)
        {
            contourCursor.Clear();
            contourStatus.Text=note+(ContourEligible(state.Source)?
                Caption("Specify a level in the original unit and select Draw level. No level is guessed.","请用原始单位输入一个等值并绘制，不自动猜测。"):
                Caption("Load an eligible frozen fiber grid: at least 2 distances × 2 observations, at most 8192 source cells.",
                    "请载入合格的冻结光纤网格：至少 2 个距离 × 2 个测次，最多 8192 个源单元。"));
            return;
        }
        contourStatus.Text=note+String.Format(CultureInfo.InvariantCulture,Caption(
            "{0} · shown level {1} {2} · {3} paths / {4} segments · {5} eligible, {6} masked quads · {7} flat triangles omitted.",
            "{0} · 显示的等值 {1} {2} · {3} 条路径 / {4} 线段 · {5} 格可用、{6} 格屏蔽 · 略去 {7} 个同值平坦三角。"),
            Path.GetFileName(s.Grid.Source.Path),ContourN(s.Level),s.Grid.Unit,s.Paths,s.Segments.Count,s.Eligible,s.Masked,s.Plateau)+
            "\r\n"+Caption("Fixed triangular interpolation within observed corners only. Line geometry is not a new measurement.",
                "固定对角的三角线性插值，只使用四角均实测的格。等值线不是新增测量。");
        if(state.Selected<0||state.Selected>=s.Segments.Count)
        {
            contourCursor.Text=s.Segments.Count==0?Caption("No line at this level. A plateau has no unique contour boundary.",
                "此等值没有线段；平坦区域没有唯一的等值线。"):
                Caption("Click near a line or choose a segment to read the four original corner values.","点击线条附近或选择编号以查看四个源顶点原值。");
            return;
        }
        contourCursor.Text=ReadContourSegment(s,state.Selected);
    }

    private string ReadContourSegment(FiberContourSnapshot s,int index)
    {
        var seg=s.Segments[index];
        var g=s.Grid;int r=seg.Row,c=seg.Column;
        return String.Format(CultureInfo.InvariantCulture,Caption(
            "Path {0}, segment {1} · original rows {2}, {3}, columns {4}, {5}: A={6}, B={7}, C={8}, D={9} {10}\r\n"+
            "Interpolated endpoints (s since {11} UTC Unix, m): {12} → {13}",
            "路径 {0} / 线段 {1} · 原始行 {2}, {3}、列 {4}, {5}：A={6}、B={7}、C={8}、D={9} {10}\r\n"+
            "插值端点（距 UTC Unix {11} 秒的相对秒数、米）：{12} → {13}"),
            seg.Path+1,index+1,g.Source.Series[r].SourceRow,g.Source.Series[r+1].SourceRow,
            g.Cell(r,c).Observation.Column,g.Cell(r,c+1).Observation.Column,
            ContourN(g.Cell(r,c).Original.Value),ContourN(g.Cell(r,c+1).Original.Value),
            ContourN(g.Cell(r+1,c).Original.Value),ContourN(g.Cell(r+1,c+1).Original.Value),g.Unit,
            ContourN(g.Time.Samples[0]),ContourEndpoint(s,seg.First),ContourEndpoint(s,seg.Last));
    }
}

