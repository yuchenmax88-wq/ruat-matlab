using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

internal sealed class OriginalSeriesSample
{
    internal int Row,TimeColumn,ValueColumn;
    internal double Time;
    internal double? Value;
    internal string TimeSource,OriginalTime,OriginalValue;
}

internal sealed class OriginalSeriesFrame
{
    internal readonly SeriesInputSnapshot Input;
    internal readonly int Channel,Width,Included,Missing,Segments;
    internal readonly string Unit,Summary;
    internal readonly OriginalSeriesSample[] Raw;
    internal readonly SciencePoint[] Smooth;
    internal readonly double? Slope;

    private OriginalSeriesFrame(SeriesInputSnapshot input,int channel,int width,int observed,int missing,int segments,
        OriginalSeriesSample[] raw,SciencePoint[] centers,double? slope,string summary)
    {
        Input=input;Channel=channel;Width=width;Included=observed;Missing=missing;Segments=segments;
        Raw=raw;Smooth=centers;Slope=slope;Summary=summary;Unit=input.View.Series[channel].Unit;
    }

    private static void Need(bool yes)
    {
        if(!yes)throw new InvalidDataException("The original-series reply does not match the accepted table, time window or physical columns.");
    }
    private static bool EqualBits(double a,double b){return BitConverter.DoubleToInt64Bits(a)==BitConverter.DoubleToInt64Bits(b);}
    private static int Int(object x,int low,int high){return SciencePreview.Count(x,low,high);}
    private static string Txt(object s)
    {
        var t=s as string;
        Need(!String.IsNullOrEmpty(t)&&t.Length<=96);
        foreach(char v in t)Need(v>=32&&v<=126);
        return t;
    }

