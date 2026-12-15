using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// Both output formats consume the actual overlay plan, not a second trace
// or CSV read. Pixel layout is output-specific; data and topology are not.
internal sealed class OverlayPlotExport
{
    internal readonly ScienceOverlayPlan Plan;
    internal readonly int Selection;
    internal readonly bool Chinese;
    internal readonly Rectangle Box=new Rectangle(532,370,1758,760);
    internal const int LanePitch=24,LaneHeight=14;
    internal static readonly string[] Colors={"#125890","#962f21","#17653c","#733498"};
    internal static readonly string[] Dashes={null,"15 8","3 7","14 6 3 6"};

    internal OverlayPlotExport(ScienceOverlayPlan plan,int selected,bool zh)
    {
        if(plan==null||selected < -1||selected>=plan.Points.Length)
            throw new ArgumentException("Invalid frozen overlay selection.");
        Plan=plan;Selection=selected;Chinese=zh;
    }

    internal string L(string en,string zh){return Chinese?zh:en;}
    internal string Title {get{return L("Recorded CSV · frozen channel overlay","CSV 实际采样 · 冻结通道叠图");}}
    internal string Source {get{return L("Source file: ","来源文件：")+Path.GetFileName(Plan.Source.Path);}}
    internal string Reading {get{return L("Shared reading axis [","共用读数轴 [")+(Plan.Unit.Length>76?Plan.Unit.Substring(0,74)+"…":Plan.Unit)+"]";}}
    internal string Axis {get{return Plan.Source.Utc?L("Time [UTC]","时间 [UTC]"):L("Time [s]","时间 [s]");}}
    internal string Time(double t){return SciencePlotPanel.ExactTime(t,Plan.Source.Utc);}
    internal string Name(int c){return (c+1).ToString(CultureInfo.InvariantCulture)+". "+Plan.Series[c].Source.Name;}
    internal string Count(int c)
    {
        var s=Plan.Series[c].Trace;
        return String.Format(CultureInfo.InvariantCulture,L("{0} valid / {1} missing","有效 {0} / 缺测 {1}"),s.Valid,s.Missing);
    }
    internal string Legend {get{return L("● observed · ◇ extrema only · □ extrema in a missing bin · numbered lanes: missing · rings: coincident",
        "● 实测 · ◇ 仅保留极值 · □ 缺测箱极值 · 编号横道：缺测 · 圆环：实测位置重合");}}
    internal string Rule {get{return L("Each line uses only adjacent complete readings of its own channel. No unit conversion or interpolation.",
        "各通道只连接自身相邻、完整的实测点。不换算单位，不插补。");}}
    internal string Empty {get{return L("No valid readings in the selected channels.","所选通道无有效读数。");}}
    internal string SelectionValue
    {
        get{
            if(Selection<0)return L("No selected sample · exact positions and statuses in provenance.","未选择采样 · 精确位置和状态见元数据。");
            var p=Plan.Points[Selection].Marker.Data;
            return L("Selected: ","所选：")+Time(p.Time)+" · "+p.Value.ToString("G17",CultureInfo.InvariantCulture)+" "+(Plan.Unit.Length>76?Plan.Unit.Substring(0,74)+"…":Plan.Unit);
        }
    }
    internal string SelectionStatuses
    {
        get{
            if(Selection<0)return "";
            return String.Join(" · ",Plan.Overlap(Selection).Select(i=>{
                var p=Plan.Points[i];
                string kind=p.Marker.Mark==ScienceMark.Exact?L("observed","实测"):
                    p.Marker.Mark==ScienceMark.Envelope?L("extremum only","仅存极值"):L("missing-bin extremum","缺测箱极值");
                return (p.Channel+1).ToString(CultureInfo.InvariantCulture)+": "+kind;
            }));
        }
    }
    internal RectangleF Gap(int bin,int channel){return Plan.Gap(bin,Box,channel,LanePitch,LaneHeight,8);}
    internal PointF Project(SciencePoint p){return Plan.Project(p,Box);}
    internal float TickY(int i){return Box.Bottom-i*Box.Height/4f;}
    internal bool DrawTick(int i){return Plan.HasValues&&(Plan.Minimum!=Plan.Maximum||i==2);}
    internal string Tick(int i)
    {
        double f=i/4d;double x=(1-f)*Plan.Minimum+f*Plan.Maximum;
        bool near=Plan.Minimum.ToString("G7",CultureInfo.InvariantCulture)==Plan.Maximum.ToString("G7",CultureInfo.InvariantCulture);
        return x.ToString(near?"G17":"G7",CultureInfo.InvariantCulture);
    }

