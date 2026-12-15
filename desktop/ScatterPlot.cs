using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Windows.Forms;

internal sealed class ScatterPair
{
    internal readonly int Row;
    internal readonly double X,Y;
    internal ScatterPair(int row,double x,double y){Row=row;X=x;Y=y;}
}

internal sealed class ScatterSpec
{
    internal readonly string Delimiter,XUnit,YUnit,XName,YName;
    internal readonly bool Header;
    internal readonly int X,Y;
    internal readonly MappedColumns Layout;
    internal ScatterSpec(string delim,bool header,int x,int y,string xUnit,string yUnit,MappedColumns layout)
    {
        if(layout==null||x<1||y<1||x>layout.Names.Length||y>layout.Names.Length||x==y||
            String.IsNullOrWhiteSpace(xUnit)||String.IsNullOrWhiteSpace(yUnit))
            throw new ArgumentException("Choose distinct physical X and Y columns and declare both units.");
        Delimiter=delim;Header=header;X=x;Y=y;XUnit=xUnit;YUnit=yUnit;Layout=layout;
        XName=layout.Names[x-1];YName=layout.Names[y-1];
    }
    internal string[] Arguments(string file)
    {
        return new[]{"science-scatter",file,Delimiter,Header?"header":"no-header",
            X.ToString(CultureInfo.InvariantCulture),Y.ToString(CultureInfo.InvariantCulture),XUnit,YUnit,Layout.Witness};
    }
}

internal sealed class ScatterSnapshot
{
    internal readonly string Path;
    internal readonly ScatterSpec Spec;
    internal readonly ReadOnlyCollection<ScatterPair> Pairs;
    internal readonly ReadOnlyCollection<ReadOnlyCollection<int>> CoincidenceGroups;
    internal readonly int Rows,MissingX,MissingY,MissingBoth;
    internal readonly double XLow,XHigh,YLow,YHigh;

    internal ScatterSnapshot(string path,ScatterSpec spec,IDictionary<string,object> data)
    {
        if(!Object.Equals(data["schema"],"ruat-scatter/1")||!Object.Equals(data["status"],"computed")||
            !Object.Equals(data["sampled"],false)||!Object.Equals(data["header"],spec.Header)||
            !Object.Equals(data["witness"],spec.Layout.Witness)||!Object.Equals(data["delimiter"],spec.Delimiter)||
            !Object.Equals(data["width"],spec.Layout.Names.Length))
            throw new InvalidDataException("Unexpected XY result or changed inspected table layout.");
        Path=path;Spec=spec;
        Rows=SciencePreview.Count(data["rows"],1,100000);
        MissingX=SciencePreview.Count(data["missing_x_only"],0,Rows);
        MissingY=SciencePreview.Count(data["missing_y_only"],0,Rows);
        MissingBoth=SciencePreview.Count(data["missing_both"],0,Rows);
        int count=SciencePreview.Count(data["complete_pairs"],0,4096);
        if(count+MissingX+MissingY+MissingBoth!=Rows)
            throw new InvalidDataException("XY row counts do not reconcile.");
        var axes=JsonView.List(data["axes"]);
        if(axes.Count!=2||!Axis(axes[0],spec.X,spec.XName,spec.XUnit)||!Axis(axes[1],spec.Y,spec.YName,spec.YUnit))
            throw new InvalidDataException("XY axes disagree with the declared physical columns and units.");
        var points=JsonView.List(data["points"]);
        if(points.Count!=count)throw new InvalidDataException("XY pair count differs from the report.");
        var pairs=new ScatterPair[count];
        int first=spec.Header?2:1,prior=first-1;
        for(int i=0;i<count;i++)
        {
            var p=JsonView.List(points[i]);
            if(p.Count!=3)throw new InvalidDataException("Invalid XY physical pair.");
            int row=SciencePreview.Count(p[0],first,Rows+first-1);
            if(row<=prior)throw new InvalidDataException("XY pair identity is not in physical source order.");
            pairs[i]=new ScatterPair(row,SciencePreview.Value(p[1]),SciencePreview.Value(p[2]));prior=row;
        }
        Pairs=Array.AsReadOnly(pairs);
        CoincidenceGroups=Array.AsReadOnly(pairs.Select((p,i)=>new {p.X,p.Y,Index=i})
            .GroupBy(x=>new {x.X,x.Y}).Where(g=>g.Count()>1)
            .Select(g=>Array.AsReadOnly(g.Select(v=>v.Index).ToArray())).ToArray());
        if(count!=0)
        {
            XLow=Pairs.Min(p=>p.X);XHigh=Pairs.Max(p=>p.X);
            YLow=Pairs.Min(p=>p.Y);YHigh=Pairs.Max(p=>p.Y);
        }
    }