    internal static OriginalSeriesFrame Decode(string json,SeriesInputSnapshot input,int selected,bool smooth,double lo,double hi,double? gap,int width)
    {
        Need(input!=null&&input.View.Legacy==null&&selected>=0&&selected<input.View.Series.Count&&
            lo<=hi&&(!gap.HasValue||gap.Value>0)&&(!smooth||width>=3&&width<=255&&(width&1)!=0));
        var view=input.View;var channel=view.Series[selected];var originArgs=input.SourceArguments(selected);
        var root=JsonView.Parse(json);var meta=JsonView.Map(root["origin"]);
        string zone=input.Workbook!=null?input.Workbook.Options.Zone:input.Mapping!=null&&input.Mapping.Zone!="none"&&
            input.Mapping.Zone!="source"?input.Mapping.Zone:null;
        Need(Object.Equals(root["schema"],1)&&Object.Equals(root["operation"],"science-series-process")&&
            Object.Equals(root["status"],"computed")&&Object.Equals(root["unit"],channel.Unit)&&
            Object.Equals(root["time_axis"],view.Utc?"utc_unix_seconds":"numeric_seconds")&&Object.Equals(meta["kind"],input.Kind)&&
            Object.Equals(root["default_offset"],zone));
        int n=view.Rows,first=2,timeCol=1,valueCol=selected+2;
        if(input.Workbook!=null){
            var o=input.Workbook.Options;
            first=o.Range.First.Row;timeCol=o.TimeIndex;valueCol=o.ValueIndex;
            Need(view.Workbook!=null&&Object.Equals(meta["source_sha256"],input.Digest)&&Object.Equals(meta["sheet"],o.Sheet)&&
                Object.Equals(meta["range"],o.Range.Text)&&Object.Equals(meta["date_system"],o.Catalog.Date1904?"1904":"1900")&&
                (meta["precision"]==null)!=o.Serial);
        }else if(input.Mapping!=null){
            var mapping=input.Mapping;first=mapping.Header?2:1;timeCol=mapping.Time;valueCol=mapping.Value;
            Need(mapping.Matches(view.Mapping)&&Object.Equals(meta["time_label"],mapping.Layout.Names[timeCol-1])&&
                Object.Equals(meta["measurement_label"],mapping.Layout.Names[valueCol-1])&&Object.Equals(meta["layout_witness"],originArgs[8]));
        }else Need(view.Workbook==null&&view.Mapping==null&&Object.Equals(meta["measurement"],channel.Name));
        var data=JsonView.List(root["samples"]);Need(data.Count==n&&n>0&&n<=4096);
        var raw=new OriginalSeriesSample[n];var runs=new List<List<OriginalSeriesSample>>();List<OriginalSeriesSample> run=null;
        int missing=0,observed=0,insideMissing=0;
        for(int i=0;i<n;i++){
            var rec=JsonView.List(data[i]);
            Need(rec.Count==8&&Object.Equals(rec[0],first+i)&&Object.Equals(rec[1],timeCol)&&Object.Equals(rec[2],valueCol));
            var t=SciencePreview.Value(rec[3]);double? value=rec[4]==null?(double?)null:SciencePreview.Value(rec[4]);
            string kind=Txt(rec[5]);
            Need(i==0||t>raw[i-1].Time);
            Need(view.Utc?(input.Workbook!=null?kind=="excel_serial_days":kind=="timestamp_with_offset"||
                kind=="timestamp_default_offset"&&zone!=null):kind=="numeric_seconds");
            Need((rec[7]!=null)==value.HasValue);
            var x=new OriginalSeriesSample{Row=first+i,TimeColumn=timeCol,ValueColumn=valueCol,Time=t,Value=value,TimeSource=kind,
                OriginalTime=Txt(rec[6]),OriginalValue=value.HasValue?Txt(rec[7]):null};
            raw[i]=x;if(!value.HasValue)missing++;
            if(t<lo||t>hi){run=null;continue;}
            if(!value.HasValue){insideMissing++;run=null;continue;}
            observed++;if(run==null||gap.HasValue&&t-run[run.Count-1].Time>gap.Value){
                run=new List<OriginalSeriesSample>();runs.Add(run);
            }
            run.Add(x);
        }
        Need(missing==channel.Missing&&n-missing==channel.Valid&&EqualBits(raw[0].Time,view.First)&&EqualBits(raw[n-1].Time,view.Last));
        var result=JsonView.Map(root[smooth?"smooth":"fit"]);
        Need(!root.ContainsKey(smooth?"fit":"smooth")&&Object.Equals(result["observed"],observed)&&
            Object.Equals(result["missing"],insideMissing)&&Object.Equals(result["segments"],runs.Count));
        var points=new List<SciencePoint>();double? slope=null;var ci=CultureInfo.InvariantCulture;
        string counts=String.Format(ci,"{0} observed · {1} missing · {2} segments",observed,insideMissing,runs.Count);
        string summary;
        if(smooth){
            Need(Object.Equals(result["width"],width));var centers=JsonView.List(result["centers"]);int index=0;
            int half=width/2;
            foreach(var group in runs)for(int j=half;j+half<group.Count;j++){
                Need(index<centers.Count);var center=JsonView.List(centers[index++]);var p=group[j];
                Need(center.Count==6&&Object.Equals(center[0],p.Row)&&Object.Equals(center[1],p.ValueColumn)&&
                    EqualBits(SciencePreview.Value(center[2]),p.Time)&&Object.Equals(center[3],group[j-half].Row)&&
                    Object.Equals(center[4],group[j+half].Row));
                points.Add(new SciencePoint(p.Time,SciencePreview.Value(center[5])));
            }
            Need(index==centers.Count);
            summary=counts+" · "+index.ToString(ci)+" original window centers. Derived markers are preview-only, not observations.";
        }else{
            string kind=Txt(result["kind"]);
            Need(kind=="resolved"||kind=="constant_record"||kind=="below_roundoff");
            slope=result["slope"]==null?(double?)null:SciencePreview.Value(result["slope"]);
            Need((kind=="below_roundoff")==!slope.HasValue&&(kind!="constant_record"||slope==0));
            summary=counts+" · slope "+(slope.HasValue?slope.Value.ToString("G12",ci)+" ["+channel.Unit+"]/s":kind)+
                " · fit summary only; no predicted reading has been added.";
        }
        return new OriginalSeriesFrame(input,selected,smooth?width:0,observed,insideMissing,runs.Count,raw,points.ToArray(),slope,summary);
    }
}
