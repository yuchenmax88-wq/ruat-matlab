using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.Text;

internal sealed class FiberContourPoint
{
    internal readonly int A,B;
    internal readonly double Fraction,X,Y;
    internal FiberContourPoint(int a,int b,double f,double x,double y){A=a;B=b;Fraction=f;X=x;Y=y;}
}

internal sealed class FiberContourSegment
{
    internal readonly int Row,Column,Path;
    internal readonly FiberContourPoint First,Last;
    internal FiberContourSegment(int row,int column,int path,FiberContourPoint first,FiberContourPoint last)
    {Row=row;Column=column;Path=path;First=first;Last=last;}
}

internal sealed class FiberContourSnapshot
{
    internal readonly FiberHeatGrid Grid;
    internal readonly double Level;
    internal readonly int Eligible,Masked,Plateau,Paths;
    internal readonly ReadOnlyCollection<FiberContourSegment> Segments;
    internal int NX {get{return Grid.Time.Samples.Count;}}
    internal int NY {get{return Grid.Distance.Samples.Count;}}

    internal static string Input(FiberHeatGrid grid)
    {
        int nx=grid.Time.Samples.Count,ny=grid.Distance.Samples.Count;
        if(nx<2||ny<2||(long)nx*ny>FiberHeatGrid.MaxCells)
            throw new InvalidDataException("Contour needs a frozen grid of at least 2 × 2 and at most 8192 source cells.");
        var s=new StringBuilder(17*(nx*ny+nx+ny)+48);
        s.Append("ruat-fiber-contour/1 ").Append(nx.ToString(CultureInfo.InvariantCulture)).Append(' ')
            .Append(ny.ToString(CultureInfo.InvariantCulture)).Append('\n');
        foreach(double v in grid.Time.Samples)s.Append(NarrowPlotExport.Bits(v)).Append(' ');
        s.Append('\n');
        foreach(double v in grid.Distance.Samples)s.Append(NarrowPlotExport.Bits(v)).Append(' ');
        s.Append('\n');
        for(int row=0;row<ny;row++)
        {
            for(int col=0;col<nx;col++)
            {
                var c=grid.Cell(row,col);
                s.Append(c.Kind==LegacyCellKind.Observed?NarrowPlotExport.Bits(c.Original.Value):"-").Append(' ');
            }
            s.Append('\n');
        }
        return s.ToString();
    }

    internal static bool QuadObserved(FiberHeatGrid g,int r,int c)
    {
        return g.Cell(r,c).Kind==LegacyCellKind.Observed&&g.Cell(r,c+1).Kind==LegacyCellKind.Observed&&
            g.Cell(r+1,c).Kind==LegacyCellKind.Observed&&g.Cell(r+1,c+1).Kind==LegacyCellKind.Observed;
    }

    internal FiberContourSnapshot(FiberHeatGrid grid,string requested,IDictionary<string,object> raw)
    {
        Grid=grid;
        if(!Object.Equals(raw["schema"],"ruat-fiber-contour/1")||!Object.Equals(raw["method"],"fixed_a_d_triangles")||
            !Object.Equals(raw["status"],"computed")||!Object.Equals(raw["request"],requested)||
            !Object.Equals(raw["nx"],NX)||!Object.Equals(raw["ny"],NY))
            throw new InvalidDataException("Contour reply does not match the frozen grid shape, level request and interpolation policy.");
        Level=SciencePreview.Value(raw["level"]);
        int total=(NX-1)*(NY-1);
        Eligible=SciencePreview.Count(raw["eligible"],0,total);Masked=SciencePreview.Count(raw["masked"],0,total);
        Plateau=SciencePreview.Count(raw["plateau_triangles"],0,2*Eligible);
        int expected=0;
        for(int r=0;r<NY-1;r++)
        for(int c=0;c<NX-1;c++)if(QuadObserved(Grid,r,c))expected++;
        if(expected!=Eligible||Masked!=total-Eligible)
            throw new InvalidDataException("Contour quad masks do not match the original source.");
        var list=JsonView.List(raw["segments"]);
        if(list.Count>2*Eligible-Plateau)throw new InvalidDataException("Contour segment budget exceeded.");
        Paths=SciencePreview.Count(raw["paths"],list.Count==0?0:1,list.Count);
        var used=new bool[Paths];var copy=new FiberContourSegment[list.Count];
        for(int i=0;i<copy.Length;i++)
        {
            var s=JsonView.List(list[i]);
            if(s.Count!=5)throw new InvalidDataException("Malformed contour segment.");
            int r=SciencePreview.Count(s[0],0,NY-2),c=SciencePreview.Count(s[1],0,NX-2),p=SciencePreview.Count(s[2],0,Paths-1);
            if(!QuadObserved(Grid,r,c))throw new InvalidDataException("A contour segment crossed unobserved quad corners.");
            int a=r*NX+c;
            var first=Point(s[3],a);var last=Point(s[4],a);
            if(first.X==last.X&&first.Y==last.Y)throw new InvalidDataException("Degenerate contour segment.");
            used[p]=true;copy[i]=new FiberContourSegment(r,c,p,first,last);
        }
        foreach(bool p in used)if(!p)throw new InvalidDataException("Invalid contour path identities.");
        Segments=Array.AsReadOnly(copy);
    }

    private FiberContourPoint Point(object raw,int a)
    {
        var p=JsonView.List(raw);
        if(p.Count!=5)throw new InvalidDataException("Malformed contour endpoint.");
        int b=a+1,c=a+NX,d=c+1;
        int u=SciencePreview.Count(p[0],a,d),v=SciencePreview.Count(p[1],u,d);
        if(u!=a&&u!=b&&u!=c&&u!=d||v!=a&&v!=b&&v!=c&&v!=d||u==b&&v==c)
            throw new InvalidDataException("A contour endpoint is not on a supported source triangle.");
        double f=SciencePreview.Value(p[2]),x=SciencePreview.Value(p[3]),y=SciencePreview.Value(p[4]);
        double uv=Grid.Cell(u/NX,u%NX).Original.Value,vv=Grid.Cell(v/NX,v%NX).Original.Value;
        bool valid=u==v?f==0&&uv==Level:f>0&&f<1&&Math.Min(uv,vv)<Level&&Level<Math.Max(uv,vv);
        double ax=Grid.Time.Centers[u%NX],bx=Grid.Time.Centers[v%NX],ay=Grid.Distance.Centers[u/NX],by=Grid.Distance.Centers[v/NX];
        if(!valid||x<0||x>1||y<0||y>1||Math.Abs(x-(ax+(bx-ax)*f))>5e-15||Math.Abs(y-(ay+(by-ay)*f))>5e-15)
            throw new InvalidDataException("Invalid contour endpoint interpolation coordinates.");
        return new FiberContourPoint(u,v,f,x,y);
    }
}