    private static bool Axis(object item,int column,string name,string unit)
    {
        var a=JsonView.Map(item);
        return Object.Equals(a["column"],column)&&Object.Equals(a["name"],name)&&Object.Equals(a["unit"],unit);
    }

    internal PointF Point(ScatterPair p,Rectangle where)
    {
        return new PointF((float)(where.Left+SciencePlotPanel.Fraction(p.X,XLow,XHigh)*where.Width),
            (float)(where.Bottom-SciencePlotPanel.Fraction(p.Y,YLow,YHigh)*where.Height));
    }

    internal int Coincident(ScatterPair p){return Pairs.Count(q=>q.X==p.X&&q.Y==p.Y);}
    internal static string Exact(double value)
    {
        return value==0&&BitConverter.DoubleToInt64Bits(value)<0?"-0":value.ToString("G17",CultureInfo.InvariantCulture);
    }
}

// One numeric projection and one marker geometry for screen, bitmap and
// standalone vector. Markers are observations; circles never add samples.
internal sealed class ScatterFrame
{
    internal readonly ScatterSnapshot View;
    internal readonly Rectangle Box;
    internal readonly int Selection;
    internal readonly float MarkerRadius,CoincidenceRadius,SelectionRadius,RingWidth;

    internal ScatterFrame(ScatterSnapshot view,Rectangle box,int selection,float radius)
    {
        View=view;Box=box;Selection=selection;
        MarkerRadius=radius;CoincidenceRadius=2.05f*radius;SelectionRadius=3.1f*radius;RingWidth=.54f*radius;
    }
    internal PointF At(int index){return View.Point(View.Pairs[index],Box);}
    internal static string Tick(double t,double lo,double hi)
    {
        return lo.ToString("G7",CultureInfo.InvariantCulture)==hi.ToString("G7",CultureInfo.InvariantCulture)?
            ScatterSnapshot.Exact(t):t.ToString("G7",CultureInfo.InvariantCulture);
    }
    internal void PaintMarks(Graphics g,Color marker,Color ring,CancellationToken stop)
    {
        int pad=(int)Math.Ceiling(SelectionRadius+RingWidth);
        var clip=g.Save();
        g.SetClip(Rectangle.Inflate(Box,pad,pad),CombineMode.Intersect);
        try
        {
            g.SmoothingMode=SmoothingMode.AntiAlias;
            using(var fill=new SolidBrush(marker))
            using(var stroke=new Pen(ring,RingWidth))
            {
                for(int i=0;i<View.Pairs.Count;i++)
                {
                    stop.ThrowIfCancellationRequested();
                    var p=At(i);float r=MarkerRadius;
                    g.FillEllipse(fill,p.X-r,p.Y-r,2*r,2*r);
                }
                foreach(var group in View.CoincidenceGroups)
                {
                    stop.ThrowIfCancellationRequested();
                    var p=At(group[0]);float r=CoincidenceRadius;
                    g.DrawEllipse(stroke,p.X-r,p.Y-r,2*r,2*r);
                }
                if(Selection>=0&&Selection<View.Pairs.Count)
                {
                    var p=At(Selection);float r=SelectionRadius;
                    g.DrawEllipse(stroke,p.X-r,p.Y-r,2*r,2*r);
                }
            }
        }
        finally{g.Restore(clip);}
    }
}

internal sealed class ScatterPlotPanel:Control
{
    private ScatterSnapshot view;
    private int selected=-1;
    private Rectangle plot;
    private bool chinese;
    private Color ink=Color.FromArgb(29,95,159),frame=Color.SlateGray;
    internal event Action<int> Picked;
    internal ScatterSnapshot View {get{return view;}}
    internal Rectangle PlotBounds {get{return plot;}}
    internal Color MarkerInk {get{return ink;}}

