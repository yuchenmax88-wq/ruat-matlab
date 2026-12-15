using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.Linq;
using System.Windows.Forms;

internal sealed class OverlaySeries
{
    internal readonly int SourceIndex;
    internal readonly ScienceSeries Source;
    internal readonly ScienceTrace Trace;
    internal OverlaySeries(int i,ScienceSeries source){SourceIndex=i;Source=source;Trace=new ScienceTrace(source);}
}

internal sealed class OverlayPoint
{
    internal readonly int Channel,Point;
    internal readonly ScienceMarker Marker;
    internal OverlayPoint(int channel,int point,ScienceMarker m){Channel=channel;Point=point;Marker=m;}
    internal Tuple<double,double> Key {get{return Tuple.Create(Marker.Data.Time,Marker.Data.Value);}}
}

// One isolated viewport of existing typed data. Never combine statistics,
// bridge a channel's gaps, interpolate a value, or convert an affine unit.
internal sealed class ScienceOverlayPlan
{
    internal const int MaxChannels=4,MaxMarkers=2048;
    internal readonly SciencePreview Source;
    internal readonly OverlaySeries[] Series;
    internal readonly OverlayPoint[] Points;
    internal readonly double Left,Right,Minimum,Maximum;
    internal readonly bool HasValues;
    internal readonly string Unit;
    private readonly Dictionary<Tuple<double,double>,int[]> coincidences;

    internal static bool Eligible(SciencePreview v)
    {return v!=null&&v.Legacy==null&&v.Series.Count>=2&&v.Bins>0&&v.Bins<=256;}

    internal static string Problem(SciencePreview view,int[] selected)
    {
        if(!Eligible(view))return "source";
        if(selected==null||selected.Length<2||selected.Length>MaxChannels)return "count";
        if(selected.Any(i=>i<0||i>=view.Series.Count)||selected.Distinct().Count()!=selected.Length)return "selection";
        string unit=view.Series[selected[0]].Unit;
        if(selected.Any(i=>!String.Equals(view.Series[i].Unit,unit,StringComparison.Ordinal)))return "unit";
        return null;
    }

    internal ScienceOverlayPlan(SciencePreview source,int[] selection)
    {
        string problem=Problem(source,selection);
        if(problem!=null)throw new ArgumentException("Invalid overlay: "+problem);
        Source=source;Unit=source.Series[selection[0]].Unit;
        Series=selection.Select(i=>new OverlaySeries(i,source.Series[i])).ToArray();
        Points=Series.SelectMany((s,c)=>s.Trace.Points.Select((p,i)=>new OverlayPoint(c,i,p))).ToArray();
        if(Points.Length>MaxMarkers)throw new InvalidOperationException("Overlay marker budget exceeded.");
        var singles=source.Automatic&&source.First==source.Last;
        Left=singles?source.First:source.Start;Right=singles?source.Last:source.End;
        HasValues=Points.Length>0;
        Minimum=HasValues?Points.Min(p=>p.Marker.Data.Value):0;
        Maximum=HasValues?Points.Max(p=>p.Marker.Data.Value):0;
        coincidences=new Dictionary<Tuple<double,double>,int[]>();
        foreach(var group in Points.Select((v,i)=>new {Key=v.Key,Index=i}).GroupBy(k=>k.Key))
            if(group.Count()>1)coincidences.Add(group.Key,group.Select(x=>x.Index).ToArray());
    }

    internal int[] Overlap(int index)
    {
        int[] others;
        return coincidences.TryGetValue(Points[index].Key,out others)?others:new[]{index};
    }

    internal IEnumerable<int> CoincidentCenters {get{return coincidences.Values.Select(p=>p[0]);}}

    internal PointF Project(SciencePoint p,Rectangle bounds)
    {
        return new PointF((float)(bounds.Left+SciencePlotPanel.Fraction(p.Time,Left,Right)*bounds.Width),
            (float)(bounds.Bottom-SciencePlotPanel.Fraction(p.Value,Minimum,Maximum)*bounds.Height));
    }

