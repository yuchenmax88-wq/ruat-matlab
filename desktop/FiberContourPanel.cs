using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.Windows.Forms;

internal sealed class FiberContourFrame
{
    internal readonly FiberContourSnapshot View;
    internal readonly Rectangle Box;
    internal FiberContourFrame(FiberContourSnapshot view,Rectangle box){View=view;Box=box;}
    private PointF Pixel(double x,double y){return new PointF((float)(Box.Left+Box.Width*x),(float)(Box.Bottom-Box.Height*y));}
    internal PointF Pixel(FiberContourPoint point){return Pixel(point.X,point.Y);}
    internal RectangleF Quad(int r,int c)
    {
        var g=View.Grid;
        var lo=Pixel(g.Time.Centers[c],g.Distance.Centers[r+1]);
        var hi=Pixel(g.Time.Centers[c+1],g.Distance.Centers[r]);
        return RectangleF.FromLTRB(lo.X,lo.Y,hi.X,hi.Y);
    }
    internal int Pick(Point p)
    {
        if(p.X<Box.Left||p.X>Box.Right||p.Y<Box.Top||p.Y>Box.Bottom)return -1;
        int best=-1;
        double closest=36;
        for(int i=0;i<View.Segments.Count;i++)
        {
            var s=View.Segments[i];var a=Pixel(s.First);var b=Pixel(s.Last);
            double dx=(double)b.X-a.X,dy=(double)b.Y-a.Y,len=dx*dx+dy*dy;
            if(len==0)continue;
            double q=Math.Max(0,Math.Min(1,((p.X-a.X)*dx+(p.Y-a.Y)*dy)/len));
            double x=p.X-a.X-q*dx,y=p.Y-a.Y-q*dy,dist=x*x+y*y;
            if(dist<closest){best=i;closest=dist;}
        }
        return best;
    }
}

internal sealed class FiberContourPanel:Control
{
    private FiberContourSnapshot view;
    private FiberContourFrame painted;
    private int selected=-1;
    private bool chinese;
    private Color traces=Color.FromArgb(19,87,152),outline=Color.SlateGray,selectedInk=Color.MidnightBlue;
    internal event Action<int> Picked;
    internal FiberContourSnapshot View {get{return view;}}
    internal FiberContourFrame Painted {get{return painted;}}
    internal Color TraceInk {get{return traces;}}

