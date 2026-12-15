using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// A frozen view of ONE previously validated Rust channel. These are the
// existing screen trace, counts and extrema, not a second CSV parser.
internal sealed class NarrowPlotExport
{
    internal readonly Rectangle Box=new Rectangle(600,295,1690,910);
    internal readonly SciencePreview View;
    internal readonly ScienceSeries Series;
    internal readonly ScienceTrace Trace;
    internal readonly ScienceMarker Selected;
    internal readonly double Left,Right,Minimum,Maximum;
    private readonly bool chinese;
    private static readonly UTF8Encoding utf8=new UTF8Encoding(false,true);

    internal NarrowPlotExport(SciencePreview view,int channel,int selected,bool zh)
    {
        View=view;chinese=zh;Series=view.Series[channel];
        if(view.Legacy!=null||view.Bins<1||view.Bins>256||Series.Bins.Length!=view.Bins)
            throw new InvalidOperationException("Unsupported frozen narrow CSV plot.");
        Trace=new ScienceTrace(Series);
        if(Trace.Points.Count>512||selected>=Trace.Points.Count)
            throw new InvalidOperationException("Invalid narrow CSV export selection.");
        Selected=selected<0?null:Trace.Points[selected];
        Left=view.Automatic&&view.First==view.Last?view.First:view.Start;
        Right=view.Automatic&&view.First==view.Last?view.Last:view.End;
        Minimum=Trace.Points.Count==0?0:Trace.Points.Min(p=>p.Data.Value);
        Maximum=Trace.Points.Count==0?0:Trace.Points.Max(p=>p.Data.Value);
    }

    internal PointF Point(SciencePoint p)
    {
        return new PointF((float)(Box.Left+SciencePlotPanel.Fraction(p.Time,Left,Right)*Box.Width),
            (float)(Box.Bottom-SciencePlotPanel.Fraction(p.Value,Minimum,Maximum)*Box.Height));
    }

    internal RectangleF Gap(int index)
    {
        float l=Box.Left+(float)index*Box.Width/View.Bins, r=Box.Left+(float)(index+1)*Box.Width/View.Bins;
        return new RectangleF(l,Box.Top,r-l,Box.Height);
    }

