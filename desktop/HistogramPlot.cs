using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows.Forms;

internal sealed class HistogramSpec
{
    internal readonly string Delimiter,Unit,Low,High,Name,Witness;
    internal readonly bool Header;
    internal readonly int Width,Column,Bins;
    internal HistogramSpec(string delimiter,bool header,int column,string unit,string low,string high,int bins,MappedColumns layout)
    {
        if(layout==null||column<1||column>layout.Names.Length||String.IsNullOrWhiteSpace(unit)||
            String.IsNullOrWhiteSpace(low)||String.IsNullOrWhiteSpace(high)||bins<1||bins>256)
            throw new ArgumentException("Choose one physical column, a unit, two numeric bounds and 1..256 bins.");
        Delimiter=delimiter;Header=header;Column=column;Unit=unit;Low=low;High=high;Bins=bins;
        Width=layout.Names.Length;Name=layout.Names[column-1];Witness=layout.Witness;
    }
    internal string[] Arguments(string file)
    {
        return new[]{"science-histogram",file,Delimiter,Header?"header":"no-header",Column.ToString(CultureInfo.InvariantCulture),
            Unit,Low,High,Bins.ToString(CultureInfo.InvariantCulture),Witness};
    }
}

internal sealed class HistogramSnapshot
{
    internal readonly HistogramSpec Spec;
    internal readonly string Path;
    internal readonly int Rows,Missing,Below,Above,Inside,Maximum;
    internal readonly ReadOnlyCollection<double> Edges;
    internal readonly ReadOnlyCollection<int> Counts;

    internal HistogramSnapshot(string path,HistogramSpec spec,IDictionary<string,object> raw)
    {
        if(!Object.Equals(raw["schema"],"ruat-histogram/1")||!Object.Equals(raw["status"],"computed")||
            !Object.Equals(raw["sampled"],false)||!Object.Equals(raw["bounds_rule"],"left_closed_right_open_last_closed")||
            !Object.Equals(raw["delimiter"],spec.Delimiter)||!Object.Equals(raw["header"],spec.Header)||
            !Object.Equals(raw["width"],spec.Width)||!Object.Equals(raw["witness"],spec.Witness)||
            !Object.Equals(raw["column"],spec.Column)||!Object.Equals(raw["name"],spec.Name)||!Object.Equals(raw["unit"],spec.Unit))
            throw new InvalidDataException("Histogram response does not match the inspected source column and declared policy.");
        Path=path;Spec=spec;
        Rows=SciencePreview.Count(raw["rows"],1,100000);Missing=SciencePreview.Count(raw["missing"],0,Rows);
        Below=SciencePreview.Count(raw["below"],0,Rows);Above=SciencePreview.Count(raw["above"],0,Rows);
        Inside=SciencePreview.Count(raw["in_range"],0,Rows);
        var edges=JsonView.List(raw["edges"]);var counts=JsonView.List(raw["counts"]);
        if(edges.Count!=spec.Bins+1||counts.Count!=spec.Bins)
            throw new InvalidDataException("Histogram edge/bin shape differs from the declared count.");
        var e=new double[edges.Count];var c=new int[counts.Count];int sum=0;
        for(int i=0;i<e.Length;i++)
        {
            e[i]=SciencePreview.Value(edges[i]); // engine's exact finite binary64, not parsed again by the CLR
            if(i>0&&e[i]<=e[i-1])throw new InvalidDataException("Histogram edges are not strictly increasing.");
        }
        for(int i=0;i<c.Length;i++)
        {
            c[i]=SciencePreview.Count(counts[i],0,Rows);sum+=c[i];
        }
        if(sum!=Inside||sum+Below+Above+Missing!=Rows)
            throw new InvalidDataException("Histogram counts do not account for every source record.");
        Edges=Array.AsReadOnly(e);Counts=Array.AsReadOnly(c);Maximum=c.Max();
    }

    internal string Interval(int bin)
    {
        return "["+ScatterSnapshot.Exact(Edges[bin])+", "+ScatterSnapshot.Exact(Edges[bin+1])+
            (bin==Counts.Count-1?"]":")");
    }
}

// A reusable numeric frame: actual binary64 edges control X, and raw
// integer frequency controls Y. It is not a categorical bar layout.
internal sealed class HistogramFrame
{
    internal readonly HistogramSnapshot View;
    internal readonly Rectangle Box;
    internal HistogramFrame(HistogramSnapshot view,Rectangle box){View=view;Box=box;}

    internal float Edge(int i)
    {
        return (float)(Box.Left+Box.Width*SciencePlotPanel.Fraction(View.Edges[i],View.Edges[0],View.Edges[View.Edges.Count-1]));
    }
    internal RectangleF Bar(int bin)
    {
        float x=Edge(bin),width=Edge(bin+1)-x;
        float height=View.Maximum==0?0:(float)(Box.Height*(double)View.Counts[bin]/View.Maximum);
        return new RectangleF(x,Box.Bottom-height,width,height);
    }
    internal int Hit(float x)
    {
        if(x<Box.Left||x>Box.Right)return -1;
        for(int i=0;i<View.Counts.Count-1;i++)if(x<Edge(i+1))return i;
        return View.Counts.Count-1;
    }
}