    internal ScatterPlotPanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;BackColor=Color.White;ForeColor=Color.Black;
    }
    private string T(string a,string b){return chinese?b:a;}

    internal void Present(WorkbenchPalette colors,bool zh)
    {
        chinese=zh;BackColor=colors.Surface;ForeColor=colors.Text;frame=colors.Outline;ink=colors.Plot;
        AccessibleName=T("XY scatter observations. Left and right inspect physical source rows. Home and End select bounds.",
            "XY 散点实测。左右键查看源行，Home 和 End 跳到首尾。");
        Invalidate();
    }

    internal void Bind(ScatterSnapshot next,int index)
    {
        if(next==view&&index==selected)return;
        if(next!=view)plot=Rectangle.Empty;
        view=next;selected=index;Invalidate();
    }

    protected override void OnSizeChanged(EventArgs e)
    {base.OnSizeChanged(e);plot=Rectangle.Empty;Invalidate();}

    private void SelectPoint(int index)
    {
        if(view==null||index<0||index>=view.Pairs.Count||selected==index)return;
        selected=index;var picked=Picked;if(picked!=null)picked(index);
        Invalidate();
    }

    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Home:case Keys.End:return true;
            default:return base.IsInputKey(key);
        }
    }
    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(e.Modifiers==Keys.None&&view!=null&&view.Pairs.Count>0)
        {
            switch(e.KeyCode)
            {
                case Keys.Home:SelectPoint(0);break;
                case Keys.End:SelectPoint(view.Pairs.Count-1);break;
                case Keys.Left:SelectPoint(Math.Max(0,selected-1));break;
                case Keys.Right:SelectPoint(Math.Min(view.Pairs.Count-1,selected+1));break;
                default:base.OnKeyDown(e);return;
            }
            e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&view!=null&&!plot.IsEmpty&&Rectangle.Inflate(plot,8,8).Contains(e.Location))
        {
            Focus();
            float best=100;
            var nearest=new List<int>();
            for(int i=0;i<view.Pairs.Count;i++)
            {
                var p=view.Point(view.Pairs[i],plot);
                float x=p.X-e.X,y=p.Y-e.Y,d=x*x+y*y;
                if(d<best){best=d;nearest.Clear();nearest.Add(i);}
                else if(nearest.Count>0&&d==best)nearest.Add(i);
            }
            if(nearest.Count>0)SelectPoint(nearest[(nearest.IndexOf(selected)+1)%nearest.Count]);
        }
        base.OnMouseDown(e);
    }

    private void Label(Graphics g,string text,Rectangle r,TextFormatFlags align=TextFormatFlags.Left)
    {
        if(r.Width<2||r.Height<2)return;
        TextRenderer.DrawText(g,text,Font,r,ForeColor,TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|
            TextFormatFlags.NoPadding|TextFormatFlags.VerticalCenter|align);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);plot=Rectangle.Empty;
        var g=e.Graphics;
        if(view==null)
        {
            Label(g,T("Choose a table and declare two numeric axes.","选择表格，声明两个数值坐标轴。"),
                ClientRectangle,TextFormatFlags.HorizontalCenter);
            return;
        }
        if(Width<285||Height<128)
        {
            Label(g,T("Enlarge the results pane to draw the XY frame.","请扩大结果区以绘制 XY 坐标轴。"),
                ClientRectangle,TextFormatFlags.HorizontalCenter);
            return;
        }
        plot=new Rectangle(158,34,Width-184,Height-85);
        Label(g,"Y: "+view.Spec.YName+" ["+view.Spec.YUnit+"]",new Rectangle(8,3,Width-16,24));
        Label(g,"X: "+view.Spec.XName+" ["+view.Spec.XUnit+"]",new Rectangle(plot.Left,plot.Bottom+26,plot.Width,23),TextFormatFlags.HorizontalCenter);
        using(var outline=new Pen(frame))g.DrawRectangle(outline,plot);
        if(view.Pairs.Count==0)
        {
            Label(g,T("No complete X/Y pairs. Blank coordinates were not drawn.","没有完整的 X/Y 配对。缺测坐标未绘制。"),
                plot,TextFormatFlags.HorizontalCenter);
            return;
        }
        if(view.XLow==view.XHigh)
            Label(g,ScatterFrame.Tick(view.XLow,view.XLow,view.XHigh),new Rectangle(plot.Left,plot.Bottom+5,plot.Width,18),TextFormatFlags.HorizontalCenter);
        else
        {
            Label(g,ScatterFrame.Tick(view.XLow,view.XLow,view.XHigh),new Rectangle(plot.Left,plot.Bottom+5,plot.Width/2,18));
            Label(g,ScatterFrame.Tick(view.XHigh,view.XLow,view.XHigh),new Rectangle(plot.Left+plot.Width/2,plot.Bottom+5,plot.Width/2,18),TextFormatFlags.Right);
        }
        if(view.YLow==view.YHigh)
            Label(g,ScatterFrame.Tick(view.YLow,view.YLow,view.YHigh),new Rectangle(4,plot.Top+plot.Height/2-9,plot.Left-12,18),TextFormatFlags.Right);
        else
        {
            Label(g,ScatterFrame.Tick(view.YHigh,view.YLow,view.YHigh),new Rectangle(4,plot.Top-8,plot.Left-12,18),TextFormatFlags.Right);
            Label(g,ScatterFrame.Tick(view.YLow,view.YLow,view.YHigh),new Rectangle(4,plot.Bottom-8,plot.Left-12,18),TextFormatFlags.Right);
        }
        new ScatterFrame(view,plot,selected,3.2f).PaintMarks(g,ink,ForeColor,CancellationToken.None);
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