    internal string Local(string en,string zh){return chinese?zh:en;}
    internal string Title {get{return View.Workbook!=null?Local("Recorded XLSX · frozen reading","XLSX 实际采样 · 冻结读数"):
        Local("Recorded CSV · frozen channel","CSV 实际采样 · 冻结通道");}}
    internal string TimeAxis {get{return View.Utc?Local("Time [UTC]","时间 [UTC]"):Local("Time [s]","时间 [s]");}}
    internal string From {get{return SciencePlotPanel.ExactTime(Left,View.Utc);}}
    internal string To {get{return SciencePlotPanel.ExactTime(Right,View.Utc);}}
    internal string Readings {get{return Local("Reading [","读数 [")+UnitLabel(Series.Unit)+"]";}}
    internal string Empty {get{return Local("No valid readings in this window.","此时间窗口内没有有效读数。");}}
    internal string Source
    {
        get{return Local("Source file: ","来源文件：")+Path.GetFileName(View.Path)+" · "+
            (View.Workbook==null?Series.Name:View.Workbook.Options.Sheet+" "+View.Workbook.Options.Range.Text+
                " · "+View.Workbook.Options.ValueColumn+" ["+UnitLabel(Series.Unit)+"]")+
            (Series.Distance.HasValue?Local(" · distance "," · 距离 ")+Number(Series.Distance.Value)+" m":"");}
    }
    internal string Summary
    {
        get{return String.Format(CultureInfo.InvariantCulture,Local(
            "Window: {0} valid / {1} missing across {2} bins · {3} displayed sample positions",
            "窗口：{2} 箱共 {0} 个有效、{1} 个缺测 · 显示 {3} 个实际位置"),Trace.Valid,Trace.Missing,View.Bins,Trace.Points.Count);}
    }
    internal string Legend
    {
        get{return Local("● complete samples  ·  ◇ extrema only  ·  □ extrema from bins with missing data  ·  shaded: missing cells",
            "● 完整收录的采样  ·  ◇ 仅存极值  ·  □ 含缺测箱的极值  ·  阴影：有缺测");}
    }
    internal string Rule
    {
        get{return Local("Lines only connect eligible adjacent readings. Extrema and missing bins break the line; no values are interpolated.",
            "实线仅连接具备完整采样的相邻读数；仅存极值或有缺测的箱断线，不插补数值。");}
    }
    internal string Selection
    {
        get{return Selected==null?Local("No sample selected · exact values and bin counts in metadata.",
                "未选择采样 · 元数据中保留精确数值和分箱计数。"):
            SciencePlotPanel.ExactTime(Selected.Data.Time,View.Utc)+" · "+Number(Selected.Data.Value)+" "+UnitLabel(Series.Unit)+
            Local(" · bin "," · 分箱 ")+(Selected.Bucket+1).ToString(CultureInfo.InvariantCulture)+" · "+
            (Selected.Mark==ScienceMark.Exact?Local("retained raw sample","原始样本"):
                Selected.Mark==ScienceMark.MixedGap?Local("extremum in a bin with missing data","含缺测箱的原始极值"):
                Local("retained extremum, not all samples","仅存原始极值"));}
    }
    internal float TickY(int index){return Box.Bottom-index*Box.Height/4.0f;}
    internal string TickText(int index)
    {
        double f=index/4.0,value=(1.0-f)*Minimum+f*Maximum;
        return Minimum==Maximum||Minimum.ToString("G7",CultureInfo.InvariantCulture)==Maximum.ToString("G7",CultureInfo.InvariantCulture)?
            Number(value):value.ToString("G7",CultureInfo.InvariantCulture);
    }
    internal bool DrawTick(int i){return Trace.Points.Count>0&&(Minimum!=Maximum||i==2);}
    private static string UnitLabel(string unit){return unit.Length<=82?unit:unit.Substring(0,80)+"…";}
    internal static string Kind(ScienceMark m)
    {
        switch(m)
        {
            case ScienceMark.Exact:return "complete_sample";
            case ScienceMark.Envelope:return "extrema_only";
            case ScienceMark.MixedGap:return "mixed_missing_extremum";
            default:throw new InvalidOperationException("Unsupported narrow CSV mark.");
        }
    }

    private static string Number(double v){return v.ToString("G17",CultureInfo.InvariantCulture);}
    internal static string Bits(double? v)
    {return v.HasValue?unchecked((ulong)BitConverter.DoubleToInt64Bits(v.Value)).ToString("x16",CultureInfo.InvariantCulture):null;}
    internal static object Data(SciencePoint p){return p==null?null:new {time_s=Bits(p.Time),value=Bits(p.Value)};}
    private static object Mark(ScienceMarker p)
    {return p==null?null:new {bucket=p.Bucket,kind=Kind(p.Mark),time_s=Bits(p.Data.Time),value=Bits(p.Data.Value)};}
    internal static string Coverage(ScienceBin b)
    {
        if(b.Valid==0)return b.Missing==0?"no_records":"missing_only";
        if(b.Missing>0)return "mixed_missing";
        if(b.Valid==1||b.Valid==2&&b.Minimum.Time!=b.Maximum.Time)return "all_samples_retained";
        return "extrema_only";
    }

