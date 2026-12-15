using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Web.Script.Serialization;

internal enum CanvasPortSide { Input, Output }
internal enum CanvasItemKind { None, Node, Wire }

internal sealed class CanvasSelection
{
    internal readonly CanvasItemKind Kind;
    internal readonly uint Id;
    internal CanvasSelection(CanvasItemKind kind,uint id){Kind=kind;Id=id;}
}

internal sealed class CanvasPort
{
    internal readonly uint Node;
    internal readonly CanvasPortSide Side;
    internal readonly ushort Index;
    internal readonly bool Known,Diagnostic;
    internal readonly PointF At;
    internal CanvasPort(uint node,CanvasPortSide side,ushort index,bool known,bool diagnostic,PointF at)
    {Node=node;Side=side;Index=index;Known=known;Diagnostic=diagnostic;At=at;}
}

internal sealed class CanvasNode
{
    internal readonly uint Id;
    internal readonly int X,Y,Inputs,Outputs;
    internal readonly string Name,Kind,Unit,Args;
    internal CanvasNode(uint id,int x,int y,int ins,int outs,string name,string kind,string unit,string args)
    {Id=id;X=x;Y=y;Inputs=ins;Outputs=outs;Name=name;Kind=kind;Unit=unit;Args=args;}
}
internal sealed class CanvasWire
{
    internal readonly uint Id,From,To;
    internal readonly ushort Output,Input;
    internal CanvasWire(uint id,uint from,ushort output,uint to,ushort input)
    {Id=id;From=from;Output=output;To=to;Input=input;}
}
internal sealed class CanvasDiagnostic
{
    internal readonly string Message,TargetKind;
    internal readonly uint Target,PortNode;
    internal readonly CanvasPortSide Side;
    internal readonly ushort Index;
    internal readonly ReadOnlyCollection<uint> Related;
    internal CanvasDiagnostic(string message,string kind,uint target,uint node,CanvasPortSide side,ushort index,uint[] related)
    {Message=message;TargetKind=kind;Target=target;PortNode=node;Side=side;Index=index;Related=Array.AsReadOnly(related);}
}

// Decode only Rust's bounded snapshot response; no .canvas parser, compiler,
// implied port signatures, graph mutation or document recovery lives here.
internal sealed class CanvasScene
{
    internal const int MaxNodes=512,MaxWires=4096,CoordinateLimit=1000000;
    private const int SnapshotLimit=8*1024*1024;
    internal readonly ReadOnlyCollection<CanvasNode> Nodes;
    internal readonly ReadOnlyCollection<CanvasWire> Wires;
    internal readonly CanvasDiagnostic Diagnostic;

    private CanvasScene(CanvasNode[] nodes,CanvasWire[] wires,CanvasDiagnostic diagnostic)
    {Nodes=Array.AsReadOnly(nodes);Wires=Array.AsReadOnly(wires);Diagnostic=diagnostic;}

