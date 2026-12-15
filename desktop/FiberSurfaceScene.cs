using System;
using System.Collections.Generic;
using System.Linq;
using System.Drawing;

// A bounded view of the already validated, frozen Rust result. Only camera
// coordinates are computed here; no sample, interpolation, or unit is inferred.
internal sealed class FiberSurfaceVertex
{
    internal readonly int Sensor,Observation;
    internal readonly ScienceSeries Series;
    internal readonly LegacyCell Cell;
    internal readonly double X,Y,Z;
    internal FiberSurfaceVertex(int sensor,int observation,ScienceSeries series,LegacyCell cell,double x,double y,double z)
    {Sensor=sensor;Observation=observation;Series=series;Cell=cell;X=x;Y=y;Z=z;}
}

internal sealed class FiberSurfaceTriangle
{
    internal readonly int A,B,C;
    internal FiberSurfaceTriangle(int a,int b,int c){A=a;B=b;C=c;}
}

internal enum FiberDrawMode { Surface, Curve, Scatter, Wireframe }

internal sealed class FiberSurfaceEdge
{
    internal readonly int A,B;
    internal FiberSurfaceEdge(int a,int b){A=a;B=b;}
}

internal sealed class FiberSurfaceCamera
{
    internal double Azimuth,Elevation,Zoom;
    internal FiberSurfaceCamera(){Reset();}
    internal void Reset(){Azimuth=-0.62;Elevation=0.54;Zoom=1;}
    internal void Turn(double azimuth,double elevation)
    {
        Azimuth=Math.IEEERemainder(Azimuth+azimuth,2*Math.PI);
        Elevation=Math.Max(0.15,Math.Min(1.35,Elevation+elevation));
    }
    internal void Magnify(double factor){Zoom=Math.Max(0.55,Math.Min(2.6,Zoom*factor));}
}

internal struct FiberScreenPoint
{
    internal readonly PointF Pixel;
    internal readonly double Depth;
    internal FiberScreenPoint(float x,float y,double depth){Pixel=new PointF(x,y);Depth=depth;}
}

internal sealed class FiberCameraTransform
{
    private readonly double cy,sy,cp,sp,scale,cx,centerY;
    internal FiberCameraTransform(Rectangle plot,FiberSurfaceCamera camera)
    {
        cy=Math.Cos(camera.Azimuth);sy=Math.Sin(camera.Azimuth);
        cp=Math.Cos(camera.Elevation);sp=Math.Sin(camera.Elevation);
        cx=plot.Left+0.5*plot.Width;centerY=plot.Top+0.5*plot.Height;
        scale=Math.Min(plot.Width,plot.Height)*0.275*camera.Zoom;
    }
    internal FiberScreenPoint Project(double x,double y,double z)
    {
        double horizontal=x*cy-y*sy;
        double receding=x*sy+y*cy;
        double vertical=z*cp-receding*sp;
        return new FiberScreenPoint((float)(cx+horizontal*scale),(float)(centerY-vertical*scale),receding*cp+z*sp);
    }
}

internal sealed class FiberSurfaceScene
{
    internal const int MaxCells=8192,MaxTriangles=16384;
    internal readonly SciencePreview Source;
    internal readonly int ObservationCount,SensorCount;
    internal readonly double MinDistance,MaxDistance,MinValue,MaxValue;
    internal readonly bool HasValues;
    internal readonly string Unit;
    internal readonly FiberSurfaceVertex[] Vertices;
    internal readonly List<FiberSurfaceTriangle> Faces=new List<FiberSurfaceTriangle>();
    internal int Observed,Suspect,Estimated,Missing;
    private IList<FiberSurfaceEdge> wireEdges;

    internal static bool Supports(SciencePreview view)
    {
        return view!=null&&view.Legacy!=null&&view.Rows>0&&view.Series.Count>0&&
            (long)view.Rows*view.Series.Count<=MaxCells;
    }

    internal static double Normalize(double value,double low,double high)
    {
        if(low==high)return 0;
        double span=high-low;
        double ratio=Double.IsInfinity(span)?(value*0.5-low*0.5)/(high*0.5-low*0.5):(value-low)/span;
        return 2.0*ratio-1.0;
    }

