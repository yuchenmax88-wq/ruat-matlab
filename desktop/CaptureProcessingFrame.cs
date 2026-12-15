using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

internal sealed class CaptureProcessingFrame
{
    internal const string FitMethod="centered_scaled_linear_qr",SmoothMethod="centered_full_count_window_mean";
    internal readonly string Capture,Unit,Summary;
    internal readonly int Row,Observed,Missing,Suspect,Outside,Segments,Width;
    internal readonly double First,Last;
    internal readonly double? Gap,Slope,Rmse,RSquared;
    internal readonly string SlopeKind;
    internal readonly SciencePoint[] Smooth;
    internal readonly CapturedCenter[] Details;

    private CaptureProcessingFrame(string capture,string unit,int row,double first,double last,double? gap,int observed,int missing,
        int suspect,int outside,int segments,int width,string slopeKind,double? slope,double? rmse,double? r2,SciencePoint[] smooth,CapturedCenter[] details)
    {
        Capture=capture;Unit=unit;Row=row;First=first;Last=last;Gap=gap;Observed=observed;Missing=missing;Suspect=suspect;
        Outside=outside;Segments=segments;Width=width;SlopeKind=slopeKind;Slope=slope;Rmse=rmse;RSquared=r2;Smooth=smooth;Details=details;
        var culture=CultureInfo.InvariantCulture;
        string count=String.Format(culture,"row {0} [ {1} ] · {2} observed · {3} missing · {4} suspect · {5} outside · {6} segment(s)",
            Row,Unit,Observed,Missing,Suspect,Outside,Segments);
        if(width==0)
            Summary=count+" · slope "+(Slope.HasValue?Slope.Value.ToString("G12",culture)+" Δ["+Unit+"]/s":slopeKind)+
                " · RMSE "+(Rmse.HasValue?Rmse.Value.ToString("G8",culture):"unresolved")+
                " · R² "+(RSquared.HasValue?RSquared.Value.ToString("G8",culture):"undefined")+
                " · fit summary only; no extrapolated sample.";
        else
            Summary=count+" · "+Smooth.Length.ToString(culture)+" centers · "+width.ToString(culture)+
                " points per full window. Derived markers are not observations.";
    }

    private static void Need(bool ok)
    {
        if(!ok)throw new InvalidDataException("Native processing output does not match the frozen physical row and request.");
    }

    private static bool Same(double a,double b)
    {
        return BitConverter.DoubleToInt64Bits(a)==BitConverter.DoubleToInt64Bits(b);
    }

    private static double? OptionalBits(object value){return value==null?(double?)null:SciencePreview.Value(value);}
    private static int Count(IDictionary<string,object> raw,string key,int max){return SciencePreview.Count(raw[key],0,max);}
    private static int Column(object raw,int n){return SciencePreview.Count(raw,2,n+1);}
    private static string Kind(LegacyCell cell)
    {
        if(cell.Kind==LegacyCellKind.Linear)return "missing_display_only";
        if(cell.Kind==LegacyCellKind.Suspect)return "suspect";
        return cell.Original.HasValue?"observed":"missing";
    }

    private static int SampleKey(object raw,int row,LegacyCell[] cells)
    {
        var fields=JsonView.List(raw);
        Need(fields.Count==3&&Object.Equals(fields[0],row));
        int column=Column(fields[1],cells.Length);
        Need(Same(SciencePreview.Value(fields[2]),cells[column-2].Observation.Time));
        return column;
    }

