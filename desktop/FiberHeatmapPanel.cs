using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.Windows.Forms;

internal sealed class FiberHeatmapPanel:Control
{
    private FiberHeatGrid grid;
    private FiberHeatFrame frame;
    private int row=-1,observation=-1;
    private bool chinese;
    private Color axis=Color.SlateGray;
    internal event Action<int,int> Picked;
    internal FiberHeatGrid Grid {get{return grid;}}
    internal FiberHeatFrame Painted {get{return frame;}}
    internal Rectangle PaintedScale {get;private set;}

    internal FiberHeatmapPanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;BackColor=Color.White;ForeColor=Color.Black;
    }
    private string T(string english,string zh){return chinese?zh:english;}
    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;axis=palette.Outline;BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=T("Fiber heatmap. Left and Right select time. Up and Down select distance. Home and End jump to source corners.",
            "光纤热力图。左右键选择时间，上下键选择距离，Home 和 End 跳到数据角点。");
        Invalidate();
    }
    internal void Bind(FiberHeatGrid next,int r,int t)
    {
        if(next==grid&&r==row&&observation==t)return;
        if(next!=grid){frame=null;PaintedScale=Rectangle.Empty;}
        grid=next;row=r;observation=t;Invalidate();
    }
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);frame=null;Invalidate();}
    protected override void OnGotFocus(EventArgs e){base.OnGotFocus(e);Invalidate();}
    protected override void OnLostFocus(EventArgs e){base.OnLostFocus(e);Invalidate();}

    private void Pick(int r,int t)
    {
        if(grid==null||r<0||r>=grid.Distance.Samples.Count||t<0||t>=grid.Time.Samples.Count)return;
        var callback=Picked;if(callback!=null)callback(r,t);
    }
    protected override void OnMouseDown(MouseEventArgs e)
    {
        int r,t;
        if(e.Button==MouseButtons.Left&&frame!=null&&frame.TryPick(e.Location,out r,out t))
        {Focus();Pick(r,t);}
        base.OnMouseDown(e);
    }
    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Up:case Keys.Down:case Keys.Home:case Keys.End:return true;
            default:return base.IsInputKey(key);
        }
    }
    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(grid!=null&&e.Modifiers==Keys.None)
        {
            int r=Math.Max(row,0),t=Math.Max(observation,0);
            int lastRow=grid.Distance.Samples.Count-1,lastTime=grid.Time.Samples.Count-1;
            switch(e.KeyCode)
            {
                case Keys.Left:t=observation<0?0:Math.Max(0,t-1);break;
                case Keys.Right:t=observation<0?0:Math.Min(lastTime,t+1);break;
                case Keys.Up:r=row<0?0:Math.Min(lastRow,r+1);break;
                case Keys.Down:r=row<0?0:Math.Max(0,r-1);break;
                case Keys.Home:r=t=0;break;
                case Keys.End:r=lastRow;t=lastTime;break;
                default:base.OnKeyDown(e);return;
            }
            Pick(r,t);e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    private void Label(Graphics g,string word,Rectangle box,TextFormatFlags pos=TextFormatFlags.Left)
    {
        if(box.Width<2||box.Height<2)return;
        TextRenderer.DrawText(g,word,Font,box,ForeColor,TextFormatFlags.NoPrefix|TextFormatFlags.SingleLine|
            TextFormatFlags.EndEllipsis|TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding|pos);
    }
    private static string Number(double d){return d.ToString("G8",CultureInfo.InvariantCulture);}
    private static string Time(double d){return SciencePlotPanel.ExactTime(d,true);}

    private void DrawAxes(Graphics g,Pen pen,FiberHeatFrame f)
    {
        var b=f.Box;
        Label(g,T("Distance [m]","距离［m］"),new Rectangle(6,2,92,20));
        Label(g,T("Observation time [UTC]","测次时刻［UTC］"),
            new Rectangle(b.Left,b.Bottom+29,b.Width,22),TextFormatFlags.HorizontalCenter);
        var distance=grid.Distance;
        for(int j=0;j<(distance.Singleton?1:2);j++)
        {
            int i=j==0?0:distance.Samples.Count-1,y=f.DistanceTick(i);
            g.DrawLine(pen,b.Left-4,y,b.Left,y);
            Label(g,Number(distance.Samples[i]),new Rectangle(4,y-9,b.Left-11,18),TextFormatFlags.Right);
        }
        var time=grid.Time;
        if(time.Singleton)
        {
            int x=f.TimeTick(0);g.DrawLine(pen,x,b.Bottom,x,b.Bottom+4);
            Label(g,Time(time.Samples[0]),new Rectangle(b.Left,b.Bottom+7,b.Width,20),TextFormatFlags.HorizontalCenter);
        }
        else
        {
            int end=time.Samples.Count-1,half=b.Width/2;
            g.DrawLine(pen,b.Left,b.Bottom,b.Left,b.Bottom+4);
            g.DrawLine(pen,b.Right,b.Bottom,b.Right,b.Bottom+4);
            Label(g,Time(time.Samples[0]),new Rectangle(b.Left,b.Bottom+7,half,20));
            Label(g,Time(time.Samples[end]),new Rectangle(b.Left+half,b.Bottom+7,b.Width-half,20),TextFormatFlags.Right);
        }
    }

    private void DrawScale(Graphics g,FiberHeatFrame f,Pen pen)
    {
        int x=f.Box.Right+14,w=Width-x-4;
        Label(g,T("Observed value","原始实测值"),new Rectangle(x,2,w,20));
        Label(g,"["+grid.Unit+"]",new Rectangle(x,20,w,17));
        if(!grid.Low.HasValue)
        {
            Label(g,T("No observed values","无原始实测值"),new Rectangle(x,41,w,f.Box.Height));
            return;
        }
        var b=new Rectangle(x,f.Box.Top,18,f.Box.Height);
        PaintedScale=b;
        if(grid.Low.Value==grid.High.Value)
        {
            using(var brush=new SolidBrush(FiberHeatGrid.Ramp(.5)))g.FillRectangle(brush,b);
            Label(g,Number(grid.Low.Value),new Rectangle(b.Right+5,b.Top+b.Height/2-9,w-b.Width-5,18));
        }
        else
        {
            for(int y=0;y<b.Height;y++)
            {
                double fval=1-y/(double)Math.Max(1,b.Height-1);
                using(var brush=new SolidBrush(FiberHeatGrid.Ramp(fval)))g.FillRectangle(brush,b.X,b.Y+y,b.Width,1);
            }
            Label(g,Number(grid.High.Value),new Rectangle(b.Right+5,b.Top-2,w-b.Width-5,18));
            Label(g,Number(grid.Low.Value),new Rectangle(b.Right+5,b.Bottom-18,w-b.Width-5,18));
        }
        g.DrawRectangle(pen,b);
    }

    private void DrawLegend(Graphics g,int y,Brush missing,Brush suspect,Brush estimate)
    {
        if(y+17>Height)return;
        int left=9,span=(Width-14)/3;
        var words=new[]{T("Missing","原始缺测"),T("Raw outside threshold","超阈值原值"),T("Explicit estimate","显式线性估计")};
        var swatches=new[]{missing,suspect,estimate};
        for(int i=0;i<3;i++)
        {
            g.FillRectangle(swatches[i],left+i*span,y,18,14);
            Label(g,words[i],new Rectangle(left+i*span+22,y-2,span-25,19));
        }
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);frame=null;PaintedScale=Rectangle.Empty;
        var g=e.Graphics;
        if(grid==null||Width<340||Height<180)
        {
            string text=grid==null?T("An eligible frozen fiber grid is required.","需要已冻结且符合条件的光纤网格。"):
                T("Enlarge the pane for a heatmap. The exact cell selectors still work.","请扩大热力图窗格；仍可用列表查询确切单元。");
            Label(g,text,ClientRectangle,TextFormatFlags.HorizontalCenter);return;
        }
        var b=new Rectangle(82,40,Width-221,Height-113);
        var f=new FiberHeatFrame(grid,b);frame=f;
        using(var missing=new HatchBrush(HatchStyle.ForwardDiagonal,Color.FromArgb(76,84,98),Color.FromArgb(222,227,234)))
        using(var suspect=new HatchBrush(HatchStyle.DiagonalCross,Color.FromArgb(111,52,13),Color.FromArgb(248,207,147)))
        using(var estimate=new HatchBrush(HatchStyle.BackwardDiagonal,Color.FromArgb(80,53,134),Color.FromArgb(218,202,248)))
        using(var observationBrush=new SolidBrush(Color.Black))
        using(var pen=new Pen(axis))
        {
            for(int i=0;i<grid.Distance.Samples.Count;i++)
            for(int j=0;j<grid.Time.Samples.Count;j++)
            {
                var rect=f.Cell(i,j);
                if(rect.Width<=0||rect.Height<=0)continue;
                var cell=grid.Cell(i,j);
                switch(cell.Kind)
                {
                    case LegacyCellKind.Observed:
                        observationBrush.Color=grid.ValueColor(cell.Original.Value);g.FillRectangle(observationBrush,rect);break;
                    case LegacyCellKind.Suspect:g.FillRectangle(suspect,rect);break;
                    case LegacyCellKind.Linear:g.FillRectangle(estimate,rect);break;
                    case LegacyCellKind.Missing:g.FillRectangle(missing,rect);break;
                }
            }
            g.DrawRectangle(pen,b.Left-1,b.Top-1,b.Width+1,b.Height+1);
            DrawAxes(g,pen,f);DrawScale(g,f,pen);DrawLegend(g,b.Bottom+52,missing,suspect,estimate);
            if(row>=0&&observation>=0)
            {
                var selected=f.Cell(row,observation);
                if(selected.Width>0&&selected.Height>0)
                {
                    using(var light=new Pen(Color.White,2f))
                    using(var dark=new Pen(Color.Black){DashStyle=DashStyle.Dash})
                    {
                        var drawn=new Rectangle(selected.X,selected.Y,selected.Width-1,selected.Height-1);
                        var old=g.Save();g.SetClip(b,CombineMode.Intersect);
                        try{g.DrawRectangle(light,drawn);g.DrawRectangle(dark,drawn);}
                        finally{g.Restore(old);}
                    }
                }
            }
        }
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}

