using System;
using System.Drawing;
using System.Globalization;
using System.Windows.Forms;

internal sealed class FiberSurfacePanel : Control
{
    private FiberSurfaceScene scene;
    private FiberSurfaceCamera camera;
    private FiberSurfaceFrame frame;
    private Color axis=Color.SlateGray,trace=Color.SteelBlue,caution=Color.DarkRed,estimate=Color.DarkViolet;
    private bool dragging,moved,chinese;
    private Point press,last;
    private int selected=-1,sensor;
    private FiberDrawMode mode;
    internal FiberDrawMode Mode {get{return mode;}}
    internal event Action<int,int> Picked;
    internal event Action ViewChanged;
    internal FiberSurfaceScene Scene {get{return scene;}}
    internal FiberSurfaceFrame Frame {get{return frame;}}

    internal FiberSurfacePanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        AccessibleName="Optical fiber 3D surface. Drag or use arrows to rotate, plus or minus to zoom, Home to reset.";
    }

    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;BackColor=palette.Surface;ForeColor=palette.Text;
        axis=palette.Outline;trace=palette.Plot;caution=palette.Caution;estimate=palette.Keyword;
        AccessibleName=zh?"光纤三维曲面。拖动或用方向键旋转，加减键缩放，Home 重置。":
            "Optical fiber 3D surface. Drag or use arrows to rotate, plus or minus to zoom, Home to reset.";
        Invalidate();
    }

    internal void Bind(SciencePreview snapshot,FiberSurfaceCamera view,FiberDrawMode style=FiberDrawMode.Surface,int curveSensor=0)
    {
        if(scene!=null&&scene.Source==snapshot&&camera==view)
        {
            if(mode!=style||style==FiberDrawMode.Curve&&sensor!=curveSensor)
            {
                mode=style;sensor=curveSensor;dragging=moved=false;Capture=false;ChangedCamera();
            }
            return;
        }
        if(snapshot==null&&scene==null)return;
        mode=style;sensor=curveSensor;
        scene=FiberSurfaceScene.Supports(snapshot)?new FiberSurfaceScene(snapshot):null;
        camera=scene==null?null:view;
        dragging=false;moved=false;Capture=false;selected=-1;
        ChangedCamera();
    }

    internal void Highlight(int sensor,int observation)
    {
        int next=scene!=null&&sensor>=0&&sensor<scene.SensorCount&&observation>=0&&observation<scene.ObservationCount?
            scene.Index(sensor,observation):-1;
        if(next!=selected){selected=next;Invalidate();}
    }

    internal string TimeHeading
    {
        get
        {
            if(scene==null)return "";
            return (chinese?"时间：0 至 ":"Time: 0 to ")+Tick(scene.Source.Last-scene.Source.First)+" s · t₀ (UTC) = "+
                SciencePlotPanel.ExactTime(scene.Source.First,true);
        }
    }
    internal string RangeHeading
    {
        get
        {
            if(scene==null)return "";
            return (chinese?"距离 ":"Distance ")+Tick(scene.MinDistance)+" … "+Tick(scene.MaxDistance)+" m · "+
                (chinese?"读数 ":"Reading ")+(scene.HasValues?Tick(scene.MinValue)+" … "+Tick(scene.MaxValue):chinese?"无读数":"none")+
                " ["+scene.Unit+"]";
        }
    }

    private static string Tick(double value){return value.ToString("G9",CultureInfo.InvariantCulture);}

    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);ChangedCamera();}

    private void ChangedCamera(){frame=null;Invalidate();}
    private void CameraChanged()
    {
        ChangedCamera();
        var callback=ViewChanged;if(callback!=null)callback();
    }

    private bool PrepareFrame()
    {
        // Leave visible fixed annotations above the plotting rectangle even
        // when the native results dock is compact or the camera is zoomed.
        if(scene==null||camera==null||Width<170||Height<88){frame=null;return false;}
        if(frame==null)frame=new FiberSurfaceFrame(scene,new Rectangle(8,38,Width-16,Height-45),camera,mode,sensor);
        return true;
    }

    protected override bool IsInputKey(Keys key)
    {
        switch(key&Keys.KeyCode)
        {
            case Keys.Left:case Keys.Right:case Keys.Up:case Keys.Down:case Keys.Home:case Keys.Add:case Keys.Subtract:
            case Keys.Oemplus:case Keys.OemMinus:return true;
        }
        return base.IsInputKey(key);
    }

    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(camera!=null&&(e.Modifiers==Keys.None||e.Modifiers==Keys.Shift))
        {
            bool used=true;
            switch(e.KeyCode)
            {
                case Keys.Left:camera.Turn(-0.12,0);break;
                case Keys.Right:camera.Turn(0.12,0);break;
                case Keys.Up:camera.Turn(0,0.10);break;
                case Keys.Down:camera.Turn(0,-0.10);break;
                case Keys.Add:case Keys.Oemplus:camera.Magnify(1.14);break;
                case Keys.Subtract:case Keys.OemMinus:camera.Magnify(1/1.14);break;
                case Keys.Home:camera.Reset();break;
                default:used=false;break;
            }
            if(used){e.Handled=true;e.SuppressKeyPress=true;CameraChanged();}
        }
        base.OnKeyDown(e);
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {
        if(camera!=null){camera.Magnify(Math.Pow(1.14,e.Delta/120.0));CameraChanged();}
        base.OnMouseWheel(e);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(camera!=null&&e.Button==MouseButtons.Left&&PrepareFrame()&&(mode==FiberDrawMode.Surface?frame.Plot.Contains(e.Location):
            e.X>=frame.Plot.Left&&e.X<=frame.Plot.Right&&e.Y>=frame.Plot.Top&&e.Y<=frame.Plot.Bottom))
        {
            Focus();press=last=e.Location;moved=false;dragging=true;Capture=true;
        }
        base.OnMouseDown(e);
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(dragging&&camera!=null)
        {
            int dx=e.X-press.X,dy=e.Y-press.Y;
            if(moved||Math.Abs(dx)>3||Math.Abs(dy)>3)
            {
                moved=true;
                camera.Turn((e.X-last.X)*0.012,(last.Y-e.Y)*0.012);
                last=e.Location;
                CameraChanged();
            }
        }
        base.OnMouseMove(e);
    }

    protected override void OnMouseCaptureChanged(EventArgs e)
    {
        if(!Capture)dragging=false;
        base.OnMouseCaptureChanged(e);
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        if(dragging&&e.Button==MouseButtons.Left)
        {
            bool click=!moved;
            dragging=false;Capture=false;
            if(click&&PrepareFrame())
            {
                var index=frame.Pick(e.Location);
                if(index>=0&&frame.Scene==scene)
                {
                    var chosen=scene.Vertices[index];
                    selected=index;
                    var callback=Picked;
                    if(callback!=null)callback(chosen.Sensor,chosen.Observation);
                    Invalidate();
                }
            }
        }
        base.OnMouseUp(e);
    }

    private void LabelAxis(Graphics graphics,PointF at,string text)
    {
        var p=frame.Plot;
        if(!p.Contains((int)at.X,(int)at.Y))return;
        int width=Math.Min(150,Math.Max(45,p.Width/4));
        int x=Math.Max(p.Left,Math.Min(p.Right-width,(int)at.X-35));
        int y=Math.Max(p.Top,Math.Min(p.Bottom-17,(int)at.Y+3));
        var label=new Rectangle(x,y,width,17);
        TextRenderer.DrawText(graphics,text,Font,label,ForeColor,
            TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|TextFormatFlags.NoPadding);
    }

    // Shared painter: the native viewport and full-resolution export use
    // the identical ordered faces, markers, clipping and selected vertex.
    internal static void DrawScene(Graphics g,FiberSurfaceFrame frame,int selected,
        Color canvas,Color axis,Color trace,Color caution,Color estimate,Color text,float scale)
    {
        var scene=frame.Scene;var saved=g.Save();g.SetClip(frame.Plot,System.Drawing.Drawing2D.CombineMode.Intersect);
        try
        {
            Func<int,int,int> blend=(a,b)=>(a*191+b*64+127)/255;
            var fill=Color.FromArgb(blend(canvas.R,trace.R),blend(canvas.G,trace.G),blend(canvas.B,trace.B));
            using(var line=new Pen(axis,scale))
            using(var meshLine=new Pen(Color.FromArgb(120,trace),scale))
            using(var meshFill=new SolidBrush(fill))
            using(var dot=new SolidBrush(trace))
            using(var suspect=new Pen(caution,1.4f*scale))
            using(var guessed=new Pen(estimate,1.4f*scale))
            using(var missing=new Pen(axis,scale))
            using(var picked=new Pen(text,1.8f*scale))
            {
                var t=frame.Transform;
                var p0=t.Project(-1,-1,-1).Pixel;var p1=t.Project(1,-1,-1).Pixel;
                var p2=t.Project(-1,1,-1).Pixel;var p3=t.Project(1,1,-1).Pixel;
                g.DrawLine(line,p0,p1);g.DrawLine(line,p0,p2);g.DrawLine(line,p1,p3);g.DrawLine(line,p2,p3);
                if(scene.HasValues)g.DrawLine(line,p0,t.Project(-1,-1,1).Pixel);
                var poly=new PointF[3];
                foreach(int item in frame.BackToFront)
                {
                    if(item>=frame.Points.Length)
                    {
                        var face=scene.Faces[item-frame.Points.Length];
                        poly[0]=frame.Points[face.A].Pixel;poly[1]=frame.Points[face.B].Pixel;poly[2]=frame.Points[face.C].Pixel;
                        g.FillPolygon(meshFill,poly);g.DrawPolygon(meshLine,poly);continue;
                    }
                    var p=frame.Points[item].Pixel;
                    switch(scene.Vertices[item].Cell.Kind)
                    {
                        case LegacyCellKind.Observed:
                            float r=(scene.Vertices.Length>128?1.25f:2)*scale;
                            g.FillEllipse(dot,p.X-r,p.Y-r,r*2,r*2);break;
                        case LegacyCellKind.Suspect:g.DrawRectangle(suspect,p.X-3*scale,p.Y-3*scale,6*scale,6*scale);break;
                        case LegacyCellKind.Linear:
                            poly[0]=new PointF(p.X,p.Y-4*scale);
                            poly[1]=new PointF(p.X-4*scale,p.Y+3*scale);poly[2]=new PointF(p.X+4*scale,p.Y+3*scale);
                            g.DrawPolygon(guessed,poly);break;
                        default:
                            float d=2.5f*scale;
                            g.DrawLine(missing,p.X-d,p.Y-d,p.X+d,p.Y+d);g.DrawLine(missing,p.X-d,p.Y+d,p.X+d,p.Y-d);break;
                    }
                }
                if(selected>=0&&selected<frame.Points.Length)
                {
                    var p=frame.Points[selected].Pixel;
                    g.DrawEllipse(picked,p.X-6*scale,p.Y-6*scale,12*scale,12*scale);
                }
            }
        }
        finally{g.Restore(saved);}
    }

    private void DrawPreview(Graphics g)
    {
        var state=g.Save();
        g.SetClip(frame.Plot,System.Drawing.Drawing2D.CombineMode.Intersect);
        try
        {
            using(var outline=new Pen(axis))
            using(var stroke=new Pen(trace,1.4f))
            using(var dots=new SolidBrush(trace))
            using(var alert=new Pen(caution,1.4f))
            using(var guessed=new Pen(estimate,1.4f))
            using(var focus=new Pen(ForeColor,1.8f))
            {
                var t=frame.Transform;
                PointF o=t.Project(-1,-1,-1).Pixel,x=t.Project(1,-1,-1).Pixel;
                PointF y=t.Project(-1,1,-1).Pixel,xy=t.Project(1,1,-1).Pixel;
                g.DrawLine(outline,o,x);g.DrawLine(outline,o,y);
                g.DrawLine(outline,x,xy);g.DrawLine(outline,y,xy);
                if(scene.HasValues)g.DrawLine(outline,o,t.Project(-1,-1,1).Pixel);
                foreach(var edge in frame.Edges)g.DrawLine(stroke,frame.Points[edge.A].Pixel,frame.Points[edge.B].Pixel);
                foreach(int vertex in frame.BackToFront)
                {
                    var p=frame.Points[vertex].Pixel;
                    switch(scene.Vertices[vertex].Cell.Kind)
                    {
                        case LegacyCellKind.Observed:g.FillEllipse(dots,p.X-2.4f,p.Y-2.4f,4.8f,4.8f);break;
                        case LegacyCellKind.Suspect:g.DrawRectangle(alert,p.X-3,p.Y-3,6,6);break;
                        case LegacyCellKind.Linear:
                            g.DrawPolygon(guessed,new[]{new PointF(p.X,p.Y-4),new PointF(p.X-4,p.Y+3),new PointF(p.X+4,p.Y+3)});break;
                        default:
                            g.DrawLine(outline,p.X-2.5f,p.Y-2.5f,p.X+2.5f,p.Y+2.5f);
                            g.DrawLine(outline,p.X+2.5f,p.Y-2.5f,p.X-2.5f,p.Y+2.5f);break;
                    }
                    if(vertex==selected)g.DrawEllipse(focus,p.X-6,p.Y-6,12,12);
                }
            }
        }
        finally{g.Restore(state);}
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        if(scene==null)return;
        var flags=TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|TextFormatFlags.NoPadding;
        TextRenderer.DrawText(e.Graphics,TimeHeading,Font,new Rectangle(7,2,Math.Max(1,Width-14),17),ForeColor,flags);
        TextRenderer.DrawText(e.Graphics,RangeHeading,Font,new Rectangle(7,19,Math.Max(1,Width-14),17),ForeColor,flags);
        if(!PrepareFrame())return;
        if(mode==FiberDrawMode.Surface)DrawScene(e.Graphics,frame,selected,BackColor,axis,trace,caution,estimate,ForeColor,1);
        else DrawPreview(e.Graphics);
        if(frame.Plot.Height>=120)
        {
            var cam=frame.Transform;
            LabelAxis(e.Graphics,cam.Project(1,-1,-1).Pixel,(chinese?"时间 +":"Time +")+Tick(scene.Source.Last-scene.Source.First)+" s");
            LabelAxis(e.Graphics,cam.Project(-1,1,-1).Pixel,(chinese?"距离 ":"Distance ")+Tick(scene.MaxDistance)+" m");
            if(scene.HasValues)
                LabelAxis(e.Graphics,cam.Project(-1,-1,1).Pixel,(chinese?"读数 ":"Reading ")+Tick(scene.MaxValue)+" "+scene.Unit);
        }
        if(Focused)ControlPaint.DrawFocusRectangle(e.Graphics,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
