using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Windows.Forms;

// A polar view of the original recorded pairs, not a new analysis result.
// The scatter engine validates units but leaves the input numbers unchanged.
internal sealed class PolarScatter
{
    private const double MaxTurns=1000000;
    internal readonly ScatterSnapshot Source;
    internal readonly bool Degrees;
    internal readonly double Radius;
    private readonly double[] dx,dy;

    internal static string Issue(ScatterSnapshot view,bool chinese)
    {
        if(view.Spec.XUnit!="deg"&&view.Spec.XUnit!="rad")
            return chinese?"角度必须明确声明为 deg 或 rad。请将角度映射到 X、半径映射到 Y。":
                "Declare the angle unit as deg or rad. Map angle to X and radius to Y.";
        double limit=MaxTurns*Period(view.Spec.XUnit=="deg");
        foreach(var p in view.Pairs)
        {
            string row=p.Row.ToString(CultureInfo.InvariantCulture);
            if(p.Y<0)
                return chinese?"源文件第 "+row+" 行的半径为负；极坐标未绘制。":
                    "Negative radius at source row "+row+"; the polar plot was not drawn.";
            if(Math.Abs(p.X)>limit)
                return chinese?"源文件第 "+row+" 行的角度超过 ±100 万周；极坐标未绘制。":
                    "Angle at source row "+row+" exceeds ±1,000,000 turns; the polar plot was not drawn.";
        }
        return null;
    }

    private static double Period(bool degrees){return degrees?360:2*Math.PI;}

    internal PolarScatter(ScatterSnapshot view)
    {
        string issue=Issue(view,false);
        if(issue!=null)throw new ArgumentException(issue,"view");
        Source=view;Degrees=view.Spec.XUnit=="deg";
        var points=view.Pairs;
        Radius=points.Count==0?0:points.Max(p=>p.Y);
        dx=new double[points.Count];dy=new double[points.Count];
        for(int i=0;i<points.Count;i++)
        {
            var p=points[i];double x,y;
            Direction(p.X,Degrees,out x,out y);
            // Normalize first: even a maximum f64 radius never overflows pixels.
            double fraction=Radius==0?0:p.Y/Radius;
            dx[i]=x*fraction;dy[i]=y*fraction;
        }
    }

    internal static void Direction(double angle,bool degrees,out double x,out double y)
    {
        // Limit the radian argument so reduction by binary64 2π remains
        // suitably precise. Use exact cardinal placements where possible.
        double period=Period(degrees),half=period/2,quarter=period/4;
        if(Double.IsNaN(angle)||Math.Abs(angle)>MaxTurns*period)
            throw new ArgumentOutOfRangeException("angle");
        double a=angle%period;
        if(a>half)a-=period;
        else if(a< -half)a+=period;
        if(a==0){x=1;y=0;return;}
        if(a==quarter){x=0;y=1;return;}
        if(a== -quarter){x=0;y=-1;return;}
        if(Math.Abs(a)==half){x=-1;y=0;return;}
        double radians=degrees?a*(Math.PI/180):a;
        x=Math.Cos(radians);y=Math.Sin(radians);
    }

    internal PointF At(int i,PointF center,float pixels)
    {
        return new PointF((float)(center.X+pixels*dx[i]),(float)(center.Y-pixels*dy[i]));
    }
}

internal sealed class PolarScatterPanel:Control
{
    private readonly PolarScatter model;
    private readonly bool chinese;
    private readonly WorkbenchPalette palette;
    private int selected=-1;
    private const float HitRadius=9;
    internal event Action<int,int> Picked;
    internal PointF Center {get;private set;}
    internal float PlotRadius {get;private set;}
    internal Color MarkerInk {get{return palette.Plot;}}

    internal PolarScatterPanel(PolarScatter model,WorkbenchPalette palette,bool chinese)
    {
        this.model=model;this.palette=palette;this.chinese=chinese;
        Name="polar-plot";Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        BackColor=palette.Surface;ForeColor=palette.Text;
        AccessibleName=chinese?"极坐标实测图。左右键查看源行。":"Polar observations. Left and Right inspect physical source rows.";
    }

