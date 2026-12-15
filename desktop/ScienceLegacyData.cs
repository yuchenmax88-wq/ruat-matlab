using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;

internal sealed class LegacyFiberOptions
{
    internal readonly string First,Last,Offset,Unit,Minimum,Maximum,Gap;
    internal LegacyFiberOptions(string first,string last,string offset,string unit,string minimum,string maximum,string gap)
    {
        First=first;Last=last;Offset=offset;Unit=unit;Minimum=minimum;Maximum=maximum;Gap=gap;
    }

    internal string[] Arguments(string file)
    {
        var args=new List<string>{"science-legacy",file,First,Last,Offset,Unit};
        if(!String.IsNullOrEmpty(Gap)){args.Add("--gap");args.Add(Gap);}
        if(!String.IsNullOrEmpty(Minimum)||!String.IsNullOrEmpty(Maximum))
        {
            args.Add("--range");args.Add(Minimum);args.Add(Maximum);
        }
        return args.ToArray();
    }
}

internal enum LegacyCellKind { Observed, Suspect, Missing, Linear }

internal sealed class LegacyObservation
{
    internal string Label,Date,Clock,Offset;
    internal bool FromDefault;
    internal int Column;
    internal double Time;
}

internal sealed class LegacyCell
{
    internal readonly LegacyObservation Observation;
    internal readonly LegacyCellKind Kind;
    internal readonly double? Original,Value,Left,Right;

    internal LegacyCell(LegacyObservation obs,LegacyCellKind kind,double? original,double? value,double? left,double? right)
    {
        Observation=obs;Kind=kind;Original=original;Value=value;Left=left;Right=right;
    }
}

internal sealed class ScienceLegacy
{
    internal readonly int FirstRow,LastRow;
    internal readonly string Offset;
    internal readonly double? Gap,Minimum,Maximum;
    internal readonly List<LegacyObservation> Observations=new List<LegacyObservation>();
    internal readonly List<ScienceSeries> Series=new List<ScienceSeries>();

    private static string Text(IDictionary<string,object> map,string key,int limit)
    {
        string value=map[key] as string;
        if(String.IsNullOrEmpty(value)||value.Length>limit)throw new InvalidDataException("Invalid legacy projection field: "+key);
        return value;
    }

    private static double? Optional(object raw)
    {
        return raw==null?(double?)null:SciencePreview.Value(raw);
    }

    private static bool Same(double? a,double? b)
    {
        return a.HasValue&&b.HasValue&&BitConverter.DoubleToInt64Bits(a.Value)==BitConverter.DoubleToInt64Bits(b.Value);
    }

    private LegacyCell Cell(object raw,LegacyObservation observation)
    {
        var values=JsonView.List(raw);
        if(values.Count!=5)throw new InvalidDataException("Invalid legacy observation cell.");
        var original=Optional(values[1]);var value=Optional(values[2]);var left=Optional(values[3]);var right=Optional(values[4]);
        string origin=(string)values[0];
        LegacyCellKind kind;
        bool outside=original.HasValue&&Minimum.HasValue&&(original.Value<Minimum.Value||original.Value>Maximum.Value);
        switch(origin)
        {
            case "observed":
            case "suspect":
                if(!Same(original,value)||left.HasValue||right.HasValue||outside!=(origin=="suspect"))
                    throw new InvalidDataException("Legacy raw reading does not match its projection provenance.");
                kind=origin=="observed"?LegacyCellKind.Observed:LegacyCellKind.Suspect;
                break;
            case "missing":
                if(original.HasValue||value.HasValue||left.HasValue||right.HasValue)
                    throw new InvalidDataException("A missing legacy reading must not have a value.");
                kind=LegacyCellKind.Missing;
                break;
            case "linear":
                if(original.HasValue||!value.HasValue||!left.HasValue||!right.HasValue||!Gap.HasValue||
                    left.Value>=observation.Time||right.Value<=observation.Time||right.Value-left.Value>Gap.Value)
                    throw new InvalidDataException("A legacy estimate needs two valid source times and an explicit gap.");
                kind=LegacyCellKind.Linear;
                break;
            default:throw new InvalidDataException("Unrecognized legacy reading provenance.");
        }
        return new LegacyCell(observation,kind,original,value,left,right);
    }

