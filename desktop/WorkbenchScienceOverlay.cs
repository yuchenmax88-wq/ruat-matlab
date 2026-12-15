using System;
using System.Drawing;
using System.Linq;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.Windows.Forms;

internal sealed class ScienceOverlayDialog : Form
{
    private readonly SciencePreview view;
    private readonly bool chinese;
    private readonly CheckedListBox channels=new CheckedListBox();
    private readonly Label message=new Label();
    private readonly ComboBox layout=new ComboBox();
    private readonly Button apply=new Button();
    internal int[] Selection {get;private set;}
    private string T(string en,string zh){return chinese?zh:en;}
    internal ScienceViewMode Mode {get{return (ScienceViewMode)layout.SelectedIndex;}}

    internal ScienceOverlayDialog(SciencePreview view,int[] current,bool zh,ScienceViewMode mode=ScienceViewMode.Overlay)
    {
        this.view=view;chinese=zh;
        Text=T("Compare recorded channels","比较实际采样通道");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(565,380);MinimumSize=new Size(470,335);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        var panel=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),ColumnCount=1,RowCount=5};
        panel.RowStyles.Add(new RowStyle(SizeType.Absolute,27));panel.RowStyles.Add(new RowStyle(SizeType.Absolute,30));
        panel.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        panel.RowStyles.Add(new RowStyle(SizeType.Absolute,48));panel.RowStyles.Add(new RowStyle(SizeType.Absolute,36));
        panel.Controls.Add(new Label{Dock=DockStyle.Fill,Text=T(
            "Choose channels from this frozen snapshot. Units are never converted.",
            "从这份已读快照选通道。不做单位换算。")},0,0);
        layout.Dock=DockStyle.Fill;layout.DropDownStyle=ComboBoxStyle.DropDownList;
        layout.AccessibleName=T("Comparison layout","比较图布局");
        layout.Items.AddRange(new object[]{T("One Y axis (matching units)","共用 Y 轴（单位一致）"),
            T("Left and right Y (different units)","左右双 Y 轴（单位不同）"),
            T("2–4 linked panels (independent Y)","2–4 个联动窗格（Y 轴独立）")});
        layout.SelectedIndex=(int)mode;
        panel.Controls.Add(layout,0,1);
        channels.Dock=DockStyle.Fill;channels.CheckOnClick=true;
        channels.AccessibleName=T("Recorded series and verified unit tokens","实测通道及已验证单位");
        foreach(var s in view.Series)channels.Items.Add(s.Caption);
        foreach(int i in current)if(i>=0&&i<channels.Items.Count)channels.SetItemChecked(i,true);
        panel.Controls.Add(channels,0,2);
        message.Dock=DockStyle.Fill;message.Padding=new Padding(0,6,0,0);panel.Controls.Add(message,0,3);
        var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),DialogResult=DialogResult.Cancel,Width=92};
        apply.Text=T("Show overlay","显示叠图");apply.Width=125;
        footer.Controls.AddRange(new Control[]{cancel,apply});panel.Controls.Add(footer,0,4);
        Controls.Add(panel);CancelButton=cancel;AcceptButton=apply;
        layout.SelectedIndexChanged+=(s,e)=>Explain(channels.CheckedIndices.Cast<int>().ToArray());
        channels.ItemCheck+=(s,e)=>{
            var after=Enumerable.Range(0,channels.Items.Count).Where(i=>i==e.Index?
                e.NewValue==CheckState.Checked:channels.GetItemChecked(i)).ToArray();
            Explain(after);
        };
        apply.Click+=(s,e)=>{
            int[] values=channels.CheckedIndices.Cast<int>().ToArray();
            if(IndependentSciencePlan.Problem(view,values,Mode)!=null)return;
            Selection=values;DialogResult=DialogResult.OK;
        };
        Explain(channels.CheckedIndices.Cast<int>().ToArray());
    }

    private void Explain(int[] wanted)
    {
        var mode=Mode;
        string reason=IndependentSciencePlan.Problem(view,wanted,mode);
        apply.Text=mode==ScienceViewMode.Overlay?T("Show overlay","显示叠图"):T("Show comparison","显示比较图");
        apply.Enabled=reason==null;
        if(mode==ScienceViewMode.DualY)
        {
            message.Text=reason==null?T("Left: ","左轴：")+view.Series[wanted[0]].Caption+
                T(" · Right: "," · 右轴：")+view.Series[wanted[1]].Caption:
                T("Select exactly two channels with different unit tokens.","请选择两个单位标记不同的通道。");
            return;
        }
        if(mode==ScienceViewMode.SmallMultiples)
        {
            message.Text=reason==null?T("Shared time; separate Y ranges and missing bins. PNG/SVG not available in this layout.",
                "共用时间，各有 Y 值范围与缺测。此布局暂不导出 PNG/SVG。"):
                T("Select 2 to 4 different recorded channels.","请选择 2 到 4 个不同的实测通道。");
            return;
        }
        if(reason=="unit")
            message.Text=T("Different units cannot share this axis. Select identical unit tokens (for example only degC, not K).",
                "不同单位不能共轴。请选择完全相同的单位，例如都为 degC，不混用 K。");
        else if(reason!=null)message.Text=T("Select 2 to 4 different recorded channels.","请选择 2 到 4 个不同的实测通道。");
        else message.Text=T("Missing markers and extrema remain separate. Export the selected channels together as PNG or SVG.",
            "各通道缺测及极值分开显示。可把所选通道一起导出为 PNG 或 SVG。");
    }
}