    internal RectangleF Gap(int bin,Rectangle bounds,int channel,int pitch=9,int height=6,int offset=3)
    {
        float l=bounds.Left+(float)bin*bounds.Width/Source.Bins;
        float r=bounds.Left+(float)(bin+1)*bounds.Width/Source.Bins;
        return new RectangleF(l,bounds.Bottom+offset+channel*pitch,r-l,height);
    }

    private static string Mark(ScienceMark status,bool chinese)
    {
        if(status==ScienceMark.MixedGap)return chinese?"缺测箱中的原始极值":"raw extremum in a missing-data bucket";
        if(status==ScienceMark.Envelope)return chinese?"仅保留原始极值":"raw extremum only";
        return chinese?"实测值":"observed";
    }

    internal string Caption(int index,bool chinese)
    {
        if(index<0||index>=Points.Length)return "";
        var sample=Points[index].Marker.Data;
        return SciencePlotPanel.ExactTime(sample.Time,Source.Utc)+" · "+
            sample.Value.ToString("G17",CultureInfo.InvariantCulture)+" "+Unit+" · "+
            String.Join(" / ",Overlap(index).Select(i=>{
                var p=Points[i];
                return Series[p.Channel].Source.Name+" ("+Mark(p.Marker.Mark,chinese)+")";
            }));
    }

    internal int AdjacentChannel(int current,int delta)
    {
        if(Points.Length==0)return -1;
        if(current<0)return 0;
        var point=Points[current];
        for(int j=point.Channel+delta;j>=0&&j<Series.Length;j+=delta)
        {
            int best=-1;double distance=Double.PositiveInfinity;
            for(int i=0;i<Points.Length;i++)
            {
                var p=Points[i];
                if(p.Channel!=j)continue;
                double d=Math.Abs(p.Marker.Data.Time-point.Marker.Data.Time);
                if(d<distance){best=i;distance=d;}
            }
            if(best>=0)return best;
        }
        return current;
    }
}

internal sealed class ScienceOverlayPanel:Control
{
    private ScienceOverlayPlan view;
    private Rectangle plot;
    private int selected=-1;
    private bool chinese;
    private Color axis=Color.SlateGray;
    private Color[] colors={Color.SteelBlue,Color.DarkRed,Color.DarkGreen,Color.DarkViolet};
    private static readonly DashStyle[] patterns={DashStyle.Solid,DashStyle.Dash,DashStyle.Dot,DashStyle.DashDot};
    internal event Action<int> Picked;
    internal ScienceOverlayPlan View {get{return view;}}
    internal Rectangle PlotBounds {get{return plot;}}
    internal Color ChannelInk(int i){return colors[i];}