    internal static CanvasScene Decode(string json,string auxiliaryShapes=null)
    {
        if(String.IsNullOrEmpty(json)||json.Length>SnapshotLimit)
            throw new InvalidDataException("A bounded canvas snapshot is required.");
        try
        {
            // This receives a verified worker reply, not an untrusted file.
            var serializer=new JavaScriptSerializer{MaxJsonLength=SnapshotLimit,RecursionLimit=48};
            var obj=Object(serializer.DeserializeObject(json));
            var unique=new HashSet<uint>();var names=new HashSet<string>(StringComparer.Ordinal);
            var nodes=List(Field(obj,"nodes"),MaxNodes).Cast<object>().Select(value=>{
                var n=Object(value);uint id=Id(Field(n,"id"));string name=StringField(n,"name",8192,false);
                if(!unique.Add(id)||!names.Add(name))throw Invalid("duplicate node identity");
                return new CanvasNode(id,(int)Number(Field(n,"x"),-CoordinateLimit,CoordinateLimit),
                    (int)Number(Field(n,"y"),-CoordinateLimit,CoordinateLimit),(int)Number(Field(n,"inputs"),-1,65536),
                    (int)Number(Field(n,"outputs"),-1,65536),name,StringField(n,"kind",8192,false),
                    StringField(n,"unit",8192,false),StringField(n,"args",8192,true));
            }).ToArray();
            if(auxiliaryShapes!=null)nodes=BindShapes(serializer,auxiliaryShapes,nodes);
            var wireIds=new HashSet<uint>();
            var wires=List(Field(obj,"wires"),MaxWires).Cast<object>().Select(value=>{
                var w=Object(value);uint id=Id(Field(w,"id")),from=Id(Field(w,"from")),to=Id(Field(w,"to"));
                if(!wireIds.Add(id)||!unique.Contains(from)||!unique.Contains(to))throw Invalid("invalid wire identity or node");
                return new CanvasWire(id,from,Index(Field(w,"output")),to,Index(Field(w,"input")));
            }).ToArray();

            var error=Field(obj,"error");
            var target=Field(obj,"target");var port=Field(obj,"port");
            var related=List(Field(obj,"relatedWires"),MaxWires).Cast<object>().Select(Id).ToArray();
            if(related.Distinct().Count()!=related.Length)throw Invalid("duplicate related wire");
            if(error==null)
            {
                if(target!=null||port!=null||related.Length!=0)throw Invalid("diagnostic data without an error");
                return new CanvasScene(nodes,wires,null);
            }
            string message=CheckedString(error,65536,false),kind=null;
            uint affected=0,portNode=0;ushort index=0;CanvasPortSide side=CanvasPortSide.Input;
            if(target!=null)
            {
                var t=Object(target);kind=StringField(t,"kind",20,false);
                if(kind!="node"&&kind!="wire"&&kind!="time"&&kind!="solver")throw Invalid("unknown diagnostic target");
                affected=(uint)Number(Field(t,"id"),0,UInt32.MaxValue);
                bool idNeeded=kind=="node"||kind=="wire";
                if(idNeeded?affected==0:affected!=0)throw Invalid("diagnostic target id");
            }
            if(port!=null)
            {
                var p=Object(port);portNode=Id(Field(p,"node"));index=Index(Field(p,"index"));
                string direction=StringField(p,"side",10,false);
                if(direction!="input"&&direction!="output")throw Invalid("unknown port direction");
                side=direction=="input"?CanvasPortSide.Input:CanvasPortSide.Output;
            }
            return new CanvasScene(nodes,wires,new CanvasDiagnostic(message,kind,affected,portNode,side,index,related));
        }
        catch(ArgumentException){throw Invalid("bad JSON");}
        catch(InvalidOperationException){throw Invalid("bad or oversized JSON");}
    }
    // Optional same-document/revision Rust Block::new results. Caller
    // fences the async source; stable IDs and all known counts still must match.
    private static CanvasNode[] BindShapes(JavaScriptSerializer parser,string json,CanvasNode[] nodes)
    {
        if(json.Length==0||json.Length>SnapshotLimit)throw Invalid("invalid native port shape response limit");
        var map=Object(parser.DeserializeObject(json));
        if(map.Count!=2||Number(Field(map,"schema"),1,1)!=1)throw Invalid("unrecognized native port shape schema");
        var list=List(Field(map,"nodes"),MaxNodes);
        if(list.Count!=nodes.Length)throw Invalid("different node count in the native port shapes");
        var counts=new Dictionary<uint,Tuple<int,int>>();
        foreach(object item in list)
        {
            var shape=Object(item);
            if(shape.Count!=3)throw Invalid("invalid native port shape fields");
            uint id=Id(Field(shape,"id"));
            int ins=(int)Number(Field(shape,"inputs"),-1,65536),outs=(int)Number(Field(shape,"outputs"),-1,65536);
            if((ins<0)!=(outs<0)||counts.ContainsKey(id))throw Invalid("partial or duplicate native port shape");
            counts.Add(id,Tuple.Create(ins,outs));
        }
        return nodes.Select(node=>{
            Tuple<int,int> shape;
            if(!counts.TryGetValue(node.Id,out shape))throw Invalid("a native port shape describes a different stable node");
            if(node.Inputs>=0&&node.Inputs!=shape.Item1||node.Outputs>=0&&node.Outputs!=shape.Item2)
                throw Invalid("native shapes disagree with an authoritative snapshot count");
            return new CanvasNode(node.Id,node.X,node.Y,node.Inputs<0?shape.Item1:node.Inputs,
                node.Outputs<0?shape.Item2:node.Outputs,node.Name,node.Kind,node.Unit,node.Args);
        }).ToArray();
    }
    private static InvalidDataException Invalid(string reason){return new InvalidDataException("Invalid canvas snapshot: "+reason+".");}
    private static IDictionary<string,object> Object(object data)
    {
        var map=data as IDictionary<string,object>;if(map==null)throw Invalid("expected an object");return map;
    }
    private static IList List(object data,int limit)
    {
        var list=data as IList;if(list==null||list.Count>limit)throw Invalid("expected a bounded list");return list;
    }
    private static object Field(IDictionary<string,object> map,string key)
    {
        object item;if(!map.TryGetValue(key,out item))throw Invalid("missing "+key);return item;
    }
    private static long Number(object data,long min,long max)
    {
        if(!(data is int)&&!(data is long))throw Invalid("expected integer");
        long n=data is int?(int)data:(long)data;
        if(n<min||n>max)throw Invalid("integer outside limits");
        return n;
    }
    private static uint Id(object value){return (uint)Number(value,1,UInt32.MaxValue);}
    private static ushort Index(object value){return (ushort)Number(value,0,UInt16.MaxValue);}
    private static string CheckedString(object raw,int max,bool empty)
    {
        string s=raw as string;
        if(s==null||s.IndexOf('\0')>=0||s.Length>max||(!empty&&s.Length==0))throw Invalid("bounded text required");
        return s;
    }
    private static string StringField(IDictionary<string,object> map,string field,int max,bool empty)
    {return CheckedString(Field(map,field),max,empty);}
}