    internal byte[] Metadata(CancellationToken stop,bool vector)
    {
        var envelope=Series.Bins.Select((bin,i)=>{
            stop.ThrowIfCancellationRequested();
            return new {index=i,valid=bin.Valid,missing=bin.Missing,coverage=Coverage(bin),
                minimum=Data(bin.Minimum),maximum=Data(bin.Maximum)};
        }).ToArray();
        var doc=new {schema=vector?"ruat-science-svg/1":"ruat-science-png/1",mode="2d",width=FiberPng.Width,height=FiberPng.Height,
            source_file=Path.GetFileName(View.Path),source_format=View.Workbook!=null?"bounded numeric XLSX":
                View.Mapping==null?"ruat narrow time-series CSV":"explicitly mapped delimited table",
            workbook=View.Workbook==null?null:View.Workbook.Provenance(),
            mapping=View.Mapping==null?null:View.Mapping.Provenance(),channel=Series.Name,
            unit=Series.Unit,distance_m=Bits(Series.Distance),time_axis=View.Utc?"utc_unix_seconds":"numeric_seconds",
            automatic_window=View.Automatic,window_start_s=Bits(View.Start),window_end_s=Bits(View.End),
            plotted_start_s=Bits(Left),plotted_end_s=Bits(Right),source_first_s=Bits(View.First),source_last_s=Bits(View.Last),
            source_rows=View.Rows,source_valid=Series.Valid,source_missing=Series.Missing,window_valid=Trace.Valid,
            window_missing=Trace.Missing,bucket_count=View.Bins,display_marker_count=Trace.Points.Count,
            binary64="IEEE 754 double bits as 16 hexadecimal digits; null = absent",
            coverage_rule="Bounds are equally spaced in the frozen Rust window; final bucket includes the right endpoint. No omitted or missing value is reconstructed.",
            connector_rule="Only actual consecutive retained samples in fully retained, nonmissing bins are joined. Dense/tied extrema and any original missing cell interrupt the line. A line is visual, not inferred sample values.",
            envelope=envelope,display_markers=Trace.Points.Select(Mark).ToArray(),selected=Mark(Selected)};
        var bytes=utf8.GetBytes(new JavaScriptSerializer {MaxJsonLength=2*1024*1024,RecursionLimit=24}.Serialize(doc));
        if(bytes.Length>2*1024*1024)throw new InvalidDataException("Figure provenance exceeds its 2 MiB limit.");
        return bytes;
    }
}

internal sealed partial class FiberPng
{
    private void DrawNarrow(Graphics g,Font top,Font body,Font selected,Brush ink)
    {
        var m=Narrow;var box=m.Box;
        Text(g,m.Title,top,ink,80,54,Width-160,64);
        Heading(g,m.Source,body,ink,126);Heading(g,m.Summary,body,ink,177);
        Heading(g,m.Readings,body,ink,242);
        using(var axis=new Pen(Axis,2))
        using(var line=new Pen(Blue,3))
        using(var dot=new SolidBrush(Blue))
        using(var warning=new Pen(Red,3.5f))
        using(var shade=new SolidBrush(Color.FromArgb(38,Red)))
        using(var focus=new Pen(Ink,4))
        {
            foreach(int index in m.Trace.Gaps)
            {
                var gap=m.Gap(index);
                g.FillRectangle(shade,gap);
                g.DrawLine(warning,gap.Left,gap.Bottom-6,gap.Right,gap.Bottom-6);
            }
            g.DrawRectangle(axis,box);
            foreach(var segment in m.Trace.Segments)g.DrawLine(line,m.Point(segment.A),m.Point(segment.B));
            foreach(var marker in m.Trace.Points)
            {
                var p=m.Point(marker.Data);
                if(marker.Mark==ScienceMark.MixedGap)g.DrawRectangle(warning,p.X-8,p.Y-8,16,16);
                else if(marker.Mark==ScienceMark.Envelope)g.DrawPolygon(line,new[]{new PointF(p.X,p.Y-8),new PointF(p.X+8,p.Y),
                    new PointF(p.X,p.Y+8),new PointF(p.X-8,p.Y)});
                else g.FillEllipse(dot,p.X-5,p.Y-5,10,10);
            }
            if(m.Selected!=null)
            {var p=m.Point(m.Selected.Data);g.DrawEllipse(focus,p.X-14,p.Y-14,28,28);}
            if(m.Trace.Points.Count==0)
                Text(g,m.Empty,body,ink,box.Left,730,box.Width,50,StringAlignment.Center);
            for(int i=0;i<5;i++)
            {
                if(!m.DrawTick(i))continue;
                var y=m.TickY(i);
                g.DrawLine(axis,box.Left-12,y,box.Left,y);
                Text(g,m.TickText(i),body,ink,80,y-19,490,42,StringAlignment.Far);
            }
        }
        if(m.Left==m.Right)Text(g,m.From,body,ink,box.Left,1218,box.Width,44,StringAlignment.Center);
        else
        {
            Text(g,m.From,body,ink,box.Left,1218,box.Width/2,44);
            Text(g,m.To,body,ink,box.Left+box.Width/2,1218,box.Width/2,44,StringAlignment.Far);
        }
        Text(g,m.TimeAxis,body,ink,box.Left,1266,box.Width,49,StringAlignment.Center);
        Heading(g,m.Legend,body,ink,1331);Heading(g,m.Rule,selected,ink,1391);Heading(g,m.Selection,selected,ink,1442);
    }
}