internal sealed partial class Workbench
{
    private readonly Button scienceOverlay=new Button(),scienceSingle=new Button();
    private readonly ScienceOverlayPanel overlayPlot=new ScienceOverlayPanel();
    private readonly IndependentSciencePanel independentPlot=new IndependentSciencePanel();

    private static bool ScienceOverlayActive(DocumentTab doc)
    {
        var s=doc.Science;
        return s.Overlay!=null&&s.Overlay.Source==s.View&&s.OverlayRevision==doc.Revision;
    }

    private static bool ScienceIndependentActive(DocumentTab doc)
    {
        var cfg=doc.Science;
        return cfg.Independent!=null&&cfg.Independent.Source==cfg.View&&cfg.OverlayRevision==doc.Revision;
    }

    private static bool ScienceCompareActive(DocumentTab doc){return ScienceOverlayActive(doc)||ScienceIndependentActive(doc);}

    private void SetupScienceOverlay()
    {
        ButtonLabel(scienceOverlay,"Overlay…");scienceOverlay.Width=91;
        ButtonLabel(scienceSingle,"Single trace");scienceSingle.Width=91;
        overlayPlot.Visible=independentPlot.Visible=false;
        scienceOverlay.Click+=(s,e)=>ChooseScienceOverlay();
        scienceSingle.Click+=(s,e)=>DropScienceOverlay(Active);
        overlayPlot.Picked+=index=>{
            var doc=Active;
            var cfg=doc.Science;
            if(resultPages.SelectedTab!=sciencePage||!ScienceOverlayActive(doc)||overlayPlot.View!=cfg.Overlay)return;
            if(cfg.OverlayPoint!=index)CancelFiberPng();
            cfg.OverlayPoint=index;
            string value=overlayPlot.SelectedCaption();
            scienceCursor.Text=String.IsNullOrEmpty(value)?OverlayLegend():value;
        };
        independentPlot.Picked+=index=>{
            var doc=Active;
            var cfg=doc.Science;
            if(resultPages.SelectedTab!=sciencePage||!ScienceIndependentActive(doc)||independentPlot.View!=cfg.Independent)return;
            if(cfg.OverlayPoint!=index)CancelFiberPng();
            cfg.OverlayPoint=index;
            scienceCursor.Text=independentPlot.SelectedCaption();
        };
        Translate(scienceOverlay,"Compare…","比较…","Compare channels using a shared axis, dual Y axes, or separate panels",
            "比较通道：共用 Y 轴、左右双 Y 轴或独立窗格");
        Translate(scienceSingle,"Single trace","单通道","Return to the single channel plot and its export",
            "返回单通道曲线和导出");
    }