internal sealed class CanvasBlock
{
    internal const int MaxVisibleSlot=12,Width=138;
    internal readonly CanvasNode Node;
    internal readonly RectangleF Bounds,Padded;
    internal readonly ReadOnlyCollection<CanvasPort> Ports;
    internal CanvasBlock(CanvasNode node,HashSet<ushort> usedIn,HashSet<ushort> usedOut,CanvasDiagnostic d)
    {
        Node=node;
        var ins=Slots(node.Inputs,usedIn,d,node.Id,CanvasPortSide.Input);
        var outs=Slots(node.Outputs,usedOut,d,node.Id,CanvasPortSide.Output);
        int largest=Math.Max(ins.Count==0?-1:ins.Keys.Max(),outs.Count==0?-1:outs.Keys.Max());
        Bounds=new RectangleF(node.X,node.Y,Width,Math.Max(55,44+largest*10));
        Padded=RectangleF.Inflate(Bounds,8,8);
        var ports=new List<CanvasPort>(ins.Count+outs.Count);
        foreach(var s in new[]{CanvasPortSide.Input,CanvasPortSide.Output})
        foreach(var p in s==CanvasPortSide.Input?ins:outs)
        {
            int count=s==CanvasPortSide.Input?node.Inputs:node.Outputs;
            bool problem=d!=null&&d.PortNode==Node.Id&&d.Side==s&&d.Index==p.Value;
            // An aggregated tail is never a selectable high-index port.
            bool known=count>p.Value&&p.Value<=MaxVisibleSlot&&!(count>MaxVisibleSlot+1&&p.Value==MaxVisibleSlot);
            ports.Add(new CanvasPort(node.Id,s,p.Value,known,problem,Anchor(s,p.Value)));
        }
        Ports=ports.AsReadOnly();
    }

    private static SortedDictionary<int,ushort> Slots(int declared,HashSet<ushort> references,CanvasDiagnostic d,uint id,CanvasPortSide side)
    {
        var slot=new SortedDictionary<int,ushort>();
        for(ushort p=0;p<Math.Min(declared,MaxVisibleSlot+1);p++)slot.Add(p,p);
        if(declared>MaxVisibleSlot+1)slot[MaxVisibleSlot]=MaxVisibleSlot+1;
        foreach(ushort p in references.OrderBy(p=>p))
        {
            int bounded=Math.Min((int)p,MaxVisibleSlot);
            if(!slot.ContainsKey(bounded))slot.Add(bounded,p);
            else if(p>MaxVisibleSlot&&slot[bounded]==MaxVisibleSlot)slot[bounded]=p;
        }
        if(d!=null&&d.PortNode==id&&d.Side==side)slot[Math.Min((int)d.Index,MaxVisibleSlot)]=d.Index;
        return slot;
    }
    internal PointF Anchor(CanvasPortSide side,ushort port)
    {
        return new PointF(side==CanvasPortSide.Input?Bounds.Left:Bounds.Right,Bounds.Top+31+Math.Min(MaxVisibleSlot,(int)port)*10);
    }
}

internal sealed class CanvasRoute
{
    internal readonly CanvasWire Wire;
    internal readonly ReadOnlyCollection<PointF> Path;
    internal readonly RectangleF Bounds;
    internal readonly bool Limited;
    internal CanvasRoute(CanvasWire wire,PointF[] points,bool limited)
    {
        Wire=wire;Path=Array.AsReadOnly(points);Limited=limited;
        Bounds=RectangleF.FromLTRB(points.Min(p=>p.X),points.Min(p=>p.Y),points.Max(p=>p.X),points.Max(p=>p.Y));
    }
}