    internal byte[] Metadata(bool vector,CancellationToken stop)
    {
        var view=Plan.Source;
        var series=Plan.Series.Select((channel,c)=>{
            stop.ThrowIfCancellationRequested();
            var s=channel.Source;var trace=channel.Trace;
            return new {id=c,source_channel_index=channel.SourceIndex,source_column=channel.SourceIndex+2,
                name=s.Name,unit=s.Unit,distance_m=NarrowPlotExport.Bits(s.Distance),source_valid=s.Valid,source_missing=s.Missing,
                window_valid=trace.Valid,window_missing=trace.Missing,gap_buckets=trace.Gaps.ToArray(),
                envelope=s.Bins.Select((bin,i)=>new {index=i,valid=bin.Valid,missing=bin.Missing,
                    coverage=NarrowPlotExport.Coverage(bin),minimum=NarrowPlotExport.Data(bin.Minimum),maximum=NarrowPlotExport.Data(bin.Maximum)}).ToArray(),
                segments=trace.Segments.Select(line=>new[] {NarrowPlotExport.Bits(line.A.Time),NarrowPlotExport.Bits(line.A.Value),
                    NarrowPlotExport.Bits(line.B.Time),NarrowPlotExport.Bits(line.B.Value)}).ToArray()};
        }).ToArray();
        var marks=Plan.Points.Select((p,i)=>{
            stop.ThrowIfCancellationRequested();
            var m=p.Marker;
            return new {id=i,channel_id=p.Channel,channel_marker=p.Point,bucket=m.Bucket,kind=NarrowPlotExport.Kind(m.Mark),
                time_s=NarrowPlotExport.Bits(m.Data.Time),value=NarrowPlotExport.Bits(m.Data.Value)};
        }).ToArray();
        var doc=new {schema=vector?"ruat-science-overlay-svg/1":"ruat-science-overlay-png/1",mode="overlay",width=FiberPng.Width,height=FiberPng.Height,
            source_file=Path.GetFileName(view.Path),source_format="ruat narrow time-series CSV",source_rows=view.Rows,
            time_axis=view.Utc?"utc_unix_seconds":"numeric_seconds",unit=Plan.Unit,automatic_window=view.Automatic,
            window_start_s=NarrowPlotExport.Bits(view.Start),window_end_s=NarrowPlotExport.Bits(view.End),
            plotted_start_s=NarrowPlotExport.Bits(Plan.Left),plotted_end_s=NarrowPlotExport.Bits(Plan.Right),
            source_first_s=NarrowPlotExport.Bits(view.First),source_last_s=NarrowPlotExport.Bits(view.Last),
            reading_min=Plan.HasValues?NarrowPlotExport.Bits(Plan.Minimum):null,reading_max=Plan.HasValues?NarrowPlotExport.Bits(Plan.Maximum):null,
            bucket_count=view.Bins,plot_box=new[]{Box.Left,Box.Top,Box.Width,Box.Height},
            binary64="IEEE 754 double bits as 16 hexadecimal digits; null = absent",
            coverage_rule="Frozen Rust buckets; final bucket includes the right endpoint. A lane denotes a bucket with original missing cells, not an exact missing timestamp.",
            connector_rule="Only actual consecutive retained samples in fully retained nonmissing bins of each channel are joined. No reconstruction.",
            coincidence_rule="Groups share numerically equal retained time and value; each marker still has its own status and exact bits.",
            channels=series,markers=marks,coincidences=Plan.CoincidentCenters.OrderBy(i=>i).Select(Plan.Overlap).ToArray(),
            selected_marker=Selection<0?(int?)null:Selection};
        var utf8=new UTF8Encoding(false,true);
        var bytes=utf8.GetBytes(new JavaScriptSerializer{MaxJsonLength=2*1024*1024,RecursionLimit=24}.Serialize(doc));
        stop.ThrowIfCancellationRequested();
        if(bytes.Length>2*1024*1024)throw new InvalidDataException("Overlay provenance exceeds its 2 MiB limit.");
        return bytes;
    }
}

internal sealed partial class FiberPng
{
    private static Pen OverlayPen(int c)
    {
        var line=new Pen(ColorTranslator.FromHtml(OverlayPlotExport.Colors[c]),4);
        if(OverlayPlotExport.Dashes[c]!=null)
            line.DashPattern=OverlayPlotExport.Dashes[c].Split(' ').Select(n=>Single.Parse(n,CultureInfo.InvariantCulture)/line.Width).ToArray();
        return line;
    }

