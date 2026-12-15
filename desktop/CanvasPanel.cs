using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;
using System.Windows.Forms;

// One projection of an authoritative Rust snapshot, not a second editor.
// Panel interaction emits proposals only. The owner reloads acknowledged state.
internal sealed class CanvasPanel : Control
{
    private enum Gesture { None, Pan, Move, Wire, ToggleNode }
    private const int LeftDownMessage=0x0201, LeftDoubleClickMessage=0x0203, MouseControl=0x0008;
    private static readonly uint[] NoNodes=new uint[0];
    private Gesture gesture;
    private CanvasLayout layout;
    private readonly CanvasViewport view=new CanvasViewport();
    private readonly ToolTip tip=new ToolTip();
    private CanvasSelection chosen=new CanvasSelection(CanvasItemKind.None,0);
    private SortedSet<uint> chosenNodes=new SortedSet<uint>();
    private long selectionVersion;
    private bool? controlInPress;
    private uint toggleNode;
    private CanvasBlock moving;
    private CanvasPort from;
    private Point down,last;
    private PointF ghost;
    private bool moved,editable=true,needsFit;
    private int grid=16,limitedRoutes;

    internal event Action<uint,int,int,int> MoveIntent;
    internal event Action<uint,ushort,uint,ushort> WireIntent;
    internal event Action<CanvasSelection> SelectionChanged;
    internal CanvasScene Scene {get{return layout==null?null:layout.Source;}}
    internal CanvasSelection Selection {get{return chosen;}}
    internal int SelectedNodeCount {get{return chosenNodes.Count;}}
    internal long SelectionVersion {get{return selectionVersion;}}
    internal ReadOnlyCollection<uint> SelectedNodeIds {get{return Array.AsReadOnly(chosenNodes.ToArray());}}
    private bool allowWire=true;
    internal bool AllowWire {get{return allowWire;} set{if(allowWire!=value){allowWire=value;CancelGesture();}}}
    internal bool Editable
    {
        get{return editable;}
        set{if(editable==value)return;editable=value;if(!value)CancelGesture();Invalidate();}
    }
    internal int Grid
    {
        get{return grid;}
        set
        {
            if(value<1||value>CanvasScene.CoordinateLimit)throw new ArgumentOutOfRangeException("value");
            if(grid!=value){CancelGesture();grid=value;}
        }
    }