// Curves are visualization only. Try a middle bend and two outer lanes
// with bounded linear scans. Ports retain rightward entry even on feedback.
internal sealed class CanvasLayout
{
    internal readonly ReadOnlyCollection<CanvasBlock> Blocks;
    internal readonly ReadOnlyCollection<CanvasRoute> Routes;
    internal readonly RectangleF Extent;
    internal readonly CanvasScene Source;
    private readonly Dictionary<uint,CanvasBlock> byId;
    internal CanvasLayout(CanvasScene scene)
    {
        Source=scene;
        var ins=new Dictionary<uint,HashSet<ushort>>();
        var outs=new Dictionary<uint,HashSet<ushort>>();
        foreach(var n in scene.Nodes){ins[n.Id]=new HashSet<ushort>();outs[n.Id]=new HashSet<ushort>();}
        foreach(var w in scene.Wires){outs[w.From].Add(w.Output);ins[w.To].Add(w.Input);}
        var boxes=scene.Nodes.Select(n=>new CanvasBlock(n,ins[n.Id],outs[n.Id],scene.Diagnostic)).ToArray();
        byId=boxes.ToDictionary(x=>x.Node.Id);Blocks=Array.AsReadOnly(boxes);
        var top=boxes.OrderBy(b=>b.Padded.Top).ToArray();
        var bottom=boxes.OrderByDescending(b=>b.Padded.Bottom).ToArray();
        var routes=scene.Wires.Select(w=>Route(w,top,bottom)).ToArray();
        Routes=Array.AsReadOnly(routes);
        RectangleF ext=RectangleF.Empty;
        foreach(var b in boxes)ext=ext.IsEmpty?b.Bounds:RectangleF.Union(ext,b.Bounds);
        foreach(var route in routes)ext=RectangleF.Union(ext,route.Bounds);
        Extent=ext;
    }
    internal CanvasBlock Block(uint id)
    {CanvasBlock block;return byId.TryGetValue(id,out block)?block:null;}

    private CanvasRoute Route(CanvasWire w,CanvasBlock[] top,CanvasBlock[] bottom)
    {
        var a=byId[w.From];var b=byId[w.To];
        PointF p=a.Anchor(CanvasPortSide.Output,w.Output),q=b.Anchor(CanvasPortSide.Input,w.Input);
        float mid=(p.X+q.X)*.5f,s=p.X+16,t=q.X-16;
        if(q.X-p.X>=32)
        {
            var direct=Distinct(p,new PointF(mid,p.Y),new PointF(mid,q.Y),q);
            if(Clear(direct,a,b))return new CanvasRoute(w,direct,false);
        }
        float lo=Math.Min(s,t),hi=Math.Max(s,t);
        float down=Math.Max(a.Padded.Bottom,b.Padded.Bottom)+8,up=Math.Min(a.Padded.Top,b.Padded.Top)-8;
        foreach(var c in top)
        {
            var r=c.Padded;if(r.Top>down)break;
            if(r.Right>=lo&&r.Left<=hi&&r.Bottom>=down)down=r.Bottom+8;
        }
        foreach(var c in bottom)
        {
            var r=c.Padded;if(r.Bottom<up)break;
            if(r.Right>=lo&&r.Left<=hi&&r.Top<=up)up=r.Top-8;
        }
        var aa=Lane(p,q,s,t,up);var bb=Lane(p,q,s,t,down);
        bool upClear=Clear(aa,a,b),downClear=Clear(bb,a,b);
        bool shorter=p.Y+q.Y-up<down;
        return new CanvasRoute(w,(upClear||!downClear)&&(shorter||!downClear&&upClear)?aa:bb,!upClear&&!downClear);
    }

    private static PointF[] Lane(PointF p,PointF q,float a,float b,float y)
    {return Distinct(p,new PointF(a,p.Y),new PointF(a,y),new PointF(b,y),new PointF(b,q.Y),q);}
    private static PointF[] Distinct(params PointF[] points)
    {
        var path=new List<PointF>();
        foreach(var point in points)if(path.Count==0||path[path.Count-1]!=point)path.Add(point);
        return path.ToArray();
    }
    private bool Clear(PointF[] path,CanvasBlock source,CanvasBlock target)
    {
        for(int i=1;i<path.Length;i++)
        {
            var a=path[i-1];var b=path[i];
            foreach(var block in Blocks)
            {
                if((i==1&&block==source)||(i==path.Length-1&&block==target))continue;
                var r=block.Padded;
                if(Math.Min(a.X,b.X)<=r.Right&&Math.Max(a.X,b.X)>=r.Left&&
                   Math.Min(a.Y,b.Y)<=r.Bottom&&Math.Max(a.Y,b.Y)>=r.Top)return false;
            }
        }
        return true;
    }