    internal FiberSurfaceScene(SciencePreview view)
    {
        if(!Supports(view))throw new InvalidOperationException("3D needs a validated legacy snapshot of at most 8192 cells.");
        Source=view;ObservationCount=view.Rows;SensorCount=view.Series.Count;Unit=view.Series[0].Unit;
        MinDistance=view.Series[0].Distance.Value;MaxDistance=view.Series[SensorCount-1].Distance.Value;
        double min=Double.PositiveInfinity,max=Double.NegativeInfinity;
        foreach(var sensor in view.Series)
        {
            if(!sensor.Distance.HasValue||sensor.Unit!=Unit||sensor.LegacyCells==null||sensor.LegacyCells.Length!=ObservationCount)
                throw new InvalidOperationException("The surface needs one common unit and a complete source grid.");
            foreach(var cell in sensor.LegacyCells)
            {
                if(cell.Value.HasValue){min=Math.Min(min,cell.Value.Value);max=Math.Max(max,cell.Value.Value);}
                switch(cell.Kind)
                {
                    case LegacyCellKind.Observed:Observed++;break;
                    case LegacyCellKind.Suspect:Suspect++;break;
                    case LegacyCellKind.Linear:Estimated++;break;
                    case LegacyCellKind.Missing:Missing++;break;
                }
            }
        }
        HasValues=min<=max;MinValue=HasValues?min:0;MaxValue=HasValues?max:0;
        Vertices=new FiberSurfaceVertex[SensorCount*ObservationCount];
        for(int sensor=0;sensor<SensorCount;sensor++)
        {
            var series=view.Series[sensor];double y=Normalize(series.Distance.Value,MinDistance,MaxDistance);
            for(int observation=0;observation<ObservationCount;observation++)
            {
                var cell=series.LegacyCells[observation];
                double x=Normalize(cell.Observation.Time,view.First,view.Last);
                // Without a reading this is a floor marker, not a height.
                double z=cell.Value.HasValue?Normalize(cell.Value.Value,MinValue,MaxValue):-1;
                Vertices[Index(sensor,observation)]=new FiberSurfaceVertex(sensor,observation,series,cell,x,y,z);
            }
        }
        for(int sensor=0;sensor<SensorCount-1;sensor++)
        for(int observation=0;observation<ObservationCount-1;observation++)
        {
            int a=Index(sensor,observation),b=Index(sensor,observation+1);
            int c=Index(sensor+1,observation),d=Index(sensor+1,observation+1);
            if(!Real(a)||!Real(b)||!Real(c)||!Real(d))continue;
            Faces.Add(new FiberSurfaceTriangle(a,b,c));
            Faces.Add(new FiberSurfaceTriangle(c,b,d));
        }
        if(Faces.Count>MaxTriangles)throw new InvalidOperationException("3D geometry exceeds its triangle budget.");
    }

    internal IList<FiberSurfaceEdge> Edges(FiberDrawMode mode,int sensor)
    {
        if(mode==FiberDrawMode.Wireframe&&wireEdges!=null)return wireEdges;
        var edges=new List<FiberSurfaceEdge>();
        if(mode==FiberDrawMode.Curve&&sensor>=0&&sensor<SensorCount)
        {
            for(int o=0;o+1<ObservationCount;o++)
            {
                int a=Index(sensor,o),b=a+1;
                if(Real(a)&&Real(b))edges.Add(new FiberSurfaceEdge(a,b));
            }
        }
        else if(mode==FiberDrawMode.Wireframe)
        {
            // Complete observed quads only. Grid wires are physical shared
            // borders, not the B-C face diagonals. Canonical edge order.
            var seen=new HashSet<long>();
            Action<int,int> add=(a,b)=>{
                if(seen.Add((long)a*MaxCells+b))edges.Add(new FiberSurfaceEdge(a,b));
            };
            for(int row=0;row+1<SensorCount;row++)
            for(int col=0;col+1<ObservationCount;col++)
            {
                int a=Index(row,col),b=a+1,c=a+ObservationCount,d=c+1;
                if(!Real(a)||!Real(b)||!Real(c)||!Real(d))continue;
                add(a,b);add(a,c);add(b,d);add(c,d);
            }
            if(edges.Count>2*MaxCells)throw new InvalidOperationException("3D wireframe exceeds its edge budget.");
        }
        var stable=edges.AsReadOnly();
        if(mode==FiberDrawMode.Wireframe)wireEdges=stable;
        return stable;
    }

    private bool Real(int i){return Vertices[i].Cell.Kind==LegacyCellKind.Observed;}
    internal int Index(int sensor,int observation){return sensor*ObservationCount+observation;}
}

internal sealed class FiberSurfaceFrame
{
    internal readonly FiberSurfaceScene Scene;
    internal readonly Rectangle Plot;
    internal readonly FiberCameraTransform Transform;
    internal readonly FiberScreenPoint[] Points;
    internal readonly List<int> BackToFront=new List<int>();
    internal readonly FiberDrawMode Mode;
    internal readonly IList<FiberSurfaceEdge> Edges;
    private readonly bool[] wireVertices;
    private const int PickLimit=32;