internal sealed class HistogramPlotPanel:Control
{
    private HistogramSnapshot view;
    private HistogramFrame painted;
    private int selected=-1;
    private bool chinese;
    private Color ink=Color.FromArgb(29,95,159),axis=Color.SlateGray;
    internal event Action<int> Picked;
    internal HistogramSnapshot View {get{return view;}}
    internal HistogramFrame Painted {get{return painted;}}
    internal Color BarInk {get{return ink;}}
    internal HistogramPlotPanel()
    {Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;BackColor=Color.White;ForeColor=Color.Black;}
    private string T(string a,string b){return chinese?b:a;}

    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;ink=palette.Plot;axis=palette.Outline;BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=T("Histogram of raw counts. Left or right inspects an interval; Home and End choose the first or last bin.",
            "原始计数直方图。左右键查看分箱，Home 和 End 跳到首尾箱。");
        Invalidate();
    }
    internal void Bind(HistogramSnapshot next,int bin)
    {
        if(next==view&&bin==selected)return;
        if(next!=view)painted=null;
        view=next;selected=bin;Invalidate();
    }
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);painted=null;Invalidate();}
    private void Pick(int i)
    {
        if(view==null||i<0||i>=view.Counts.Count||i==selected)return;
        selected=i;var picked=Picked;if(picked!=null)picked(i);Invalidate();
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&painted!=null&&e.Y>=painted.Box.Top&&e.Y<=painted.Box.Bottom)
        {Focus();Pick(painted.Hit(e.X));}
        base.OnMouseDown(e);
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
        if(e.Modifiers==Keys.None&&view!=null)
        {
            switch(e.KeyCode)
            {
                case Keys.Left:Pick(Math.Max(0,selected-1));break;
                case Keys.Right:Pick(Math.Min(view.Counts.Count-1,selected+1));break;
                case Keys.Home:Pick(0);break;
                case Keys.End:Pick(view.Counts.Count-1);break;
                default:base.OnKeyDown(e);return;
            }
            e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    private void Label(Graphics g,string text,Rectangle r,TextFormatFlags alignment=TextFormatFlags.Left)
    {
        if(r.Width<2||r.Height<2)return;
        TextRenderer.DrawText(g,text,Font,r,ForeColor,TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|
            TextFormatFlags.NoPadding|TextFormatFlags.VerticalCenter|alignment);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);painted=null;var g=e.Graphics;
        if(view==null||Width<245||Height<126)
        {
            string note=view==null?T("Choose one numeric source column and an explicit histogram interval.","选择一列数值和明确的直方图区间。"):
                T("Enlarge the results pane to draw the histogram.","请扩大结果区以绘制直方图。");
            Label(g,note,ClientRectangle,TextFormatFlags.HorizontalCenter);
            return;
        }
        var rect=new Rectangle(82,32,Width-114,Height-83);
        var frame=new HistogramFrame(view,rect);
        painted=frame;
        Label(g,T("Count [records]","计数［记录条数］"),new Rectangle(7,4,Width-14,22));
        Label(g,view.Spec.Name+" ["+view.Spec.Unit+"]",new Rectangle(rect.Left,rect.Bottom+24,rect.Width,22),TextFormatFlags.HorizontalCenter);
        Label(g,ScatterSnapshot.Exact(view.Edges[0]),new Rectangle(rect.Left,rect.Bottom+5,rect.Width/2,18));
        Label(g,ScatterSnapshot.Exact(view.Edges[view.Counts.Count]),new Rectangle(rect.Left+rect.Width/2,rect.Bottom+5,
            rect.Width-rect.Width/2,18),TextFormatFlags.Right);
        Label(g,"0",new Rectangle(5,rect.Bottom-9,rect.Left-12,18),TextFormatFlags.Right);
        if(view.Maximum!=0)
            Label(g,view.Maximum.ToString(CultureInfo.InvariantCulture),new Rectangle(5,rect.Top-9,rect.Left-12,18),TextFormatFlags.Right);
        using(var pen=new Pen(axis))
        using(var fill=new SolidBrush(ink))
        {
            g.DrawRectangle(pen,rect);
            for(int i=0;i<view.Counts.Count;i++)
            {
                if(view.Counts[i]==0)continue;
                var bar=frame.Bar(i);
                if(bar.Width<=0||bar.Height<=0)continue;
                g.FillRectangle(fill,bar);
                if(bar.Width>=4&&bar.Height>=2)g.DrawRectangle(pen,bar.X,bar.Y,bar.Width,bar.Height);
            }
        }
        if(view.Inside==0)
            Label(g,T("No readings inside the declared interval.","声明区间内没有读数。"),rect,TextFormatFlags.HorizontalCenter);
        if(selected>=0&&selected<view.Counts.Count)
        {
            var bar=frame.Bar(selected);
            using(var pen=new Pen(ForeColor,1.3f){DashStyle=System.Drawing.Drawing2D.DashStyle.Dash})
            {
                if(bar.Width>=1)g.DrawRectangle(pen,bar.Left,rect.Top,bar.Width,rect.Height);
                else g.DrawLine(pen,bar.Left,rect.Top,bar.Left,rect.Bottom); // selection indication, not a bar
            }
        }
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