    protected override void OnSizeChanged(EventArgs e)
    {base.OnSizeChanged(e);PlotRadius=0;Invalidate();}

    private void SelectAt(int i,int nearby)
    {
        selected=i;
        var pick=Picked;if(pick!=null)pick(i,nearby);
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
        int count=model.Source.Pairs.Count,index;
        if(e.Modifiers!=Keys.None||count==0){base.OnKeyDown(e);return;}
        switch(e.KeyCode)
        {
            case Keys.Left:index=selected<0?count-1:Math.Max(0,selected-1);break;
            case Keys.Right:index=Math.Min(count-1,selected+1);break;
            case Keys.Home:index=0;break;
            case Keys.End:index=count-1;break;
            default:base.OnKeyDown(e);return;
        }
        e.Handled=true;e.SuppressKeyPress=true;SelectAt(index,0);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);
        if(e.Button!=MouseButtons.Left||PlotRadius<=0)return;
        Focus();
        var hits=new List<int>();
        for(int i=0;i<model.Source.Pairs.Count;i++)
        {
            var p=model.At(i,Center,PlotRadius);
            double x=p.X-e.X,y=p.Y-e.Y;
            if(x*x+y*y<=HitRadius*HitRadius)hits.Add(i);
        }
        // Deterministic source order, including overlapping and subpixel markers.
        if(hits.Count>0)SelectAt(hits[(hits.IndexOf(selected)+1)%hits.Count],hits.Count);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        var g=e.Graphics;
        float pp=g.DpiX/96;
        Center=new PointF(ClientSize.Width*.5f,ClientSize.Height*.5f);
        PlotRadius=Math.Min(Center.X-52*pp,Center.Y-24*pp);
        if(PlotRadius<10){PlotRadius=0;return;}
        float r=PlotRadius,x=Center.X,y=Center.Y;
        g.SmoothingMode=SmoothingMode.AntiAlias;
        using(var line=new Pen(palette.Outline))
        using(var mark=new SolidBrush(palette.Plot))
        using(var text=new SolidBrush(ForeColor))
        using(var focus=new Pen(palette.Text,2))
        using(var fmt=new StringFormat{Alignment=StringAlignment.Center,LineAlignment=StringAlignment.Center})
        {
            for(int ring=1;ring<=4;ring++)
            {
                if(ring!=4&&model.Radius==0)continue;
                float rr=r*ring/4;
                g.DrawEllipse(line,x-rr,y-rr,2*rr,2*rr);
            }
            g.DrawLine(line,x-r,y,x+r,y);g.DrawLine(line,x,y-r,x,y+r);
            g.DrawString(model.Degrees?"0°":"0 rad",Font,text,x+r+24*pp,y,fmt);
            g.DrawString(model.Degrees?"90°":"π/2",Font,text,x,y-r-13*pp,fmt);
            g.DrawString(model.Degrees?"180°":"π",Font,text,x-r-24*pp,y,fmt);
            g.DrawString(model.Degrees?"270°":"3π/2",Font,text,x,y+r+13*pp,fmt);
            float rrMark=3*pp;
            for(int i=0;i<model.Source.Pairs.Count;i++)
            {
                var p=model.At(i,Center,r);
                g.FillEllipse(mark,p.X-rrMark,p.Y-rrMark,2*rrMark,2*rrMark);
            }
            if(selected>=0)
            {
                var p=model.At(selected,Center,r);float halo=6*pp;
                g.DrawEllipse(focus,p.X-halo,p.Y-halo,2*halo,2*halo);
            }
            if(model.Source.Pairs.Count==0)
            {
                string label=chinese?"无完整读数":"No complete observations";
                SizeF size=g.MeasureString(label,Font);
                using(var paper=new SolidBrush(BackColor))
                    g.FillRectangle(paper,x-size.Width/2,y-size.Height/2,size.Width,size.Height);
                g.DrawString(label,Font,text,x,y,fmt);
            }
        }
    }
}