internal sealed partial class FiberSvg
{
    private void DrawNarrow()
    {
        var m=input.Narrow;var box=m.Box;
        Text(m.Title,85,102,"heading",46);
        Text(m.Source,85,153,"source-file");Text(m.Summary,85,203,"count-summary");
        Text(m.Readings,85,270,"reading-axis");
        foreach(int index in m.Trace.Gaps)
        {
            var band=m.Gap(index);
            Open("g");Class("missing-bin");Attr("data-bucket",Int(index));Attr("data-missing",Int(m.Series.Bins[index].Missing));
            Rectangle(band,"#f1dedc");
            Segment(new PointF(band.Left,band.Bottom-6),new PointF(band.Right,band.Bottom-6),Red,3,"missing-band-line");
            End();
        }
        Rectangle(box,"none",Axis,"axes-frame");
        foreach(var line in m.Trace.Segments)Segment(m.Point(line.A),m.Point(line.B),Blue,3,"observed-segment");
        foreach(var mark in m.Trace.Points)
        {
            var p=m.Point(mark.Data);
            Open("g");Class("source-marker");Attr("data-bucket",Int(mark.Bucket));Attr("data-kind",NarrowPlotExport.Kind(mark.Mark));
            if(mark.Mark==ScienceMark.MixedGap)Rectangle(new RectangleF(p.X-8,p.Y-8,16,16),"none",Red);
            else if(mark.Mark==ScienceMark.Envelope)
            {
                Open("polygon");Attr("points",XY(new PointF(p.X,p.Y-8))+" "+XY(new PointF(p.X+8,p.Y))+" "+
                    XY(new PointF(p.X,p.Y+8))+" "+XY(new PointF(p.X-8,p.Y)));
                Attr("fill","none");Stroke(Blue,3);End();
            }
            else Dot(p,5,Blue);
            End();
        }
        if(m.Selected!=null)
        {
            Open("g");Class("selected-sample");Attr("data-bucket",Int(m.Selected.Bucket));
            Dot(m.Point(m.Selected.Data),14,"none",Ink);End();
        }
        if(m.Trace.Points.Count==0)
            Text(m.Empty,box.Left+box.Width/2,755,"empty",29,"middle");
        for(int i=0;i<5;i++)
        {
            if(!m.DrawTick(i))continue;
            var y=m.TickY(i);
            Segment(new PointF(box.Left-12,y),new PointF(box.Left,y),Axis,2,"reading-tick");
            Text(m.TickText(i),570,y+10,"reading-label",28,"end");
        }
        if(m.Left==m.Right)Text(m.From,box.Left+box.Width/2,1246,"time-label",29,"middle");
        else
        {
            Text(m.From,box.Left,1246,"time-label");
            Text(m.To,box.Right,1246,"time-label",29,"end");
        }
        Text(m.TimeAxis,box.Left+box.Width/2,1296,"time-axis",29,"middle");
        Text(m.Legend,85,1370,"legend");Text(m.Rule,85,1422,"connector-rule",26);Text(m.Selection,85,1481,"selection",26);
    }
}