    private string OverlayLegend()
    {
        return Caption("● observed · ◇ extrema only · □ extrema in missing buckets · numbered lanes: missing · ring: coincident",
            "● 实测 · ◇ 仅保留极值 · □ 缺测箱极值 · 编号横道：缺测 · 圆环：实测位置重合");
    }

    private void ChooseScienceOverlay()
    {
        var doc=Active;var cfg=doc.Science;var snapshot=cfg.View;long revision=doc.Revision;
        if(busy||pendingScience!=null||resultPages.SelectedTab!=sciencePage||!ScienceOverlayPlan.Eligible(snapshot))return;
        bool independent=ScienceIndependentActive(doc);
        int[] indexes=independent?cfg.Independent.Series.Select(s=>s.SourceIndex).ToArray():
            ScienceOverlayActive(doc)?cfg.Overlay.Series.Select(s=>s.SourceIndex).ToArray():
            cfg.Channel>=0&&cfg.Channel<snapshot.Series.Count?new[]{cfg.Channel}:new int[0];
        using(var selector=new ScienceOverlayDialog(snapshot,indexes,appearance.Chinese,independent?cfg.Independent.Mode:ScienceViewMode.Overlay))
        {
            if(selector.ShowDialog(this)!=DialogResult.OK)return;
            AttachScienceOverlay(doc,snapshot,revision,selector.Selection,selector.Mode);
        }
    }

    private bool AttachScienceOverlay(DocumentTab doc,SciencePreview snapshot,long revision,int[] indexes,ScienceViewMode mode=ScienceViewMode.Overlay)
    {
        if(doc!=Active||doc.Science.View!=snapshot||doc.Revision!=revision||
            (doc!=emptyDocument&&!documents.Contains(doc))||resultPages.SelectedTab!=sciencePage||
            pendingScience!=null||busy||IndependentSciencePlan.Problem(snapshot,indexes,mode)!=null)return false;
        var plan=mode==ScienceViewMode.Overlay?new ScienceOverlayPlan(snapshot,indexes):null;
        var independent=mode!=ScienceViewMode.Overlay?new IndependentSciencePlan(snapshot,indexes,mode):null;
        CancelFiberPng();
        var cfg=doc.Science;
        cfg.Overlay=plan;cfg.Independent=independent;cfg.OverlayPoint=-1;cfg.OverlayRevision=revision;
        PresentScienceSurface(doc);ScienceDescription(doc);RefreshScienceControls();
        if(independent!=null)independentPlot.Focus();else overlayPlot.Focus();
        return true;
    }

    private void DropScienceOverlay(DocumentTab doc)
    {
        var cfg=doc.Science;
        if(cfg.Overlay==null&&cfg.Independent==null)return;
        if(pendingFiberPng!=null&&pendingFiberPng.Owner==doc)CancelFiberPng();
        cfg.Overlay=null;cfg.Independent=null;cfg.OverlayPoint=-1;
        if(doc==Active&&!Disposing&&!IsDisposed)
        {
            PresentScienceSurface(doc);scienceCursor.Text=ScienceLegend();
            ScienceDescription(doc);RefreshScienceControls();
        }
    }
}

internal enum ScienceViewMode { Overlay, DualY, SmallMultiples }

