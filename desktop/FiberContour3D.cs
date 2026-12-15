using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Windows.Forms;

internal struct FiberContour3DLine
{
    internal readonly FiberScreenPoint First,Last;
    internal FiberContour3DLine(FiberScreenPoint first,FiberScreenPoint last){First=first;Last=last;}
}

// The committed Rust A-D segments are the geometry. This orthographic slice
// is not a mesh or a projection onto the old B-C surface.
internal sealed class FiberContour3DFrame
{
    internal readonly FiberContourSnapshot View;
    internal readonly Rectangle Plot;
    internal readonly FiberCameraTransform Camera;
    internal readonly double? Height;
    internal readonly FiberContour3DLine[] Lines;

    internal FiberContour3DFrame(FiberContourSnapshot view,Rectangle plot,FiberSurfaceCamera camera)
    {
        View=view;Plot=plot;Camera=new FiberCameraTransform(plot,camera);
        Lines=new FiberContour3DLine[view.Segments.Count];
        if(Lines.Length==0)return;
        Height=FiberSurfaceScene.Normalize(view.Level,view.Grid.Low.Value,view.Grid.High.Value);
        if(!(Height.Value>=-1&&Height.Value<=1))
            throw new InvalidDataException("Contour level is outside the observed range.");
        for(int i=0;i<Lines.Length;i++)
        {
            var seg=view.Segments[i];
            Lines[i]=new FiberContour3DLine(Project(seg.First),Project(seg.Last));
        }
    }

    internal FiberScreenPoint Project(FiberContourPoint p)
    {return Camera.Project(2*p.X-1,2*p.Y-1,Height.Value);}

    internal int Pick(Point p)
    {
        if(!Plot.Contains(p))return -1;
        int best=-1;
        double nearest=36,depth=Double.NegativeInfinity;
        for(int i=0;i<Lines.Length;i++)
        {
            var l=Lines[i];var a=l.First.Pixel;var b=l.Last.Pixel;
            double dx=(double)b.X-a.X,dy=(double)b.Y-a.Y,len=dx*dx+dy*dy;
            if(len<=0)continue; // A subpixel segment remains available by its index.
            double q=Math.Max(0,Math.Min(1,((p.X-a.X)*dx+(p.Y-a.Y)*dy)/len));
            double x=a.X+q*dx,y=a.Y+q*dy;
            if(x<Plot.Left||x>Plot.Right||y<Plot.Top||y>Plot.Bottom)continue;
            double sx=p.X-x,sy=p.Y-y,d=sx*sx+sy*sy;
            double at=l.First.Depth+q*(l.Last.Depth-l.First.Depth);
            if(d<nearest||best>=0&&d==nearest&&at>depth)
            {best=i;nearest=d;depth=at;}
        }
        return best;
    }
}

internal sealed class FiberContour3DPanel:Control
{
    private readonly FiberContourSnapshot view;
    private readonly WorkbenchPalette palette;
    private readonly bool chinese;
    private readonly FiberSurfaceCamera camera=new FiberSurfaceCamera();
    private Point press,last;
    private bool dragging,moved;
    private int selected=-1;
    internal FiberContour3DFrame Frame {get;private set;}
    internal int Selected {get{return selected;}}
    internal Color TraceInk {get{return palette.Plot;}}
    internal event Action<int> Picked;

    internal FiberContour3DPanel(FiberContourSnapshot view,WorkbenchPalette palette,bool chinese)
    {
        this.view=view;this.palette=palette;this.chinese=chinese;
        Name="fiber-contour-3d";Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=T("Single 3D contour level. Drag or use arrows to rotate; plus and minus zoom; Home resets.",
            "单层三维等高线。拖动或方向键旋转，加减号缩放，Home 复位。");
    }