    internal ScienceLegacy(IDictionary<string,object> data)
    {
        if(!Object.Equals(data["schema"],1)||!Object.Equals(data["operation"],"science-legacy")||!Object.Equals(data["status"],"computed"))
            throw new InvalidDataException("Unexpected legacy fiber reply. Keep the companion and native app builds together.");
        FirstRow=SciencePreview.Count(data["first_row"],4,16384);
        LastRow=SciencePreview.Count(data["last_row"],FirstRow,16384);
        int rows=LastRow-FirstRow+1;
        if(rows>256)throw new InvalidDataException("Too many selected legacy distances.");
        Offset=Text(data,"default_zone",6);
        Gap=Optional(data["max_gap_s"]);
        if(Gap.HasValue&&Gap.Value<=0)throw new InvalidDataException("Invalid legacy gap.");
        if(data["range"]!=null)
        {
            var r=JsonView.List(data["range"]);
            if(r.Count!=2)throw new InvalidDataException("Invalid legacy threshold range.");
            Minimum=SciencePreview.Value(r[0]);Maximum=SciencePreview.Value(r[1]);
            if(Minimum.Value>Maximum.Value)throw new InvalidDataException("Invalid legacy threshold order.");
        }
        var times=JsonView.List(data["observations"]);
        if(times.Count<1||times.Count>512||times.Count*rows>32768)throw new InvalidDataException("Legacy preview exceeds its observation budget.");
        foreach(object value in times)
        {
            var raw=JsonView.Map(value);
            int column=SciencePreview.Count(raw["column"],2,513);
            var item=new LegacyObservation{Column=column,Label=Text(raw,"label",96),Date=Text(raw,"date",12),Clock=Text(raw,"clock",22),
                Offset=Text(raw,"offset",6),FromDefault=(bool)raw["uses_default"],Time=SciencePreview.Value(raw["time"])};
            if(column!=Observations.Count+2||Observations.Count>0&&Observations[Observations.Count-1].Time>=item.Time||
                item.FromDefault&&item.Offset!=Offset)
                throw new InvalidDataException("Legacy measurement times do not match the source metadata.");
            Observations.Add(item);
        }
        var sensors=JsonView.List(data["series"]);
        if(sensors.Count!=rows)throw new InvalidDataException("Legacy preview omitted a selected source row.");
        var seen=new HashSet<int>();
        double previous=-1;
        foreach(object value in sensors)
        {
            var raw=JsonView.Map(value);
            int row=SciencePreview.Count(raw["row"],FirstRow,LastRow);
            var series=new ScienceSeries{SourceRow=row,Name=Text(raw,"name",8),Unit=Text(raw,"unit",16384),
                Distance=SciencePreview.Value(raw["distance"]),LegacyCells=new LegacyCell[times.Count]};
            if(!seen.Add(row)||series.Distance.Value<=previous)
                throw new InvalidDataException("Ambiguous legacy source row or distance.");
            previous=series.Distance.Value;
            var cells=JsonView.List(raw["cells"]);
            if(cells.Count!=times.Count)throw new InvalidDataException("Incorrect legacy measurement count.");
            for(int i=0;i<times.Count;i++)
            {
                var cell=Cell(cells[i],Observations[i]);series.LegacyCells[i]=cell;
                if(cell.Original.HasValue)series.Valid++;else series.Missing++;
            }
            Series.Add(series);
        }
    }

    internal string PointCaption(ScienceSeries s,LegacyCell cell,bool zh)
    {
        var obs=cell.Observation;
        Func<double,string> n=x=>x.ToString("G17",CultureInfo.InvariantCulture);
        string label=(zh?"物理行 ":"row ")+s.SourceRow.Value.ToString(CultureInfo.InvariantCulture)+
            (zh?"，列 ":" col ")+obs.Column.ToString(CultureInfo.InvariantCulture)+" · "+obs.Label+" · "+
            obs.Date+" "+obs.Clock+" ["+obs.Offset+(obs.FromDefault?(zh?" 缺省":" default"):(zh?" 原列":" source"))+"] → "+
            SciencePlotPanel.ExactTime(obs.Time,true);
        switch(cell.Kind)
        {
            case LegacyCellKind.Observed:return label+(zh?" · 原始 ":" · raw ")+n(cell.Original.Value)+" "+s.Unit;
            case LegacyCellKind.Suspect:return label+(zh?" · 超阈值的原读数 ":" · raw outside threshold ")+n(cell.Original.Value)+" "+s.Unit;
            case LegacyCellKind.Linear:return label+(zh?" · 原值缺测，线性估计 ":" · original missing, linear estimate ")+n(cell.Value.Value)+" "+s.Unit+
                " ("+SciencePlotPanel.ExactTime(cell.Left.Value,true)+" → "+SciencePlotPanel.ExactTime(cell.Right.Value,true)+")";
            default:return label+(zh?" · 原始缺测":" · missing original reading");
        }
    }
}