internal sealed class PolarScatterDialog:Form
{
    internal readonly ScatterSnapshot Source;
    internal readonly PolarScatter Model;
    internal readonly PolarScatterPanel Plot;
    internal readonly TextBox Info=new TextBox(),Readout=new TextBox();

    internal PolarScatterDialog(ScatterSnapshot view,WorkbenchPalette palette,bool chinese)
    {
        Source=view;
        Text=chinese?"极坐标实测图（仅查看）":"Polar observations (view only)";
        ClientSize=new Size(730,635);MinimumSize=new Size(560,460);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        BackColor=palette.Shell;ForeColor=palette.Text;
        var close=new Button{Text=chinese?"关闭":"Close",DialogResult=DialogResult.Cancel,Width=90};
        var bar=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=40,FlowDirection=FlowDirection.RightToLeft,Padding=new Padding(3)};
        bar.Controls.Add(close);CancelButton=close;
        Readout.Name="polar-readout";Readout.AccessibleName=chinese?"所选源行和精确数值":"Selected source row and exact numbers";
        Info.Name="polar-info";Info.AccessibleName=chinese?"极轴、源文件和缺测统计":"Polar axes, source and missing counts";
        foreach(var box in new[]{Readout,Info})
        {
            box.ReadOnly=true;box.Multiline=true;box.ScrollBars=ScrollBars.Vertical;
            box.BackColor=palette.Surface;box.ForeColor=palette.Text;
        }
        Info.Dock=DockStyle.Top;Info.Height=78;Readout.Dock=DockStyle.Bottom;Readout.Height=47;
        string issue=PolarScatter.Issue(view,chinese);
        if(issue==null)
        {
            Model=new PolarScatter(view);Plot=new PolarScatterPanel(Model,palette,chinese);
            Plot.Picked+=(i,n)=>{
                var p=view.Pairs[i];
                Readout.Text=String.Format(CultureInfo.InvariantCulture,chinese?
                    "源文件第 {0} 行 · 角度 {1} {2} · 半径 {3} {4}":
                    "Source row {0} · angle {1} {2} · radius {3} {4}",
                    p.Row,ScatterSnapshot.Exact(p.X),view.Spec.XUnit,ScatterSnapshot.Exact(p.Y),view.Spec.YUnit)+
                    (n<=1?"":(chinese?" · 点击范围内源行数：":" · rows within pick radius: ")+n.ToString(CultureInfo.InvariantCulture));
            };
            string radius=Model.Radius==0?
                (chinese?"无正半径；中心是零。":"No positive radius; center is zero."):
                (chinese?"最外圈半径 = ":"Outer ring radius = ")+ScatterSnapshot.Exact(Model.Radius)+" "+view.Spec.YUnit+".";
            Info.Text=String.Format(CultureInfo.InvariantCulture,chinese?
                "{0} · 角度：列 {1} {2} [{3}]；半径：列 {4} {5} [{6}]\r\n{7} 对 / {8} 行，缺测 {9} 行不绘。{10}\r\n0 向右、逆时针为正。仅查看；PNG / SVG 仍只导出 XY 散点。":
                "{0} · Angle: column {1} {2} [{3}]; radius: column {4} {5} [{6}]\r\n{7} pairs / {8} rows; {9} missing rows omitted. {10}\r\nZero points right; angles increase counterclockwise. View only. PNG / SVG still export XY.",
                Path.GetFileName(view.Path),view.Spec.X,view.Spec.XName,view.Spec.XUnit,view.Spec.Y,view.Spec.YName,view.Spec.YUnit,
                view.Pairs.Count,view.Rows,view.Rows-view.Pairs.Count,radius);
            Readout.Text=chinese?"重复点击可依次查看邻近或重合源行。左右键按源行浏览。":
                "Click again to cycle nearby or overlapping rows. Left/Right browse in source order.";
            Controls.Add(Plot);
            Shown+=(s,e)=>Plot.Focus();
        }
        else
        {
            Info.Text=issue;
            Readout.Text=chinese?"XY 散点不变。":"The XY scatter is unchanged.";
        }
        Controls.Add(Readout);Controls.Add(Info);Controls.Add(bar);
    }
}