// The source and its individual Trace objects determine all data. Only geometry
// is linked across channels: no shared value range, resampling, or conversions.
internal sealed class IndependentSciencePlan
{
    internal readonly SciencePreview Source;
    internal readonly ScienceViewMode Mode;
    internal readonly OverlaySeries[] Series;
    internal readonly OverlayPoint[] Points;
    internal readonly double Left,Right;
    internal readonly double?[] Minimum,Maximum;

    internal static string Problem(SciencePreview source,int[] selected,ScienceViewMode mode)
    {
        if(mode==ScienceViewMode.Overlay)return ScienceOverlayPlan.Problem(source,selected);
        if(mode!=ScienceViewMode.DualY&&mode!=ScienceViewMode.SmallMultiples)return "layout";
        if(!ScienceOverlayPlan.Eligible(source))return "source";
        if(selected==null||selected.Length<2||selected.Length>(mode==ScienceViewMode.DualY?2:4))return "count";
        if(selected.Any(i=>i<0||i>=source.Series.Count)||selected.Distinct().Count()!=selected.Length)return "selection";
        if(mode==ScienceViewMode.DualY&&String.Equals(source.Series[selected[0]].Unit,
            source.Series[selected[1]].Unit,StringComparison.Ordinal))return "same-unit";
        return null;
    }

    internal IndependentSciencePlan(SciencePreview source,int[] selected,ScienceViewMode mode)
    {
        if(mode==ScienceViewMode.Overlay||Problem(source,selected,mode)!=null)throw new ArgumentException("Invalid independent time-series selection.");
        Source=source;Mode=mode;
        Series=selected.Select(i=>new OverlaySeries(i,source.Series[i])).ToArray();
        Points=Series.SelectMany((s,c)=>s.Trace.Points.Select((p,i)=>new OverlayPoint(c,i,p))).ToArray();
        if(Points.Length>ScienceOverlayPlan.MaxMarkers)throw new InvalidOperationException("Independent plot marker budget exceeded.");
        var single=source.Automatic&&source.First==source.Last;
        Left=single?source.First:source.Start;Right=single?source.Last:source.End;
        Minimum=new double?[Series.Length];Maximum=new double?[Series.Length];
        for(int c=0;c<Series.Length;c++)
        {
            var points=Series[c].Trace.Points;
            if(points.Count==0)continue;
            Minimum[c]=points.Min(p=>p.Data.Value);Maximum[c]=points.Max(p=>p.Data.Value);
        }
    }

    internal float X(double time,Rectangle box)
    {return (float)(box.Left+SciencePlotPanel.Fraction(time,Left,Right)*box.Width);}

    internal PointF Position(int channel,SciencePoint point,Rectangle box)
    {
        return new PointF(X(point.Time,box),(float)(box.Bottom-SciencePlotPanel.Fraction(point.Value,
            Minimum[channel].Value,Maximum[channel].Value)*box.Height));
    }

    internal RectangleF MissingBox(int bin,Rectangle box,int lane)
    {
        var left=box.Left+box.Width*(float)bin/Source.Bins;
        var right=box.Left+box.Width*(float)(bin+1)/Source.Bins;
        return new RectangleF(left,box.Bottom+2+lane*6,right-left,4);
    }

    internal string Caption(int index,bool zh)
    {
        if(index<0||index>=Points.Length)return "";
        var pick=Points[index];var marker=pick.Marker;var series=Series[pick.Channel].Source;
        string axis=Mode==ScienceViewMode.DualY?(pick.Channel==0?(zh?"左轴":"left Y"):(zh?"右轴":"right Y")):
            (zh?"窗格 ":"panel ")+(pick.Channel+1);
        string kind=marker.Mark==ScienceMark.MixedGap?(zh?"缺测箱中的原始极值":"raw extremum in missing bucket"):
            marker.Mark==ScienceMark.Envelope?(zh?"仅保留原始极值":"raw extremum only"):(zh?"实测":"observed");
        return axis+" · "+series.Name+" · "+SciencePlotPanel.ExactTime(marker.Data.Time,Source.Utc)+" · "+
            marker.Data.Value.ToString("G17",CultureInfo.InvariantCulture)+" "+series.Unit+" · "+kind;
    }