    private void DrawOverlay(Graphics g,Font title,Font body,Font small,Brush ink,CancellationToken stop)
    {
        var m=Overlay;var box=m.Box;var plan=m.Plan;
        Text(g,m.Title,title,ink,80,54,2240,64);
        Heading(g,m.Source,body,ink,126);
        using(var axis=new Pen(Axis,2))
        using(var focus=new Pen(Ink,4))
        {
            g.DrawRectangle(axis,box);
            // Match the live overlay: all strokes before any observed
            // markers, so a crossing does not cover another channel's marks.
            for(int c=0;c<plan.Series.Length;c++)
            {
                stop.ThrowIfCancellationRequested();
                using(var line=OverlayPen(c))
                    foreach(var seg in plan.Series[c].Trace.Segments)g.DrawLine(line,m.Project(seg.A),m.Project(seg.B));
            }
            for(int c=0;c<plan.Series.Length;c++)
            {
                stop.ThrowIfCancellationRequested();
                int x=85+(c%2)*1130,y=177+(c/2)*72;
                var color=ColorTranslator.FromHtml(OverlayPlotExport.Colors[c]);
                using(var line=OverlayPen(c))
                using(var stroke=new Pen(color,3))
                using(var fill=new SolidBrush(color))
                {
                    g.DrawLine(line,x,y+18,x+55,y+18);
                    Text(g,m.Name(c),small,ink,x+67,y,1038,36);
                    Text(g,m.Count(c),small,ink,x+67,y+33,1038,34);
                    Text(g,(c+1).ToString(CultureInfo.InvariantCulture),small,ink,box.Left-90,
                        box.Bottom+2+c*OverlayPlotExport.LanePitch,70,25,StringAlignment.Far);
                    foreach(int gap in plan.Series[c].Trace.Gaps)g.FillRectangle(fill,m.Gap(gap,c));
                    foreach(var mark in plan.Series[c].Trace.Points)
                    {
                        stop.ThrowIfCancellationRequested();
                        var p=m.Project(mark.Data);
                        if(mark.Mark==ScienceMark.MixedGap)g.DrawRectangle(stroke,p.X-7,p.Y-7,14,14);
                        else if(mark.Mark==ScienceMark.Envelope)
                            g.DrawPolygon(stroke,new[]{new PointF(p.X,p.Y-8),new PointF(p.X+8,p.Y),new PointF(p.X,p.Y+8),new PointF(p.X-8,p.Y)});
                        else g.FillEllipse(fill,p.X-5,p.Y-5,10,10);
                    }
                }
            }
            foreach(int center in plan.CoincidentCenters)
            {
                stop.ThrowIfCancellationRequested();
                var p=m.Project(plan.Points[center].Marker.Data);
                g.DrawEllipse(focus,p.X-13,p.Y-13,26,26);
            }
            if(m.Selection>=0)
            {
                var p=m.Project(plan.Points[m.Selection].Marker.Data);
                g.DrawEllipse(focus,p.X-19,p.Y-19,38,38);
            }
            if(!plan.HasValues)Text(g,m.Empty,body,ink,box.Left,717,box.Width,46,StringAlignment.Center);
            for(int i=0;i<5;i++)if(m.DrawTick(i))
            {
                float y=m.TickY(i);g.DrawLine(axis,box.Left-12,y,box.Left,y);
                Text(g,m.Tick(i),small,ink,80,y-17,430,34,StringAlignment.Far);
            }
        }
        Heading(g,m.Reading,body,ink,318);
        if(plan.Left==plan.Right)Text(g,m.Time(plan.Left),small,ink,box.Left,1240,box.Width,42,StringAlignment.Center);
        else
        {
            Text(g,m.Time(plan.Left),small,ink,box.Left,1240,box.Width/2,42);
            Text(g,m.Time(plan.Right),small,ink,box.Left+box.Width/2,1240,box.Width/2,42,StringAlignment.Far);
        }
        Text(g,m.Axis,body,ink,box.Left,1280,box.Width,46,StringAlignment.Center);
        Heading(g,m.Legend,small,ink,1342);Heading(g,m.Rule,small,ink,1391);
        Heading(g,m.SelectionValue,small,ink,1442);Heading(g,m.SelectionStatuses,small,ink,1486);
    }
}

internal sealed partial class FiberSvg
{
    private void OverlayLine(PointF a,PointF b,int c,string key)
    {
        Open("line");Class(key);Float("x1",a.X);Float("y1",a.Y);Float("x2",b.X);Float("y2",b.Y);
        Stroke(OverlayPlotExport.Colors[c],4);
        if(OverlayPlotExport.Dashes[c]!=null)Attr("stroke-dasharray",OverlayPlotExport.Dashes[c]);
        End();
    }