    internal static CaptureProcessingFrame Decode(string text,string nonce,SciencePreview snapshot,int index,bool smooth,
        double start,double end,double? gap,int width)
    {
        Need(!String.IsNullOrEmpty(text)&&text.Length<=512*1024&&snapshot!=null&&snapshot.Utc&&snapshot.Legacy!=null&&
            !String.IsNullOrEmpty(snapshot.ArchiveCaptureDigest)&&index>=0&&index<snapshot.Series.Count);
        var body=JsonView.Map(JsonView.Parse(text));
        var series=snapshot.Series[index];
        int n=series.LegacyCells.Length,row=series.SourceRow.Value;
        var capGap=OptionalBits(body["max_gap"]);
        Need(n>0&&n<=512&&Object.Equals(body["schema"],1)&&Object.Equals(body["operation"],"science-project-process")&&
            Object.Equals(body["status"],"computed")&&Object.Equals(body["nonce"],nonce)&&Object.Equals(body["row"],row)&&
            Object.Equals(body["method"],smooth?SmoothMethod:FitMethod)&&Object.Equals(body["time_axis"],"utc_unix_seconds")&&
            Object.Equals(body["unit"],series.Unit)&&Same(SciencePreview.Value(body["distance_m"]),series.Distance.Value)&&
            Same(SciencePreview.Value(body["start"]),start)&&Same(SciencePreview.Value(body["end"]),end)&&
            capGap.HasValue==gap.HasValue&&(!gap.HasValue||Same(capGap.Value,gap.Value)));
        var records=JsonView.List(body["raw"]);
        Need(records.Count==n);
        var accepted=new List<int>();
        int outside=0,observed=0,suspect=0,missing=0;
        for(int i=0;i<n;i++)
        {
            var rec=JsonView.List(records[i]); var cell=series.LegacyCells[i];
            Need(rec.Count==5&&Object.Equals(rec[0],cell.Observation.Column)&&Object.Equals(rec[2],Kind(cell)));
            double time=SciencePreview.Value(rec[1]);
            Need(Same(time,cell.Observation.Time));
            var raw=OptionalBits(rec[3]);
            Need(raw.HasValue==cell.Original.HasValue&&(!raw.HasValue||Same(raw.Value,cell.Original.Value)));
            bool inside=start<=time&&time<=end;
            Need(Object.Equals(rec[4],inside));
            if(!inside){outside++;continue;}
            if(cell.Kind==LegacyCellKind.Suspect)suspect++;
            else if(!cell.Original.HasValue)missing++;
            else{observed++;accepted.Add(i+2);}
        }
        var counts=JsonView.Map(body["counts"]);
        int segmentCount=Count(counts,"segments",n);
        Need(Count(counts,"source",n)==n&&Count(counts,"outside",n)==outside&&Count(counts,"observed",n)==observed&&
            Count(counts,"suspect",n)==suspect&&Count(counts,"missing",n)==missing&&Count(counts,"derived",n)==0);
        var segments=JsonView.List(body["segments"]);
        Need(segments.Count==segmentCount);
        // Recompute only the membership/identity of contiguous spans to
        // reject a malformed reply; do not compute its numerical results.
        var groups=new List<int[]>();
        int from=-1,previous=-1,gapSplits=0;
        foreach(int col in accepted)
        {
            bool separated=previous>=0&&(col!=previous+1||
                gap.HasValue&&series.LegacyCells[col-2].Observation.Time-series.LegacyCells[previous-2].Observation.Time>gap.Value);
            if(separated)
            {
                if(col==previous+1)gapSplits++;
                groups.Add(new[]{from,previous});
                from=-1;
            }
            if(from<0)from=col;
            previous=col;
        }
        if(from>=0)groups.Add(new[]{from,previous});
        Need(groups.Count==segmentCount&&Count(counts,"gap_splits",n)==gapSplits);
        for(int i=0;i<segments.Count;i++)
        {
            var entry=JsonView.List(segments[i]);
            Need(entry.Count==3&&SampleKey(entry[0],row,series.LegacyCells)==groups[i][0]&&
                SampleKey(entry[1],row,series.LegacyCells)==groups[i][1]&&Object.Equals(entry[2],groups[i][1]-groups[i][0]+1));
        }
        var markers=new List<SciencePoint>();
        var details=new List<CapturedCenter>();
        string slopeKind=null;double? slope=null,rmse=null,r2=null;
        if(!smooth)
        {
            var fit=JsonView.Map(body["fit"]);
            var used=JsonView.List(fit["used"]);
            Need(used.Count==accepted.Count);
            for(int i=0;i<used.Count;i++)Need(Object.Equals(used[i],accepted[i]));
            slopeKind=(string)fit["slope_kind"];slope=OptionalBits(fit["slope"]);rmse=OptionalBits(fit["rmse"]);
            r2=OptionalBits(fit["r_squared"]);
            Need((slopeKind=="resolved"&&slope.HasValue||slopeKind=="constant_record"&&slope==0||
                slopeKind=="below_roundoff"&&!slope.HasValue)&&(!rmse.HasValue||rmse.Value>=0));
        }
        else
        {
            Need(Object.Equals(body["width"],width)&&width>=3&&(width&1)==1);
            var derived=JsonView.List(body["smooth"]);int found=0;
            for(int g=0;g<groups.Count;g++)
            {
                int half=width/2;
                for(int midpoint=groups[g][0]+half;midpoint<=groups[g][1]-half;midpoint++)
                {
                    Need(found<derived.Count);
                    var cell=JsonView.List(derived[found++]);int lo=midpoint-half,hi=midpoint+half;
                    Need(cell.Count==9&&Object.Equals(cell[0],g)&&Object.Equals(cell[1],lo)&&
                        Object.Equals(cell[2],midpoint)&&Object.Equals(cell[3],hi));
                    double time=SciencePreview.Value(cell[5]);
                    Need(Same(SciencePreview.Value(cell[4]),series.LegacyCells[lo-2].Observation.Time)&&
                         Same(time,series.LegacyCells[midpoint-2].Observation.Time)&&
                         Same(SciencePreview.Value(cell[6]),series.LegacyCells[hi-2].Observation.Time));
                    string precision=cell[8] as string;
                    Need(precision=="constant_record"||precision=="resolved"||precision=="rounded"||precision=="exact_sum");
                    var reading=SciencePreview.Value(cell[7]);
                    markers.Add(new SciencePoint(time,reading));
                    details.Add(new CapturedCenter(g,lo,midpoint,hi,SciencePreview.Value(cell[4]),time,
                        SciencePreview.Value(cell[6]),reading,precision));
                }
            }
            Need(found==derived.Count);
        }
        return new CaptureProcessingFrame(snapshot.ArchiveCaptureDigest,series.Unit,row,start,end,gap,observed,missing,suspect,
            outside,segmentCount,smooth?width:0,slopeKind,slope,rmse,r2,markers.ToArray(),details.ToArray());
    }
}