    internal CanvasPort PickPort(PointF world,double scale,bool knownOnly,CanvasPortSide? side)
    {
        double nearest=6/scale;CanvasPort best=null;
        foreach(var block in Blocks)
        foreach(var port in block.Ports)
        {
            if(knownOnly&&!port.Known||side.HasValue&&port.Side!=side.Value)continue;
            double distance=Math.Max(Math.Abs(port.At.X-world.X),Math.Abs(port.At.Y-world.Y));
            if(distance<nearest){nearest=distance;best=port;}
        }
        return best;
    }

    internal CanvasSelection Hit(PointF world,double scale)
    {
        for(int i=Blocks.Count-1;i>=0;i--)if(Blocks[i].Bounds.Contains(world))
            return new CanvasSelection(CanvasItemKind.Node,Blocks[i].Node.Id);
        double closest=25/scale/scale;uint wire=0;
        for(int i=Routes.Count-1;i>=0;i--)
        for(int p=1;p<Routes[i].Path.Count;p++)
        {
            double distance=Segment2(world,Routes[i].Path[p-1],Routes[i].Path[p]);
            if(distance<closest){closest=distance;wire=Routes[i].Wire.Id;}
        }
        return new CanvasSelection(wire==0?CanvasItemKind.None:CanvasItemKind.Wire,wire);
    }

    private static double Segment2(PointF p,PointF a,PointF b)
    {
        double dx=b.X-a.X,dy=b.Y-a.Y,n=dx*dx+dy*dy;
        double t=n==0?0:Math.Min(1,Math.Max(0,((p.X-a.X)*dx+(p.Y-a.Y)*dy)/n));
        double x=p.X-a.X-dx*t,y=p.Y-a.Y-dy*t;
        return x*x+y*y;
    }
}

internal sealed class CanvasViewport
{
    internal const double MinZoom=.00001,MaxZoom=4;
    private const double CenterLimit=1000900;
    private double x,y,zoom=1;
    internal double Zoom {get{return zoom;}}
    private static double Clamp(double v,double a,double b){return Math.Max(a,Math.Min(b,v));}
    internal PointF World(PointF p,Size view)
    {return new PointF((float)(x+(p.X-view.Width*.5)/zoom),(float)(y+(p.Y-view.Height*.5)/zoom));}
    internal PointF Screen(PointF p,Size view)
    {return new PointF((float)((p.X-x)*zoom+view.Width*.5),(float)((p.Y-y)*zoom+view.Height*.5));}
    internal void Fit(RectangleF area,Size view)
    {
        if(area.IsEmpty){x=y=0;zoom=1;return;}
        x=area.Left+area.Width*.5;y=area.Top+area.Height*.5;
        zoom=Clamp(Math.Min(Math.Max(1,view.Width-48)/Math.Max(1,area.Width),
            Math.Max(1,view.Height-48)/Math.Max(1,area.Height)),MinZoom,MaxZoom);
    }
    internal void Pan(double dx,double dy)
    {x=Clamp(x-dx/zoom,-CenterLimit,CenterLimit);y=Clamp(y-dy/zoom,-CenterLimit,CenterLimit);}
    internal void ZoomAt(PointF pixel,Size view,double factor)
    {
        if(Double.IsNaN(factor)||Double.IsInfinity(factor)||factor<=0)return;
        double old=zoom;zoom=Clamp(old*factor,MinZoom,MaxZoom);
        double drift=1/old-1/zoom;
        x=Clamp(x+(pixel.X-view.Width*.5)*drift,-CenterLimit,CenterLimit);
        y=Clamp(y+(pixel.Y-view.Height*.5)*drift,-CenterLimit,CenterLimit);
    }
    internal static int WorldInteger(double value)
    {
        if(Double.IsNaN(value)||Double.IsInfinity(value))throw new ArgumentOutOfRangeException("value");
        return (int)Math.Round(Clamp(value,-CanvasScene.CoordinateLimit,CanvasScene.CoordinateLimit),
            MidpointRounding.AwayFromZero);
    }
}