    private void DrawOverlay(CancellationToken stop)
    {
        var m=input.Overlay;var box=m.Box;var plan=m.Plan;
        Text(m.Title,85,102,"heading",46);Text(m.Source,85,153,"source-file");
        Rectangle(box,"none",Axis,"axes-frame");
        for(int c=0;c<plan.Series.Length;c++)
        {
            stop.ThrowIfCancellationRequested();
            Open("g");Class("overlay-segments");Attr("data-channel",Int(c));
            foreach(var seg in plan.Series[c].Trace.Segments)OverlayLine(m.Project(seg.A),m.Project(seg.B),c,"observed-segment");
            End();
        }
        for(int c=0;c<plan.Series.Length;c++)
        {
            stop.ThrowIfCancellationRequested();
            var s=plan.Series[c];
            int x=85+(c%2)*1130,y=177+(c/2)*72;
            string color=OverlayPlotExport.Colors[c];
            Open("g");Class("overlay-channel");Attr("data-channel",Int(c));Attr("data-source-column",Int(s.SourceIndex+2));
            OverlayLine(new PointF(x,y+18),new PointF(x+55,y+18),c,"channel-ink");
            Text(m.Name(c),x+67,y+25,"channel-name",24);Text(m.Count(c),x+67,y+57,"channel-count",24);
            Text(Int(c+1),box.Left-20,box.Bottom+23+c*OverlayPlotExport.LanePitch,"lane-number",22,"end");
            foreach(int gap in s.Trace.Gaps)
            {
                Open("g");Class("missing-bin");Attr("data-bucket",Int(gap));Attr("data-missing",Int(s.Source.Bins[gap].Missing));
                Rectangle(m.Gap(gap,c),color);End();
            }
            for(int j=0;j<s.Trace.Points.Count;j++)
            {
                stop.ThrowIfCancellationRequested();
                var mark=s.Trace.Points[j];var p=m.Project(mark.Data);
                Open("g");Class("source-marker");Attr("data-index",Int(j));Attr("data-bucket",Int(mark.Bucket));
                Attr("data-kind",NarrowPlotExport.Kind(mark.Mark));
                if(mark.Mark==ScienceMark.MixedGap)Rectangle(new RectangleF(p.X-7,p.Y-7,14,14),"none",color);
                else if(mark.Mark==ScienceMark.Envelope)
                {
                    Open("polygon");Attr("points",XY(new PointF(p.X,p.Y-8))+" "+XY(new PointF(p.X+8,p.Y))+" "+
                        XY(new PointF(p.X,p.Y+8))+" "+XY(new PointF(p.X-8,p.Y)));
                    Attr("fill","none");Stroke(color,3);End();
                }
                else Dot(p,5,color);
                End();
            }
            End();
        }
        foreach(int i in plan.CoincidentCenters.OrderBy(i=>i))
        {
            stop.ThrowIfCancellationRequested();
            Open("g");Class("coincident-markers");Attr("data-markers",String.Join(" ",plan.Overlap(i).Select(Int)));
            Dot(m.Project(plan.Points[i].Marker.Data),13,"none",Ink);End();
        }
        if(m.Selection>=0)
        {
            Open("g");Class("selected-sample");Attr("data-marker",Int(m.Selection));
            Dot(m.Project(plan.Points[m.Selection].Marker.Data),19,"none",Ink);End();
        }
        Text(m.Reading,85,348,"reading-axis");
        if(!plan.HasValues)Text(m.Empty,box.Left+box.Width/2,752,"empty",29,"middle");
        for(int i=0;i<5;i++)if(m.DrawTick(i))
        {
            float y=m.TickY(i);Segment(new PointF(box.Left-12,y),new PointF(box.Left,y),Axis,2,"reading-tick");
            Text(m.Tick(i),box.Left-20,y+8,"reading-label",26,"end");
        }
        if(plan.Left==plan.Right)Text(m.Time(plan.Left),box.Left+box.Width/2,1269,"time-label",26,"middle");
        else
        {
            Text(m.Time(plan.Left),box.Left,1269,"time-label",26);
            Text(m.Time(plan.Right),box.Right,1269,"time-label",26,"end");
        }
        Text(m.Axis,box.Left+box.Width/2,1311,"time-axis",29,"middle");
        Text(m.Legend,85,1373,"legend",26);Text(m.Rule,85,1420,"connector-rule",26);
        Text(m.SelectionValue,85,1466,"selection",26);Text(m.SelectionStatuses,85,1511,"selection-statuses",26);
    }
}