    internal CanvasPanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        BackColor=SystemColors.Window;ForeColor=SystemColors.WindowText;
        AccessibleName="Native graph canvas. Drag a block or its output, middle-drag to pan, scroll to zoom, Home to fit.";
    }

    internal void Bind(CanvasScene scene,bool fit=false)
    {BindLayout(scene==null?null:new CanvasLayout(scene),fit);}

    // The owner can compute a layout off the UI thread and fence it by its
    // own document/revision before installing it. No stale gesture survives.
    internal void BindLayout(CanvasLayout next,bool fit=false)
    {
        CancelGesture();
        bool first=layout==null;
        layout=next;limitedRoutes=layout==null?0:layout.Routes.Count(r=>r.Limited);
        if(layout==null)SetSelection(new CanvasSelection(CanvasItemKind.None,0));
        else if(chosen.Kind==CanvasItemKind.Node)
        {
            var surviving=chosenNodes.Where(id=>layout.Block(id)!=null).ToArray();
            uint primary=surviving.Contains(chosen.Id)?chosen.Id:surviving.FirstOrDefault();
            SetSelection(new CanvasSelection(primary==0?CanvasItemKind.None:CanvasItemKind.Node,primary),surviving);
        }
        else if(chosen.Kind==CanvasItemKind.Wire&&!layout.Routes.Any(w=>w.Wire.Id==chosen.Id))
            SetSelection(new CanvasSelection(CanvasItemKind.None,0));
        if(fit||first)Fit();else Invalidate();
    }

    internal void Fit()
    {
        CancelGesture();
        needsFit=ClientSize.Width<50||ClientSize.Height<50;
        if(!needsFit)view.Fit(layout==null?RectangleF.Empty:layout.Extent,ClientSize);
        Invalidate();
    }

    internal void CancelGesture()
    {
        gesture=Gesture.None;moving=null;from=null;toggleNode=0;moved=false;
        if(IsDisposed||Disposing)return;
        if(Capture)Capture=false;
        tip.SetToolTip(this,"");
        Invalidate();
    }
    protected override void OnLostFocus(EventArgs e){CancelGesture();base.OnLostFocus(e);}
    protected override void OnMouseCaptureChanged(EventArgs e){if(!Capture&&gesture!=Gesture.None)CancelGesture();base.OnMouseCaptureChanged(e);}
    protected override void OnSizeChanged(EventArgs e){base.OnSizeChanged(e);if(needsFit)Fit();else Invalidate();}
    protected override bool IsInputKey(Keys key)
    {return (key&Keys.KeyCode)==Keys.Home||(key&Keys.KeyCode)==Keys.Escape||base.IsInputKey(key);}
    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(e.KeyCode==Keys.Escape||e.KeyCode==Keys.Home)
        {
            if(e.KeyCode==Keys.Home)Fit();else CancelGesture();
            e.Handled=e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {
        CancelGesture();
        view.ZoomAt(e.Location,ClientSize,Math.Pow(1.14,e.Delta/120.0));
        Invalidate();base.OnMouseWheel(e);
    }

    private void SetSelection(CanvasSelection selection)
    {SetSelection(selection,selection.Kind==CanvasItemKind.Node?new[]{selection.Id}:NoNodes);}

    private void SetSelection(CanvasSelection selection,IEnumerable<uint> nodeIds)
    {
        var next=new SortedSet<uint>(nodeIds);
        if(chosen.Kind==selection.Kind&&chosen.Id==selection.Id&&chosenNodes.SetEquals(next))return;
        chosen=selection;chosenNodes=next;selectionVersion=checked(selectionVersion+1);
        var listener=SelectionChanged;if(listener!=null)listener(selection);
        Invalidate();
    }

    internal void ClearSelection()
    {CancelGesture();SetSelection(new CanvasSelection(CanvasItemKind.None,0));}

    private void ToggleSelectedNode(uint id)
    {
        if(layout==null||id==0||layout.Block(id)==null)return;
        var next=new SortedSet<uint>(chosenNodes);
        uint primary=id;
        if(!next.Add(id)){next.Remove(id);primary=next.Contains(chosen.Id)?chosen.Id:next.FirstOrDefault();}
        SetSelection(new CanvasSelection(primary==0?CanvasItemKind.None:CanvasItemKind.Node,primary),next);
    }

    // The view validates a post-ACK request and the new bound scene before
    // calling this. Never apply a partial selection to a stale/invalid set.
    internal bool SelectExistingNodes(uint[] ids,uint primary)
    {
        if(layout==null||ids==null||ids.Length==0||ids.Length>CanvasScene.MaxNodes||
            primary==0||!ids.Contains(primary)||ids.Distinct().Count()!=ids.Length||
            ids.Any(id=>id==0||layout.Block(id)==null))return false;
        CancelGesture();
        SetSelection(new CanvasSelection(CanvasItemKind.Node,primary),ids);
        return true;
    }

    // Win32 includes the Ctrl modifier in the mouse message itself.
    // No global key injection is needed for true HWND input or its test.
    protected override void WndProc(ref Message message)
    {
        if(message.Msg!=LeftDownMessage&&message.Msg!=LeftDoubleClickMessage){base.WndProc(ref message);return;}
        bool? prior=controlInPress;
        controlInPress=(message.WParam.ToInt64()&MouseControl)!=0;
        try{base.WndProc(ref message);}
        finally{controlInPress=prior;}
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        base.OnMouseDown(e);
        if(layout==null||!ClientRectangle.Contains(e.Location)||(e.Button!=MouseButtons.Left&&e.Button!=MouseButtons.Middle))return;
        Focus();
        CancelGesture();down=last=e.Location;
        CanvasLayout capture=layout;
        if(capture==null)return;
        PointF at=view.World(down,ClientSize);
        if(e.Button==MouseButtons.Middle)gesture=Gesture.Pan;
        else
        {
            var port=view.Zoom>=.35?capture.PickPort(at,view.Zoom,false,null):null;
            if(controlInPress??((ModifierKeys&Keys.Control)!=0))
            {
                // Only block bodies respond to Ctrl. No port, line, empty
                // region, or Ctrl-drag can start a model edit.
                var item=port==null?capture.Hit(at,view.Zoom):new CanvasSelection(CanvasItemKind.None,0);
                if(item.Kind==CanvasItemKind.Node){toggleNode=item.Id;gesture=Gesture.ToggleNode;}
            }
            else if(port!=null)
            {
                SetSelection(new CanvasSelection(CanvasItemKind.Node,port.Node));
                if(layout==capture&&editable&&AllowWire&&port.Known&&!port.Diagnostic&&port.Side==CanvasPortSide.Output)
                {from=port;gesture=Gesture.Wire;}
            }
            else
            {
                var item=capture.Hit(at,view.Zoom);
                SetSelection(item);
                if(layout!=capture)return;
                if(editable&&item.Kind==CanvasItemKind.Node)
                {
                    moving=capture.Block(item.Id);
                    if(moving!=null){gesture=Gesture.Move;ghost=moving.Bounds.Location;}
                }
                else if(item.Kind==CanvasItemKind.None)gesture=Gesture.Pan;
            }
        }
        if(gesture!=Gesture.None)Capture=true;
    }

    private PointF DragTarget(Point pixel)
    {
        return new PointF(CanvasViewport.WorldInteger(moving.Node.X+(pixel.X-down.X)/view.Zoom),
            CanvasViewport.WorldInteger(moving.Node.Y+(pixel.Y-down.Y)/view.Zoom));
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if(layout!=null)
        {
            if(gesture==Gesture.None)
            {
                var port=view.Zoom>=.35?layout.PickPort(view.World(e.Location,ClientSize),view.Zoom,false,null):null;
                string label=port==null?"":(port.Side==CanvasPortSide.Input?"Input ":"Output ")+port.Index+
                    (port.Diagnostic?" · check this port":port.Known?"":" · placeholder, not a verified port");
                if(tip.GetToolTip(this)!=label)tip.SetToolTip(this,label);
            }
            else
            {
                moved|=Math.Abs(e.X-down.X)>=4||Math.Abs(e.Y-down.Y)>=4;
                if(gesture==Gesture.Pan)view.Pan(e.X-last.X,e.Y-last.Y);
                if(gesture==Gesture.Move&&moved)ghost=DragTarget(e.Location);
                last=e.Location;
                Invalidate();
            }
        }
        base.OnMouseMove(e);
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        var current=layout;var oldGesture=gesture;
        bool distance=moved||Math.Abs(e.X-down.X)>=4||Math.Abs(e.Y-down.Y)>=4;
        bool commit=e.Button==MouseButtons.Left&&editable&&current!=null&&ClientRectangle.Contains(e.Location)&&distance;
        var author=moving;var origin=from;uint toggle=toggleNode;
        bool click=e.Button==MouseButtons.Left&&current!=null&&ClientRectangle.Contains(e.Location)&&!distance;
        if(oldGesture==Gesture.ToggleNode&&click)
        {
            var at=view.World(e.Location,ClientSize);
            var item=current.Hit(at,view.Zoom);
            click=item.Kind==CanvasItemKind.Node&&item.Id==toggle&&
                (view.Zoom<.35||current.PickPort(at,view.Zoom,false,null)==null);
        }
        PointF end=author!=null&&commit?DragTarget(e.Location):PointF.Empty;
        var target=oldGesture==Gesture.Wire&&commit?
            current.PickPort(view.World(e.Location,ClientSize),view.Zoom,true,CanvasPortSide.Input):null;
        CancelGesture();
        if(layout==current&&oldGesture==Gesture.ToggleNode&&click)ToggleSelectedNode(toggle);
        else if(layout==current&&editable&&commit)
        {
            if(oldGesture==Gesture.Move&&author!=null&&(end.X!=author.Node.X||end.Y!=author.Node.Y))
            {
                var h=MoveIntent;if(h!=null)h(author.Node.Id,(int)end.X,(int)end.Y,grid);
            }
            else if(oldGesture==Gesture.Wire&&origin!=null&&target!=null&&target.Known)
            {
                var h=WireIntent;if(h!=null)h(origin.Node,origin.Index,target.Node,target.Index);
            }
        }
        base.OnMouseUp(e);
    }

    private PointF Pixel(PointF p){return view.Screen(p,ClientSize);}
    private RectangleF PixelBox(RectangleF box)
    {
        var t=Pixel(box.Location);
        return new RectangleF(t.X,t.Y,(float)(box.Width*view.Zoom),(float)(box.Height*view.Zoom));
    }

    private void PaintText(Graphics g,string text,Rectangle box,Color color)
    {
        if(box.Width>=10&&box.Height>=12)
            TextRenderer.DrawText(g,text,Font,box,color,TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|
                TextFormatFlags.VerticalCenter|TextFormatFlags.NoPadding|TextFormatFlags.NoPrefix);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        var g=e.Graphics;
        if(layout==null)
        {
            PaintText(g,"No canvas snapshot.",new Rectangle(7,4,Math.Max(0,Width-14),20),ForeColor);
            return;
        }
        var d=layout.Source.Diagnostic;
        var related=d==null?new uint[0]:d.Related.ToArray();
        var badWires=new System.Collections.Generic.HashSet<uint>(related);
        if(d!=null&&d.TargetKind=="wire")badWires.Add(d.Target);
        Color warning=SystemInformation.HighContrast?ForeColor:Color.Firebrick;
        RectangleF visible=new RectangleF(0,0,Width,Height);
        g.SmoothingMode=SmoothingMode.AntiAlias;
        using(var normal=new Pen(SystemColors.ControlDarkDark,1.6f))
        using(var limited=new Pen(SystemColors.ControlDarkDark,1.6f){DashStyle=DashStyle.Dash})
        using(var active=new Pen(SystemColors.Highlight,2.2f))
        using(var member=new Pen(SystemColors.Highlight,1.8f){DashStyle=DashStyle.Dot})
        using(var error=new Pen(warning,2.2f))
        using(var errorLimited=new Pen(warning,2.2f){DashStyle=DashStyle.Dash})
        using(var activeLimited=new Pen(SystemColors.Highlight,2.2f){DashStyle=DashStyle.Dash})
        using(var fill=new SolidBrush(BackColor))
        {
            foreach(var route in layout.Routes)
            {
                var box=PixelBox(route.Bounds);box.Inflate(8,8);
                if(!visible.IntersectsWith(box))continue;
                bool selected=chosen.Kind==CanvasItemKind.Wire&&chosen.Id==route.Wire.Id;
                bool bad=badWires.Contains(route.Wire.Id);
                Pen ink=bad?(route.Limited?errorLimited:error):selected?(route.Limited?activeLimited:active):
                    route.Limited?limited:normal;
                PointF[] points=route.Path.Select(Pixel).ToArray();
                if(points.Length<2)continue;
                g.DrawLines(ink,points);
                var end=points[points.Length-1];
                if(view.Zoom>=.22)g.DrawLines(ink,new[]{new PointF(end.X-7,end.Y-3.5f),end,new PointF(end.X-7,end.Y+3.5f)});
            }
            foreach(var block in layout.Blocks)
            {
                var box=PixelBox(block.Bounds);if(!visible.IntersectsWith(box))continue;
                bool selected=chosenNodes.Contains(block.Node.Id);
                bool bad=d!=null&&d.TargetKind=="node"&&d.Target==block.Node.Id;
                Pen outline=!selected?normal:chosen.Id==block.Node.Id?active:member;
                g.FillRectangle(fill,box);g.DrawRectangle(bad?error:outline,box.X,box.Y,box.Width,box.Height);
                if(bad&&selected)g.DrawRectangle(outline,box.X-3,box.Y-3,box.Width+6,box.Height+6);
                var name=new RectangleF(box.X+7,box.Y+1,box.Width-14,Math.Min(21,box.Height*.35f));
                PaintText(g,block.Node.Name,Rectangle.Truncate(name),ForeColor);
                if(box.Height>=35)
                    PaintText(g,block.Node.Kind+" · "+block.Node.Unit,Rectangle.Truncate(new RectangleF(box.X+7,box.Bottom-17,box.Width-14,15)),ForeColor);
                    foreach(var p in block.Ports)
                {
                    if(view.Zoom<.35&&!p.Diagnostic)continue;
                    var at=Pixel(p.At);float r=p.Diagnostic?5:p.Known?3:3.5f;
                    if(!p.Known&&!p.Diagnostic)g.DrawRectangle(limited,at.X-r,at.Y-r,2*r,2*r);
                    else g.DrawEllipse(p.Diagnostic?error:normal,at.X-r,at.Y-r,2*r,2*r);
                    if(p.Diagnostic)
                    {
                        int start=p.Side==CanvasPortSide.Input?(int)at.X-51:(int)at.X+7;
                        PaintText(g,(p.Side==CanvasPortSide.Input?"IN ":"OUT ")+p.Index,new Rectangle(start,(int)at.Y-8,49,15),warning);
                    }
                }
            }
            if(gesture==Gesture.Move&&moved&&moving!=null)
            {
                // Ghost only: the acknowledged graph and its wires do not change mid-drag.
                var box=PixelBox(new RectangleF(ghost,moving.Bounds.Size));
                g.DrawRectangle(activeLimited,box.X,box.Y,box.Width,box.Height);
                PaintText(g,moving.Node.Name,Rectangle.Truncate(new RectangleF(box.X+7,box.Y+2,box.Width-14,19)),SystemColors.Highlight);
            }
            if(gesture==Gesture.Wire&&from!=null)g.DrawLine(activeLimited,Pixel(from.At),last);
        }
        string notice=d!=null?d.Message:"";
        if(limitedRoutes>0)notice+=(notice.Length==0?"":" · ")+limitedRoutes+" dashed wire(s): limited display routing, not changed connections.";
        if(notice.Length>0&&Height>=24&&Width>=40)
        {
            var bar=new Rectangle(5,Height-22,Width-10,19);
            using(var paper=new SolidBrush(BackColor))g.FillRectangle(paper,bar);
            PaintText(g,notice,bar,d!=null?warning:ForeColor);
        }
        if(Focused)ControlPaint.DrawFocusRectangle(g,new Rectangle(1,1,Math.Max(1,Width-2),Math.Max(1,Height-2)));
    }

    protected override void Dispose(bool disposing)
    {
        base.Dispose(disposing);
        if(disposing)tip.Dispose();
    }
}