    private string T(string en,string zh){return chinese?zh:en;}
    private void Changed(){Frame=null;Invalidate();}
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);Changed();}

    private void SelectLine(int index)
    {
        if(index<0||index>=view.Segments.Count)return;
        selected=index;
        var notify=Picked;if(notify!=null)notify(index);
        Invalidate();
    }

    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Up:case Keys.Down:case Keys.Home:case Keys.Add:case Keys.Subtract:
            case Keys.Oemplus:case Keys.OemMinus:case Keys.PageUp:case Keys.PageDown:return true;
            default:return base.IsInputKey(key);
        }
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(e.Modifiers!=Keys.None&&e.Modifiers!=Keys.Shift){base.OnKeyDown(e);return;}
        switch(e.KeyCode)
        {
            case Keys.Left:camera.Turn(-.12,0);break;
            case Keys.Right:camera.Turn(.12,0);break;
            case Keys.Up:camera.Turn(0,.10);break;
            case Keys.Down:camera.Turn(0,-.10);break;
            case Keys.Add:case Keys.Oemplus:camera.Magnify(1.14);break;
            case Keys.Subtract:case Keys.OemMinus:camera.Magnify(1/1.14);break;
            case Keys.Home:camera.Reset();break;
            case Keys.PageUp:
                SelectLine(Math.Max(0,selected-1));e.Handled=e.SuppressKeyPress=true;return;
            case Keys.PageDown:
                SelectLine(Math.Min(view.Segments.Count-1,selected+1));e.Handled=e.SuppressKeyPress=true;return;
            default:base.OnKeyDown(e);return;
        }
        e.Handled=e.SuppressKeyPress=true;Changed();
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {camera.Magnify(Math.Pow(1.14,e.Delta/120.0));Changed();base.OnMouseWheel(e);}

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&Frame!=null&&Frame.Plot.Contains(e.Location))
        {Focus();press=last=e.Location;dragging=true;moved=false;Capture=true;}
        base.OnMouseDown(e);
    }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(dragging&&(moved||Math.Abs(e.X-press.X)>3||Math.Abs(e.Y-press.Y)>3))
        {
            moved=true;camera.Turn((e.X-last.X)*.012,(last.Y-e.Y)*.012);last=e.Location;Changed();
        }
        base.OnMouseMove(e);
    }
    protected override void OnMouseCaptureChanged(EventArgs e)
    {if(!Capture)dragging=false;base.OnMouseCaptureChanged(e);}
    protected override void OnMouseUp(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left&&dragging)
        {
            bool click=!moved;dragging=false;Capture=false;
            if(click&&Frame!=null)SelectLine(Frame.Pick(e.Location));
        }
        base.OnMouseUp(e);
    }

    private void LabelAt(Graphics g,Rectangle plot,PointF point,string label)
    {
        if(!plot.Contains((int)point.X,(int)point.Y))return;
        TextRenderer.DrawText(g,label,Font,new Point((int)point.X+3,(int)point.Y+2),ForeColor,
            TextFormatFlags.NoPrefix|TextFormatFlags.SingleLine|TextFormatFlags.NoPadding);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        if(Width<170||Height<110){Frame=null;return;}
        if(Frame==null)Frame=new FiberContour3DFrame(view,new Rectangle(6,5,Width-12,Height-11),camera);
        if(Frame.Lines.Length==0)
        {
            TextRenderer.DrawText(e.Graphics,T("No line at this level; flat regions have no unique contour.",
                "此等值没有线段；平坦区域没有唯一等值线。"),Font,ClientRectangle,ForeColor,
                TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter|TextFormatFlags.WordBreak|TextFormatFlags.NoPrefix);
            return;
        }
        var graphics=e.Graphics;var state=graphics.Save();
        try
        {
            graphics.SetClip(Frame.Plot,CombineMode.Intersect);graphics.SmoothingMode=SmoothingMode.AntiAlias;
            var t=Frame.Camera;
            var origin=t.Project(-1,-1,-1).Pixel;
            var time=t.Project(1,-1,-1).Pixel;
            var distance=t.Project(-1,1,-1).Pixel;
            var value=t.Project(-1,-1,1).Pixel;
            var height=t.Project(-1,-1,Frame.Height.Value).Pixel;
            using(var axis=new Pen(palette.Outline))
            using(var trace=new Pen(palette.Plot,2))
            using(var active=new Pen(palette.Text,3))
            {
                graphics.DrawLine(axis,origin,time);graphics.DrawLine(axis,origin,distance);graphics.DrawLine(axis,origin,value);
                graphics.DrawLine(axis,height.X-4,height.Y,height.X+4,height.Y);
                for(int i=0;i<Frame.Lines.Length;i++)
                {
                    var l=Frame.Lines[i];
                    if(l.First.Pixel!=l.Last.Pixel)graphics.DrawLine(trace,l.First.Pixel,l.Last.Pixel);
                }
                if(selected>=0)
                {
                    var l=Frame.Lines[selected];
                    if(l.First.Pixel!=l.Last.Pixel)graphics.DrawLine(active,l.First.Pixel,l.Last.Pixel);
                }
            }
            LabelAt(graphics,Frame.Plot,time,T("Time +","时间 +"));
            LabelAt(graphics,Frame.Plot,distance,T("Distance +","距离 +"));
            LabelAt(graphics,Frame.Plot,value,T("Reading +","读数 +"));
        }
        finally{graphics.Restore(state);}
        if(Focused)ControlPaint.DrawFocusRectangle(graphics,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}

internal sealed class FiberContour3DDialog:Form
{
    internal readonly FiberContourSnapshot Source;
    internal readonly FiberContour3DPanel Plot;
    internal readonly TextBox Info=new TextBox(),Readout=new TextBox();

    internal FiberContour3DDialog(FiberContourSnapshot source,WorkbenchPalette palette,bool chinese,Func<int,string> read)
    {
        Source=source;
        Text=chinese?"三维等高线：单层查看":"3D contour: single level";
        ClientSize=new Size(780,620);MinimumSize=new Size(590,470);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        BackColor=palette.Shell;ForeColor=palette.Text;
        var close=new Button{Text=chinese?"关闭":"Close",DialogResult=DialogResult.Cancel,Width=90};
        var bar=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=39,FlowDirection=FlowDirection.RightToLeft,Padding=new Padding(3)};
        bar.Controls.Add(close);CancelButton=close;
        string instructions=chinese?"拖动或方向键旋转，加减号缩放，Home 复位。点击线段或用 Page Up / Page Down 逐条查看。":
            "Drag or use arrows to rotate. +/- zoom, Home resets. Click a segment or browse with Page Up / Page Down.";
        Readout.Name="contour-3d-readout";Readout.AccessibleName=chinese?"线段来源和四角实测值":"Segment provenance and four measured corners";
        Info.Name="contour-3d-info";Info.AccessibleName=chinese?"等值高度、坐标单位和掩膜":"Level height, axis units, and mask";
        foreach(var box in new[]{Info,Readout})
        {box.ReadOnly=true;box.Multiline=true;box.ScrollBars=ScrollBars.Vertical;box.BackColor=palette.Surface;box.ForeColor=palette.Text;}
        Info.Dock=DockStyle.Top;Info.Height=98;Readout.Dock=DockStyle.Bottom;Readout.Height=68;
        var g=source.Grid;var x=g.Time.Samples;var y=g.Distance.Samples;
        Info.Text=String.Format(CultureInfo.InvariantCulture,chinese?
            "单层插值等高线（固定 A–D 对角）：高度 {0:G17} {1} · {2} 段 · 屏蔽 {3} 格。无曲面、无外推。\r\n高度轴只用正常实测值：{9}。\r\n时间 0–{4:G17} s；UTC 起点 {5}。\r\n距离 {6:G17}–{7:G17} m。源文件：{8}。":
            "Single interpolated level (fixed A–D diagonal): height {0:G17} {1} · {2} segments · {3} masked quads. No surface or extrapolation.\r\nHeight axis, observed values only: {9}.\r\nTime 0–{4:G17} s; UTC origin {5}.\r\nDistance {6:G17}–{7:G17} m. Source: {8}.",
            source.Level,g.Unit,source.Segments.Count,source.Masked,x[x.Count-1]-x[0],SciencePlotPanel.ExactTime(x[0],true),
            y[0],y[y.Count-1],Path.GetFileName(g.Source.Path),g.Low.HasValue?
                String.Format(CultureInfo.InvariantCulture,"{0:G17}–{1:G17} {2}",g.Low.Value,g.High.Value,g.Unit):
                chinese?"无正常实测":"no observed values");
        Readout.Text=instructions;
        Plot=new FiberContour3DPanel(source,palette,chinese);
        Plot.Picked+=i=>Readout.Text=read(i);
        Controls.Add(Plot);Controls.Add(Readout);Controls.Add(Info);Controls.Add(bar);
        Shown+=(s,e)=>Plot.Focus();
    }
}