    internal ScienceOverlayPanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        AccessibleName="Overlaid recorded time-series. Left/right inspect points, up/down changes channel.";
    }

    internal void Present(WorkbenchPalette p,bool zh)
    {
        chinese=zh;BackColor=p.Surface;ForeColor=p.Text;axis=p.Outline;
        colors=p.HighContrast?new[]{p.Text,p.Text,p.Text,p.Text}:p.Dark?
            new[]{p.Plot,p.Caution,p.Comment,Color.FromArgb(231,171,248)}:
            new[]{p.Plot,Color.FromArgb(150,48,29),p.Comment,Color.FromArgb(115,52,152)};
        AccessibleName=zh?"多通道时序叠图。左右查看样本，上下切换通道。":
            "Overlaid recorded time-series. Left/right inspect points, up/down changes channel.";
        Invalidate();
    }

    internal void Bind(ScienceOverlayPlan next,int index)
    {
        if(view==next&&selected==index)return;
        if(view!=next)plot=Rectangle.Empty;
        view=next;selected=index;Invalidate();
    }

    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);plot=Rectangle.Empty;Invalidate();}

    internal string SelectedCaption(){return view==null?"":view.Caption(selected,chinese);}

    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Up:case Keys.Down:case Keys.Home:return true;
            default:return base.IsInputKey(key);
        }
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(view!=null&&view.Points.Length>0&&e.Modifiers==Keys.None)
        {
            int next;
            switch(e.KeyCode)
            {
                case Keys.Left:next=Math.Max(0,selected-1);break;
                case Keys.Right:next=Math.Min(view.Points.Length-1,selected+1);break;
                case Keys.Up:next=view.AdjacentChannel(selected,-1);break;
                case Keys.Down:next=view.AdjacentChannel(selected,1);break;
                case Keys.Home:next=0;break;
                default:base.OnKeyDown(e);return;
            }
            Choose(next);e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&view!=null&&!plot.IsEmpty&&Rectangle.Inflate(plot,4,4).Contains(e.Location))
        {
            Focus();
            int nearest=-1;float limit=100;
            for(int i=0;i<view.Points.Length;i++)
            {
                PointF p=view.Project(view.Points[i].Marker.Data,plot);
                float dx=p.X-e.X,dy=p.Y-e.Y,d=dx*dx+dy*dy;
                if(d<limit){limit=d;nearest=i;}
            }
            if(nearest>=0)Choose(nearest);
        }
        base.OnMouseDown(e);
    }

    private void Choose(int index)
    {
        if(view==null||selected==index||index<0||index>=view.Points.Length)return;
        selected=index;
        var onPick=Picked;if(onPick!=null)onPick(index);
        Invalidate();
    }

    private void TextAt(Graphics g,string value,Rectangle r,TextFormatFlags extra=TextFormatFlags.Left)
    {
        if(r.Width<=2||r.Height<=2)return;
        TextRenderer.DrawText(g,value,Font,r,ForeColor,TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|
            TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding|extra);
    }
    private string T(string en,string zh){return chinese?zh:en;}

    private void Legend(Graphics g)
    {
        TextAt(g,T("Recorded overlay · one reading axis [","时序叠图 · 共用读数轴 [")+view.Unit+"]",
            new Rectangle(7,1,Math.Max(1,Width-15),21));
        int col=Math.Max(50,(Width-18)/2);
        for(int i=0;i<view.Series.Length;i++)
        {
            var series=view.Series[i];var trace=series.Trace;
            int x=8+(i%2)*col,y=25+(i/2)*22;
            using(var line=new Pen(colors[i],2){DashStyle=patterns[i]})g.DrawLine(line,x,y+9,x+23,y+9);
            string text=String.Format(CultureInfo.InvariantCulture,T("{0}. {1} · {2} valid / {3} missing",
                "{0}. {1} · 有效 {2} / 缺测 {3}"),i+1,series.Source.Name,trace.Valid,trace.Missing);
            TextAt(g,text,new Rectangle(x+26,y,Math.Max(1,col-32),20));
        }
    }

    private void Shape(Graphics g,ScienceMark marker,PointF xy,Pen stroke,Brush fill)
    {
        float x=xy.X,y=xy.Y;
        if(marker==ScienceMark.MixedGap)g.DrawRectangle(stroke,x-3,y-3,6,6);
        else if(marker==ScienceMark.Envelope)
            g.DrawPolygon(stroke,new[]{new PointF(x,y-4),new PointF(x+4,y),new PointF(x,y+4),new PointF(x-4,y)});
        else g.FillEllipse(fill,x-2.5f,y-2.5f,5,5);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);plot=Rectangle.Empty;
        if(view==null||Width<195)return;
        Graphics g=e.Graphics;
        Legend(g);
        int top=28+((view.Series.Length+1)/2)*22;
        int lanes=view.Series.Length*9;
        int height=Height-top-37-lanes;
        if(height<24)return;
        plot=new Rectangle(79,top,Width-94,height);
        using(var guide=new Pen(axis))g.DrawRectangle(guide,plot);
        if(!view.HasValues)
            TextAt(g,T("No valid readings in the selected channels.","所选通道无有效读数。"),plot,TextFormatFlags.HorizontalCenter);
        var save=g.Save();g.SetClip(Rectangle.Inflate(plot,4,3),CombineMode.Intersect);
        try
        {
            // Draw lines before markers. Each trace owns its own continuity.
            for(int i=0;i<view.Series.Length;i++)
                using(var line=new Pen(colors[i],1.6f){DashStyle=patterns[i]})
                    foreach(var s in view.Series[i].Trace.Segments)g.DrawLine(line,view.Project(s.A,plot),view.Project(s.B,plot));
            for(int i=0;i<view.Series.Length;i++)
                using(var stroke=new Pen(colors[i],1.4f))
                using(var fill=new SolidBrush(colors[i]))
                    foreach(var p in view.Series[i].Trace.Points)Shape(g,p.Mark,view.Project(p.Data,plot),stroke,fill);
            using(var ring=new Pen(ForeColor,1))
                foreach(int i in view.CoincidentCenters)
                {
                    var p=view.Project(view.Points[i].Marker.Data,plot);
                    g.DrawEllipse(ring,p.X-6,p.Y-6,12,12);
                }
            if(selected>=0&&selected<view.Points.Length)
                using(var focus=new Pen(ForeColor,1.7f))
                {
                    var p=view.Project(view.Points[selected].Marker.Data,plot);
                    g.DrawEllipse(focus,p.X-8,p.Y-8,16,16);
                }
        }
        finally{g.Restore(save);}
        for(int c=0;c<view.Series.Length;c++)
        {
            string channel=(c+1).ToString(CultureInfo.InvariantCulture);
            TextAt(g,channel,new Rectangle(plot.Left-25,plot.Bottom+1+c*9,19,10),TextFormatFlags.Right);
            using(var fill=new SolidBrush(colors[c]))
                foreach(int gap in view.Series[c].Trace.Gaps)g.FillRectangle(fill,view.Gap(gap,plot,c));
        }
        int ticksY=plot.Bottom+lanes+3;
        if(view.Left==view.Right)
            TextAt(g,SciencePlotPanel.ExactTime(view.Left,view.Source.Utc),new Rectangle(plot.Left,ticksY,plot.Width,15),TextFormatFlags.HorizontalCenter);
        else
        {
            int half=plot.Width/2;
            TextAt(g,SciencePlotPanel.ExactTime(view.Left,view.Source.Utc),new Rectangle(plot.Left,ticksY,half,15));
            TextAt(g,SciencePlotPanel.ExactTime(view.Right,view.Source.Utc),new Rectangle(plot.Left+half,ticksY,plot.Width-half,15),TextFormatFlags.Right);
        }
        TextAt(g,view.Source.Utc?T("Time [UTC]","时间 [UTC]"):T("Time [s]","时间 [s]"),
            new Rectangle(plot.Left,ticksY+16,plot.Width,15),TextFormatFlags.HorizontalCenter);
        if(view.HasValues)
        {
            string lo=view.Minimum.ToString("G7",CultureInfo.InvariantCulture),hi=view.Maximum.ToString("G7",CultureInfo.InvariantCulture);
            if(lo==hi&&view.Minimum!=view.Maximum)
            {lo=view.Minimum.ToString("G17",CultureInfo.InvariantCulture);hi=view.Maximum.ToString("G17",CultureInfo.InvariantCulture);}
            if(view.Minimum==view.Maximum)
                TextAt(g,lo,new Rectangle(1,plot.Top+plot.Height/2-8,72,16),TextFormatFlags.Right);
            else
            {
                TextAt(g,hi,new Rectangle(1,plot.Top-7,72,16),TextFormatFlags.Right);
                TextAt(g,lo,new Rectangle(1,plot.Bottom-8,72,16),TextFormatFlags.Right);
            }
        }
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