    internal FiberContourPanel()
    {Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;BackColor=Color.White;ForeColor=Color.Black;}
    private string T(string en,string zh){return chinese?zh:en;}

    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;traces=palette.Plot;outline=palette.Outline;selectedInk=palette.Text;
        BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=T("Interpolated fiber contour. Click near a line, or use Left, Right, Home, End to select a segment.",
            "插值光纤等高线。点击线条附近，或用左右键、Home 和 End 选择线段。");
        Invalidate();
    }
    internal void Bind(FiberContourSnapshot v,int index)
    {
        if(view==v&&selected==index)return;
        if(view!=v)painted=null;
        view=v;selected=index;Invalidate();
    }
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);painted=null;Invalidate();}
    protected override void OnGotFocus(EventArgs e){base.OnGotFocus(e);Invalidate();}
    protected override void OnLostFocus(EventArgs e){base.OnLostFocus(e);Invalidate();}
    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&painted!=null)
        {
            int index=painted.Pick(e.Location);
            if(index>=0){Focus();var callback=Picked;if(callback!=null)callback(index);}
        }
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
        if(e.Modifiers==Keys.None&&view!=null&&view.Segments.Count>0)
        {
            int last=view.Segments.Count-1;
            int at=selected;
            switch(e.KeyCode)
            {
                case Keys.Left:at=Math.Max(0,selected-1);break;
                case Keys.Right:at=Math.Min(last,selected+1);break;
                case Keys.Home:at=0;break;
                case Keys.End:at=last;break;
                default:base.OnKeyDown(e);return;
            }
            var callback=Picked;if(callback!=null)callback(at);
            e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }
    private void Label(Graphics g,string text,Rectangle rect,TextFormatFlags pos=TextFormatFlags.Left)
    {
        if(rect.Width<2||rect.Height<2)return;
        TextRenderer.DrawText(g,text,Font,rect,ForeColor,TextFormatFlags.SingleLine|TextFormatFlags.VerticalCenter|
            TextFormatFlags.EndEllipsis|TextFormatFlags.NoPadding|TextFormatFlags.NoPrefix|pos);
    }
    private static string Short(double n){return n.ToString("G8",CultureInfo.InvariantCulture);}
    private void Axes(Graphics g,Rectangle b)
    {
        var grid=view.Grid;
        Label(g,T("Distance [m]","距离［m］"),new Rectangle(4,2,90,21));
        Label(g,T("Single interpolated level: ","单等值插值：")+view.Level.ToString("G17",CultureInfo.InvariantCulture)+
            " "+grid.Unit,new Rectangle(b.Left,2,b.Width,21),TextFormatFlags.HorizontalCenter);
        Label(g,Short(grid.Distance.Samples[0]),new Rectangle(4,b.Bottom-9,b.Left-12,18),TextFormatFlags.Right);
        Label(g,Short(grid.Distance.Samples[view.NY-1]),new Rectangle(4,b.Top-9,b.Left-12,18),TextFormatFlags.Right);
        int half=b.Width/2;
        Label(g,SciencePlotPanel.ExactTime(grid.Time.Samples[0],true),new Rectangle(b.Left,b.Bottom+5,half,18));
        Label(g,SciencePlotPanel.ExactTime(grid.Time.Samples[view.NX-1],true),new Rectangle(b.Left+half,b.Bottom+5,b.Width-half,18),
            TextFormatFlags.Right);
        Label(g,T("UTC · hatched areas have non-observed corners","UTC · 阴影区域有非实测顶点"),
            new Rectangle(b.Left,b.Bottom+26,b.Width,20),TextFormatFlags.HorizontalCenter);
    }
    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);painted=null;var g=e.Graphics;
        if(view==null||Width<310||Height<134)
        {
            string msg=view==null?T("Enter a level for an existing frozen fiber grid.","请为已冻结的光纤网格输入一个等值。"):
                T("Enlarge the pane to draw the level. Use segment selection for exact provenance.","请扩大结果窗格以显示线条；可用线段编号查询确切来源。");
            Label(g,msg,ClientRectangle,TextFormatFlags.HorizontalCenter);return;
        }
        var b=new Rectangle(82,33,Width-113,Height-82);
        var f=new FiberContourFrame(view,b);painted=f;
        using(var pen=new Pen(outline))
        using(var normal=new Pen(traces,2f))
        using(var chosen=new Pen(selectedInk,3f))
        using(var mask=new HatchBrush(HatchStyle.ForwardDiagonal,outline,BackColor))
        {
            var saved=g.Save();
            try
            {
                g.SetClip(new Rectangle(b.Left,b.Top,b.Width+1,b.Height+1),CombineMode.Intersect);
                for(int r=0;r<view.NY-1;r++)
                for(int c=0;c<view.NX-1;c++)
                    if(!FiberContourSnapshot.QuadObserved(view.Grid,r,c))
                    {
                        var q=f.Quad(r,c);
                        if(q.Width>0&&q.Height>0)g.FillRectangle(mask,q);
                    }
                for(int i=0;i<view.Segments.Count;i++)
                {
                    var seg=view.Segments[i];
                    var a=f.Pixel(seg.First);var z=f.Pixel(seg.Last);
                    if(a!=z)g.DrawLine(i==selected?chosen:normal,a,z);
                }
            }
            finally{g.Restore(saved);}
            g.DrawRectangle(pen,b);Axes(g,b);
        }
        if(view.Segments.Count==0)
            Label(g,T("No line segments for this level on eligible quads.","此等值在可用四角格内没有线段。"),b,TextFormatFlags.HorizontalCenter);
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}