    internal int Adjacent(int index,int direction)
    {
        if(Points.Length==0)return -1;
        if(index<0)return 0;
        var current=Points[index];
        for(int c=current.Channel+direction;c>=0&&c<Series.Length;c+=direction)
        {
            int best=-1;double distance=Double.PositiveInfinity;
            for(int p=0;p<Points.Length;p++)
            {
                var next=Points[p];if(next.Channel!=c)continue;
                var dt=Math.Abs(next.Marker.Data.Time-current.Marker.Data.Time);
                if(dt<distance){distance=dt;best=p;}
            }
            if(best>=0)return best;
        }
        return index;
    }
}

internal sealed class IndependentSciencePanel:Control
{
    private IndependentSciencePlan view;
    private Rectangle[] bounds=new Rectangle[0];
    private int selected=-1;
    private bool chinese;
    private Color axis;
    private Color[] colors={Color.SteelBlue,Color.DarkRed,Color.DarkGreen,Color.DarkViolet};
    private static readonly DashStyle[] patterns={DashStyle.Solid,DashStyle.Dash,DashStyle.Dot,DashStyle.DashDot};
    internal event Action<int> Picked;
    internal IndependentSciencePlan View {get{return view;}}
    internal Rectangle BoundsFor(int c){return c<bounds.Length?bounds[c]:Rectangle.Empty;}
    internal Color Ink(int c){return colors[c];}
    internal string SelectedCaption(){return view==null?"":view.Caption(selected,chinese);}

