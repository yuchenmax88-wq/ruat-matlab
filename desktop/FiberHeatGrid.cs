using System;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Linq;

// Display-only coordinates. Midpoints are computed on normalized centers
// to avoid overflowing raw coordinates or rounding intermediate UTC values.
// Endpoints are clipped to the first and last actual sample coordinates.
internal sealed class FiberHeatAxis
{
    internal readonly ReadOnlyCollection<double> Samples,Centers,Edges;
    internal bool Singleton {get{return Samples.Count==1;}}
    private FiberHeatAxis(double[] raw,double[] centers,double[] edges)
    {Samples=Array.AsReadOnly(raw);Centers=Array.AsReadOnly(centers);Edges=Array.AsReadOnly(edges);}

    internal static FiberHeatAxis Create(double[] raw)
    {
        if(raw.Length==0)return null;
        for(int i=0;i<raw.Length;i++)
            if(Double.IsNaN(raw[i])||Double.IsInfinity(raw[i])||i>0&&raw[i]<=raw[i-1])return null;
        if(raw.Length==1)return new FiberHeatAxis(raw,new[]{.5},new[]{0d,1d});
        var centers=new double[raw.Length];var edges=new double[raw.Length+1];
        centers[raw.Length-1]=1;edges[raw.Length]=1;
        for(int i=1;i<raw.Length;i++)
        {
            if(i<raw.Length-1)centers[i]=SciencePlotPanel.Fraction(raw[i],raw[0],raw[raw.Length-1]);
            if(centers[i]<=centers[i-1])return null;
            edges[i]=centers[i-1]+(centers[i]-centers[i-1])*0.5;
            if(edges[i]<=edges[i-1]||edges[i]>=1)return null;
        }
        return new FiberHeatAxis(raw,centers,edges);
    }

    internal int[] PixelEdges(int origin,int length)
    {
        var pixels=new int[Edges.Count];
        for(int i=0;i<pixels.Length;i++)
            pixels[i]=origin+(int)Math.Round(length*Edges[i],MidpointRounding.AwayFromZero);
        return pixels;
    }
}

internal sealed class FiberHeatGrid
{
    internal const int MaxCells=8192;
    internal readonly SciencePreview Source;
    internal readonly FiberHeatAxis Time,Distance;
    internal readonly string Unit;
    internal readonly int Observed,Suspect,Estimated,Missing;
    internal readonly double? Low,High;
    private FiberHeatGrid(SciencePreview source,FiberHeatAxis time,FiberHeatAxis distance)
    {
        Source=source;Time=time;Distance=distance;Unit=source.Series[0].Unit;
        double lo=Double.PositiveInfinity,hi=Double.NegativeInfinity;
        foreach(var sensor in source.Series)
        foreach(var cell in sensor.LegacyCells)
        {
            switch(cell.Kind)
            {
                case LegacyCellKind.Observed:
                    Observed++;lo=Math.Min(lo,cell.Original.Value);hi=Math.Max(hi,cell.Original.Value);break;
                case LegacyCellKind.Suspect:Suspect++;break;
                case LegacyCellKind.Linear:Estimated++;break;
                case LegacyCellKind.Missing:Missing++;break;
            }
        }
        if(Observed>0){Low=lo;High=hi;}
    }
    internal static FiberHeatGrid From(SciencePreview source,out string failure)
    {
        failure=null;
        if(source==null||source.Legacy==null)return null;
        if((long)source.Rows*source.Series.Count>MaxCells)
        {failure="budget";return null;}
        if(source.Rows<=0||source.Series.Count<=0)
        {failure="geometry";return null;}
        var time=FiberHeatAxis.Create(source.Legacy.Observations.Select(o=>o.Time).ToArray());
        var distance=FiberHeatAxis.Create(source.Series.Select(s=>s.Distance.Value).ToArray());
        if(time==null||distance==null)
        {failure="geometry";return null;}
        return new FiberHeatGrid(source,time,distance);
    }

    internal LegacyCell Cell(int row,int time){return Source.Series[row].LegacyCells[time];}

    // A fixed dark-blue/teal/yellow ramp. Only observed values use it;
    // thresholds and opt-in estimates keep distinct nonnumeric patterns.
    internal static Color Ramp(double fraction)
    {
        var lo=fraction<=.5?Color.FromArgb(34,54,112):Color.FromArgb(24,132,139);
        var hi=fraction<=.5?Color.FromArgb(24,132,139):Color.FromArgb(248,220,112);
        double t=fraction<=.5?2*fraction:2*(fraction-.5);
        return Color.FromArgb((int)Math.Round(lo.R+(hi.R-lo.R)*t),(int)Math.Round(lo.G+(hi.G-lo.G)*t),
            (int)Math.Round(lo.B+(hi.B-lo.B)*t));
    }

    internal Color ValueColor(double v)
    {
        return Ramp(Low==High?.5:SciencePlotPanel.Fraction(v,Low.Value,High.Value));
    }
}

internal sealed class FiberHeatFrame
{
    internal readonly FiberHeatGrid Grid;
    internal readonly Rectangle Box;
    private readonly int[] x,fromBottom;
    internal readonly int VisibleCells;

    internal FiberHeatFrame(FiberHeatGrid grid,Rectangle box)
    {
        Grid=grid;Box=box;
        x=grid.Time.PixelEdges(box.Left,box.Width);
        fromBottom=grid.Distance.PixelEdges(0,box.Height);
        int visibleTime=0,visibleDistance=0;
        for(int i=1;i<x.Length;i++)if(x[i]>x[i-1])visibleTime++;
        for(int i=1;i<fromBottom.Length;i++)if(fromBottom[i]>fromBottom[i-1])visibleDistance++;
        VisibleCells=visibleTime*visibleDistance;
    }

    internal Rectangle Cell(int row,int time)
    {
        return Rectangle.FromLTRB(x[time],Box.Bottom-fromBottom[row+1],x[time+1],Box.Bottom-fromBottom[row]);
    }

    // Screen pixels are half-open: shared edges belong to the cell on the
    // right and, for distance, the lower screen cell at the boundary.
    // Empty pixel slots are never hit or given an invented display width.
    private static int Find(int[] edges,int value)
    {
        int lo=0,hi=edges.Length;
        while(lo<hi)
        {
            int m=lo+(hi-lo)/2;
            if(edges[m]<=value)lo=m+1;else hi=m;
        }
        return lo-1;
    }

    internal bool TryPick(Point point,out int row,out int time)
    {
        row=time=-1;
        if(!Box.Contains(point))return false;
        time=Find(x,point.X);
        row=Find(fromBottom,Box.Bottom-1-point.Y);
        return true;
    }

    internal int TimeTick(int i){return Box.Left+(int)Math.Round(Grid.Time.Centers[i]*Box.Width);}
    internal int DistanceTick(int i){return Box.Bottom-(int)Math.Round(Grid.Distance.Centers[i]*Box.Height);}
}