    internal FiberSurfaceFrame(FiberSurfaceScene scene,Rectangle plot,FiberSurfaceCamera camera,
        FiberDrawMode mode=FiberDrawMode.Surface,int sensor=0)
    {
        Scene=scene;Plot=plot;Transform=new FiberCameraTransform(plot,camera);Mode=mode;
        Points=new FiberScreenPoint[scene.Vertices.Length];
        var edges=scene.Edges(mode,sensor);
        if(mode==FiberDrawMode.Wireframe)
        {
            wireVertices=new bool[Points.Length];
            foreach(var edge in edges)wireVertices[edge.A]=wireVertices[edge.B]=true;
        }
        int faces=mode==FiberDrawMode.Surface?scene.Faces.Count:0;
        var depth=new double[Points.Length+faces];
        for(int i=0;i<Points.Length;i++)
        {
            var v=scene.Vertices[i];Points[i]=Transform.Project(v.X,v.Y,v.Z);
            depth[i]=Points[i].Depth;
            if(mode==FiberDrawMode.Curve?v.Sensor==sensor:wireVertices==null||wireVertices[i])BackToFront.Add(i);
        }
        Edges=edges.Count==0?edges:Array.AsReadOnly(edges.OrderBy(x=>depth[x.A]+depth[x.B]).ThenBy(x=>x.A).ThenBy(x=>x.B).ToArray());
        for(int i=0;i<faces;i++)
        {
            var f=scene.Faces[i];
            depth[Points.Length+i]=(Points[f.A].Depth+Points[f.B].Depth+Points[f.C].Depth)/3;
            BackToFront.Add(Points.Length+i);
        }
        BackToFront.Sort((a,b)=>{
            int order=depth[a].CompareTo(depth[b]);
            if(order!=0)return order;
            return b.CompareTo(a); // At a tie draw faces before sample markers.
        });
    }

    internal bool Occluded(int vertex)
    {
        if(Mode!=FiberDrawMode.Surface)return false;
        var point=Points[vertex];
        foreach(var f in Scene.Faces)
        {
            if(f.A==vertex||f.B==vertex||f.C==vertex)continue;
            var a=Points[f.A];var b=Points[f.B];var c=Points[f.C];
            double px=point.Pixel.X,py=point.Pixel.Y;
            if(px<Math.Min(a.Pixel.X,Math.Min(b.Pixel.X,c.Pixel.X))||px>Math.Max(a.Pixel.X,Math.Max(b.Pixel.X,c.Pixel.X))||
                py<Math.Min(a.Pixel.Y,Math.Min(b.Pixel.Y,c.Pixel.Y))||py>Math.Max(a.Pixel.Y,Math.Max(b.Pixel.Y,c.Pixel.Y)))continue;
            double bx=b.Pixel.X-a.Pixel.X,by=b.Pixel.Y-a.Pixel.Y,cx=c.Pixel.X-a.Pixel.X,cy=c.Pixel.Y-a.Pixel.Y;
            double dx=px-a.Pixel.X,dy=py-a.Pixel.Y,det=bx*cy-by*cx;
            if(Math.Abs(det)<1e-8)continue;
            double u=(dx*cy-dy*cx)/det,v=(bx*dy-by*dx)/det;
            if(u>=-1e-7&&v>=-1e-7&&u+v<=1.0000001&&a.Depth+u*(b.Depth-a.Depth)+v*(c.Depth-a.Depth)>point.Depth+1e-5)
                return true;
        }
        return false;
    }

    internal int Pick(Point where)
    {
        bool surface=Mode==FiberDrawMode.Surface;
        if(surface?!Plot.Contains(where):where.X<Plot.Left||where.X>Plot.Right||where.Y<Plot.Top||where.Y>Plot.Bottom)return -1;
        var nearby=new List<KeyValuePair<int,double>>();
        foreach(int i in BackToFront)
        {
            if(i>=Points.Length)continue;
            var p=Points[i].Pixel;
            if(surface?!Plot.Contains((int)Math.Floor(p.X),(int)Math.Floor(p.Y)):
                p.X<Plot.Left||p.X>Plot.Right||p.Y<Plot.Top||p.Y>Plot.Bottom)continue;
            double dx=p.X-where.X,dy=p.Y-where.Y,distance=dx*dx+dy*dy;
            if(distance<=81)nearby.Add(new KeyValuePair<int,double>(i,distance));
        }
        nearby.Sort((a,b)=>{
            int closest=a.Value.CompareTo(b.Value);
            if(closest!=0)return closest;
            int near=Points[b.Key].Depth.CompareTo(Points[a.Key].Depth);
            return near!=0?near:a.Key.CompareTo(b.Key);
        });
        for(int i=0;i<nearby.Count&&i<PickLimit;i++)
            if(!Occluded(nearby[i].Key))return nearby[i].Key;
        return -1;
    }
}