    internal IndependentSciencePanel(){Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;}
    private string T(string en,string zh){return chinese?zh:en;}

    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;BackColor=palette.Surface;ForeColor=palette.Text;axis=palette.Outline;
        colors=palette.HighContrast?new[]{palette.Text,palette.Text,palette.Text,palette.Text}:palette.Dark?
            new[]{palette.Plot,palette.Caution,palette.Comment,Color.FromArgb(231,171,248)}:
            new[]{palette.Plot,Color.FromArgb(150,48,29),palette.Comment,Color.FromArgb(115,52,152)};
        AccessibleName=T("Linked time-series. Left or right: inspect real points; up or down: switch channel.",
            "联动时序图。左右查看真实采样；上下切换通道。");Invalidate();
    }

    internal void Bind(IndependentSciencePlan next,int index)
    {
        if(view==next&&selected==index)return;
        if(view!=next)bounds=new Rectangle[0];
        view=next;selected=index;Invalidate();
    }

    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);bounds=new Rectangle[0];Invalidate();}

    private void Choose(int index)
    {
        if(view==null||index<0||index>=view.Points.Length||selected==index)return;
        selected=index;
        var handler=Picked;if(handler!=null)handler(index);
        Invalidate();
    }

    protected override bool IsInputKey(Keys key)
    {
        var code=key&Keys.KeyCode;
        return code==Keys.Left||code==Keys.Right||code==Keys.Up||code==Keys.Down||code==Keys.Home||base.IsInputKey(key);
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(view!=null&&view.Points.Length>0&&e.Modifiers==Keys.None)
        {
            int next;
            switch(e.KeyCode)
            {
                case Keys.Home:next=0;break;
                case Keys.Up:next=view.Adjacent(selected,-1);break;
                case Keys.Down:next=view.Adjacent(selected,1);break;
                case Keys.Left:next=selected<0?0:Math.Max(0,selected-1);break;
                case Keys.Right:next=Math.Min(view.Points.Length-1,selected+1);break;
                default:base.OnKeyDown(e);return;
            }
            Choose(next);e.Handled=e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&view!=null&&bounds.Length==view.Series.Length)
        {
            int best=-1;float distance=100;
            for(int i=0;i<view.Points.Length;i++)
            {
                var marker=view.Points[i];var rect=bounds[marker.Channel];
                if(e.X<rect.Left||e.X>rect.Right||e.Y<rect.Top||e.Y>rect.Bottom)continue;
                var pixel=view.Position(marker.Channel,marker.Marker.Data,rect);
                float dx=e.X-pixel.X,dy=e.Y-pixel.Y,d=dx*dx+dy*dy;
                if(d<distance){distance=d;best=i;}
            }
            if(best>=0){Focus();Choose(best);}
        }
        base.OnMouseDown(e);
    }

    private void TextAt(Graphics g,string text,Rectangle rectangle,Color color,TextFormatFlags align=TextFormatFlags.Left)
    {
        if(rectangle.Width>2&&rectangle.Height>2)
            TextRenderer.DrawText(g,text,Font,rectangle,color,TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|
                TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding|align);
    }

    private static void Shape(Graphics g,ScienceMark kind,PointF p,Pen stroke,Brush fill)
    {
        if(kind==ScienceMark.MixedGap)g.DrawRectangle(stroke,p.X-3,p.Y-3,6,6);
        else if(kind==ScienceMark.Envelope)
            g.DrawPolygon(stroke,new[]{new PointF(p.X,p.Y-4),new PointF(p.X+4,p.Y),
                new PointF(p.X,p.Y+4),new PointF(p.X-4,p.Y)});
        else g.FillEllipse(fill,p.X-2.5f,p.Y-2.5f,5,5);
    }

    private void Ticks(Graphics g,int c,Rectangle box,bool onRight,int gutter)
    {
        int x=onRight?box.Right+7:3;
        var align=onRight?TextFormatFlags.Left:TextFormatFlags.Right;
        if(!view.Minimum[c].HasValue)
        {
            TextAt(g,T("No readings","无有效值"),new Rectangle(x,box.Top-7,gutter-10,16),colors[c],align);
            return;
        }
        double low=view.Minimum[c].Value,high=view.Maximum[c].Value;
        string lo=low.ToString("G6",CultureInfo.InvariantCulture),hi=high.ToString("G6",CultureInfo.InvariantCulture);
        if(lo==hi&&low!=high)
        {
            lo=low.ToString("G17",CultureInfo.InvariantCulture);
            hi=high.ToString("G17",CultureInfo.InvariantCulture);
        }
        if(low==high)
            TextAt(g,lo,new Rectangle(x,box.Top+box.Height/2-8,gutter-10,16),colors[c],align);
        else
        {
            TextAt(g,hi,new Rectangle(x,box.Top-7,gutter-10,16),colors[c],align);
            TextAt(g,lo,new Rectangle(x,box.Bottom-8,gutter-10,16),colors[c],align);
        }
    }

    private void CaptionAt(Graphics g,int c,int y,int x,int width,bool dual)
    {
        string key=dual?(c==0?T("Left Y: ","左 Y："):T("Right Y: ","右 Y：")):(c+1)+". ";
        var s=view.Series[c];
        using(var pen=new Pen(colors[c],2){DashStyle=patterns[c]})g.DrawLine(pen,x,y+8,x+18,y+8);
        TextAt(g,key+"["+s.Source.Unit+"] "+s.Source.Name+" · "+s.Trace.Valid+T(" valid / "," 有效 / ")+s.Trace.Missing+T(" missing"," 缺测"),
            new Rectangle(x+22,y,width-22,16),colors[c]);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);bounds=new Rectangle[0];
        if(view==null)return;
        var graphics=e.Graphics;
        bool dual=view.Mode==ScienceViewMode.DualY;
        int n=view.Series.Length;
        int gutter=Math.Min(144,Math.Max(74,Width/(dual?5:4))),right=dual?gutter:14;
        const int foot=33, dualTop=42, paneHead=21, paneTail=9;
        int usable=Height-foot-(dual?dualTop+14:0),width=Width-gutter-right;
        if(width<108||usable<(dual?28:n*(paneHead+paneTail+22)))
        {
            TextAt(graphics,T("Enlarge the result pane to see every axis.","请放大结果区，以显示全部坐标轴。"),
                new Rectangle(6,5,Width-12,25),ForeColor);
            return;
        }
        bounds=new Rectangle[n];
        for(int c=0;c<n;c++)
        {
            int top=dual?dualTop+3:usable*c/n+paneHead;
            int height=dual?usable-3:usable*(c+1)/n-paneTail-top;
            bounds[c]=new Rectangle(gutter,top,width,height);
            CaptionAt(graphics,c,dual?2+c*17:top-paneHead,7,Width-14,dual);
        }
        for(int j=0;j<(dual?1:n);j++)
        {
            var box=bounds[j];
            using(var outline=new Pen(axis))graphics.DrawRectangle(outline,box);
            if(selected>=0&&selected<view.Points.Length)
            {
                var hit=view.Points[selected].Marker.Data;
                float x=view.X(hit.Time,box);
                using(var cursor=new Pen(axis){DashStyle=DashStyle.Dot})graphics.DrawLine(cursor,x,box.Top,x,box.Bottom);
            }
        }
        for(int c=0;c<n;c++)
        {
            var box=bounds[c];var trace=view.Series[c].Trace;
            var state=graphics.Save();
            graphics.SetClip(Rectangle.Inflate(box,4,3),CombineMode.Intersect);
            try
            {
                using(var stroke=new Pen(colors[c],1.5f){DashStyle=patterns[c]})
                    foreach(var link in trace.Segments)graphics.DrawLine(stroke,view.Position(c,link.A,box),view.Position(c,link.B,box));
                using(var pen=new Pen(colors[c],1.4f))
                using(var fill=new SolidBrush(colors[c]))
                    foreach(var marker in trace.Points)Shape(graphics,marker.Mark,view.Position(c,marker.Data,box),pen,fill);
            }
            finally{graphics.Restore(state);}
            using(var brush=new SolidBrush(colors[c]))
                foreach(int bin in trace.Gaps)graphics.FillRectangle(brush,view.MissingBox(bin,box,dual?c:0));
            if(dual)
            {
                TextAt(graphics,(c+1).ToString(CultureInfo.InvariantCulture),new Rectangle(box.Left-20,box.Bottom+c*6,14,9),
                    colors[c],TextFormatFlags.Right);
            }
            Ticks(graphics,c,box,dual&&c==1,gutter);
        }
        if(selected>=0&&selected<view.Points.Length)
        {
            var pick=view.Points[selected];var pos=view.Position(pick.Channel,pick.Marker.Data,bounds[pick.Channel]);
            using(var ring=new Pen(ForeColor,1.6f))graphics.DrawEllipse(ring,pos.X-6,pos.Y-6,12,12);
        }
        int y=Height-foot+1,half=width/2;
        string time=SciencePlotPanel.ExactTime(view.Left,view.Source.Utc);
        if(view.Left==view.Right)TextAt(graphics,time,new Rectangle(gutter,y,width,15),ForeColor,TextFormatFlags.HorizontalCenter);
        else
        {
            TextAt(graphics,time,new Rectangle(gutter,y,half,15),ForeColor);
            TextAt(graphics,SciencePlotPanel.ExactTime(view.Right,view.Source.Utc),new Rectangle(gutter+half,y,width-half,15),
                ForeColor,TextFormatFlags.Right);
        }
        TextAt(graphics,view.Source.Utc?T("Time [UTC]","时间 [UTC]"):T("Time [s]","时间 [s]"),
            new Rectangle(gutter,y+15,width,15),ForeColor,TextFormatFlags.HorizontalCenter);
        if(Focused)ControlPaint.DrawFocusRectangle(graphics,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}

