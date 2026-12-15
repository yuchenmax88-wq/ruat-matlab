using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// Bounded figure export for the current ordinary-CSV dual Y view. Coordinate
// math stays with the accepted live plan; no source file or UI is read by either renderer.
internal sealed class DualAxisPlotExport
{
    internal readonly Rectangle Box=new Rectangle(490,362,1420,720);
    internal readonly IndependentSciencePlan Plan;
    internal readonly string Digest,SourceName,TimeStart,TimeEnd,Title,Axis,Rule,Legend,PickText;
    internal readonly int SourceBytes,Selection;
    internal readonly bool Chinese;
    internal readonly ReadOnlyCollection<Side> Sides;
    internal readonly Mark Pick;
    internal const int GapPitch=28,GapHeight=12;
    private const int MetadataLimit=2*1024*1024;
    private readonly object[] metadataSides,metadataMarks;

    internal sealed class Mark
    {
        internal readonly int Id,Local,Bin,Side;
        internal readonly string Kind;
        internal readonly ScienceMark Style;
        internal readonly PointF At;
        internal readonly SciencePoint Observed;
        internal Mark(int id,int local,int side,ScienceMarker marker,PointF at)
        {
            Id=id;Local=local;Bin=marker.Bucket;Side=side;Style=marker.Mark;Kind=NarrowPlotExport.Kind(marker.Mark);
            At=at;Observed=marker.Data;
        }
    }

    internal sealed class Edge
    {
        internal readonly PointF A,B;
        internal readonly double TimeA,ValueA,TimeB,ValueB;
        internal Edge(ScienceConnection source,PointF a,PointF b)
        {
            A=a;B=b;TimeA=source.A.Time;ValueA=source.A.Value;TimeB=source.B.Time;ValueB=source.B.Value;
        }
    }

    internal sealed class Gap
    {
        internal readonly int Bucket,Missing;
        internal readonly RectangleF Area;
        internal Gap(int bucket,int missing,RectangleF area){Bucket=bucket;Missing=missing;Area=area;}
    }

    internal sealed class Tick
    {
        internal readonly float Y;
        internal readonly string Caption;
        internal Tick(float y,string caption){Y=y;Caption=caption;}
    }

    internal sealed class Side
    {
        internal readonly int Index,SourceColumn;
        internal readonly string AxisSide,Unit,Name,Label,Count,NoValues,ColorHex;
        internal readonly ReadOnlyCollection<Mark> Marks;
        internal readonly ReadOnlyCollection<Edge> Edges;
        internal readonly ReadOnlyCollection<Gap> Gaps;
        internal readonly ReadOnlyCollection<Tick> Ticks;
        internal int Radius {get{return Index==0?5:8;}}
        internal bool Right {get{return Index==1;}}
        internal Side(int index,int col,string unit,string name,string label,string count,string noValues,
            Mark[] marks,Edge[] edges,Gap[] gaps,Tick[] ticks)
        {
            Index=index;SourceColumn=col;Unit=unit;Name=name;Label=label;Count=count;NoValues=noValues;
            AxisSide=index==0?"left":"right";ColorHex=index==0?"#125890":"#962f21";
            Marks=Array.AsReadOnly(marks);Edges=Array.AsReadOnly(edges);Gaps=Array.AsReadOnly(gaps);Ticks=Array.AsReadOnly(ticks);
        }
    }

    internal static bool Supported(IndependentSciencePlan p)
    {
        if(p==null||p.Mode!=ScienceViewMode.DualY||p.Series.Length!=2||p.Series[0].SourceIndex==p.Series[1].SourceIndex||
            p.Source.Legacy!=null||p.Source.Mapping!=null||p.Source.Workbook!=null||
            p.Source.ArchiveCaptureDigest!=null||String.IsNullOrEmpty(p.Source.Path)||
            p.Source.Bins<1||p.Source.Bins>256||p.Points.Length>1024)return false;
        if(p.Series[0].Source.Unit==p.Series[1].Source.Unit)return false;
        // Require an unabridged, one-line axis unit in both output types.
        foreach(var s in p.Series)
        {
            string u=s.Source.Unit;
            if(String.IsNullOrWhiteSpace(u)||u.Length>28||u.Any(ch=>Char.IsControl(ch)||Char.IsSurrogate(ch)||
                Char.GetUnicodeCategory(ch)==UnicodeCategory.Format||ch=='\u2028'||ch=='\u2029'))return false;
        }
        return true;
    }

    internal DualAxisPlotExport(IndependentSciencePlan plan,int pick,bool chinese,string digest,int sourceBytes)
    {
        if(!Supported(plan)||pick < -1||pick>=plan.Points.Length||sourceBytes<1||sourceBytes>FrozenScienceTable.MaxTable||
            digest==null||digest.Length!=64||digest.Any(ch=>!(ch>='0'&&ch<='9'||ch>='a'&&ch<='f')))
            throw new InvalidOperationException("Export requires the current two-axis ordinary CSV snapshot and its source digest.");
        Plan=plan;Selection=pick;Chinese=chinese;Digest=digest;SourceBytes=sourceBytes;SourceName=Path.GetFileName(plan.Source.Path);
        Title=L("Recorded CSV · two independent Y axes","CSV 实际采样 · 左右独立 Y 轴");
        Axis=plan.Source.Utc?L("Shared time [UTC]","共用时间轴 [UTC]"):L("Shared time [s]","共用时间轴 [s]");
        TimeStart=SciencePlotPanel.ExactTime(plan.Left,plan.Source.Utc);
        TimeEnd=SciencePlotPanel.ExactTime(plan.Right,plan.Source.Utc);
        Legend=L("Left Y: filled samples · right Y: outlined samples · diamonds/squares: retained extrema · lanes: gaps by axis",
            "左轴：实心采样 · 右轴：空心采样 · 菱形/方框：保留极值 · 下方横道：分别标记缺测");
        Rule=L("Compare time, not heights across unlike units. Current displayed buckets only; no interpolation or unit conversion.",
            "可比较时刻，不跨单位比较高度。仅当前显示分箱，不插补、不换算单位。");
        var sides=new Side[2];metadataSides=new object[2];metadataMarks=new object[plan.Points.Length];
        int next=0;
        for(int c=0;c<2;c++)
        {
            var source=plan.Series[c];var value=source.Source;var trace=source.Trace;
            var marks=trace.Points.Select((m,i)=>new Mark(next+i,i,c,m,plan.Position(c,m.Data,Box))).ToArray();
            var edges=trace.Segments.Select(e=>new Edge(e,plan.Position(c,e.A,Box),plan.Position(c,e.B,Box))).ToArray();
            // A gap strip belongs only to its own axis. Compute both
            // endpoints independently, including the exact final right border.
            var gaps=trace.Gaps.Select(bin=>{
                float x1=(float)(Box.Left+(double)Box.Width*bin/plan.Source.Bins);
                float x2=(float)(Box.Left+(double)Box.Width*(bin+1)/plan.Source.Bins);
                return new Gap(bin,value.Bins[bin].Missing,new RectangleF(x1,Box.Bottom+9+c*GapPitch,x2-x1,GapHeight));
            }).ToArray();
            var label=(c==0?L("Left Y [","左 Y ["):L("Right Y [","右 Y ["))+value.Unit+"]";
            string count=String.Format(CultureInfo.InvariantCulture,L("{0} valid / {1} missing","有效 {0} / 缺测 {1}"),trace.Valid,trace.Missing);
            string unavailable=plan.Minimum[c].HasValue?"":L("No retained reading on this axis","此轴无保留读数");
            sides[c]=new Side(c,source.SourceIndex+2,value.Unit,value.Name,label,count,unavailable,marks,edges,gaps,
                ScaleTicks(c,plan.Minimum[c],plan.Maximum[c]));
            var side=sides[c];
            metadataSides[c]=new {id=c,axis=side.AxisSide,source_channel_index=source.SourceIndex,source_column=side.SourceColumn,name=value.Name,
                unit=value.Unit,reading_min=NarrowPlotExport.Bits(plan.Minimum[c]),reading_max=NarrowPlotExport.Bits(plan.Maximum[c]),
                source_valid=value.Valid,source_missing=value.Missing,window_valid=trace.Valid,window_missing=trace.Missing,
                gap_buckets=gaps.Select(q=>q.Bucket).ToArray(),
                envelope=value.Bins.Select((b,j)=>new {index=j,valid=b.Valid,missing=b.Missing,
                    coverage=NarrowPlotExport.Coverage(b),minimum=NarrowPlotExport.Data(b.Minimum),maximum=NarrowPlotExport.Data(b.Maximum)}).ToArray(),
                segments=edges.Select(e=>new[]{NarrowPlotExport.Bits(e.TimeA),NarrowPlotExport.Bits(e.ValueA),
                    NarrowPlotExport.Bits(e.TimeB),NarrowPlotExport.Bits(e.ValueB)}).ToArray()};
            foreach(var m in marks)
            {
                var original=plan.Points[m.Id];
                if(original.Channel!=m.Side||original.Point!=m.Local||original.Marker.Data!=m.Observed)
                    throw new InvalidDataException("Display marker identity no longer matches the frozen two-axis view.");
                metadataMarks[m.Id]=new {id=m.Id,channel_id=c,axis=side.AxisSide,channel_marker=m.Local,bucket=m.Bin,kind=m.Kind,
                    time_s=NarrowPlotExport.Bits(m.Observed.Time),value=NarrowPlotExport.Bits(m.Observed.Value)};
                if(m.Id==pick)Pick=m;
            }
            next+=marks.Length;
        }
        Sides=Array.AsReadOnly(sides);
        PickText=pick<0?L("No selected sample · exact provenance in metadata","未选择采样 · 原始来源详见元数据"):
            L("Selected: ","所选：")+plan.Caption(pick,chinese);
    }

    private string L(string en,string zh){return Chinese?zh:en;}
    private Tick[] ScaleTicks(int c,double? low,double? high)
    {
        if(!low.HasValue)return new Tick[0];
        double a=low.Value,b=high.Value;
        if(a==b)return new[]{new Tick(Box.Bottom-Box.Height/2f,N(a,"G17"))};
        var v=new List<double>{a};
        for(int i=1;i<4;i++){
            double f=i/4d,y=(1-f)*a+f*b;
            if(y>a&&y<b&&y>v[v.Count-1])v.Add(y);
        }
        v.Add(b);
        bool distinct=v.Select(x=>N(x,"G7")).Distinct().Count()==v.Count;
        return v.Select(x=>new Tick(Plan.Position(c,new SciencePoint(Plan.Left,x),Box).Y,N(x,distinct?"G7":"G17"))).ToArray();
    }
    private static string N(double x,string format){return x.ToString(format,CultureInfo.InvariantCulture);}

    internal byte[] Metadata(bool vector,CancellationToken stop)
    {
        stop.ThrowIfCancellationRequested();
        var source=Plan.Source;
        var fields=new {schema=vector?"ruat-science-dual-y-svg/1":"ruat-science-dual-y-png/1",mode="dual_y",
            width=FiberPng.Width,height=FiberPng.Height,source_format="ruat narrow time-series CSV",source_file=SourceName,
            source_sha256=Digest,source_bytes=SourceBytes,source_rows=source.Rows,time_axis=source.Utc?"utc_unix_seconds":"numeric_seconds",
            automatic_window=source.Automatic,window_start_s=NarrowPlotExport.Bits(source.Start),window_end_s=NarrowPlotExport.Bits(source.End),
            plotted_start_s=NarrowPlotExport.Bits(Plan.Left),plotted_end_s=NarrowPlotExport.Bits(Plan.Right),
            source_first_s=NarrowPlotExport.Bits(source.First),source_last_s=NarrowPlotExport.Bits(source.Last),
            plot_box=new[]{Box.Left,Box.Top,Box.Width,Box.Height}, bucket_count=source.Bins,
            binary64="IEEE 754 double bits as 16 hexadecimal digits; null = absent",
            value_scope="Current displayed Rust buckets and retained actual extrema, not an export of all raw records.",
            geometry_rule="Shared time, independent native unit and value range per Y axis; no conversion or interpolation.",
            gap_rule="Each lane marks that axis's own buckets with original missing cells, not exact missing timestamps.",
            channels=metadataSides,markers=metadataMarks,selected_marker=Selection<0?(int?)null:Selection};
        var bytes=new UTF8Encoding(false,true).GetBytes(new JavaScriptSerializer{MaxJsonLength=MetadataLimit,RecursionLimit=24}.Serialize(fields));
        stop.ThrowIfCancellationRequested();
        if(bytes.Length>MetadataLimit)throw new InvalidDataException("Dual-axis provenance exceeds its 2 MiB limit.");
        return bytes;
    }
}

internal sealed partial class FiberPng
{
    private void DrawDualAxis(Graphics g,Font title,Font body,Font small,Brush ink,CancellationToken stop)
    {
        var m=DualAxis;var box=m.Box;
        Text(g,m.Title,title,ink,80,54,2240,64);
        Heading(g,(m.Chinese?"来源文件：":"Source file: ")+m.SourceName,body,ink,126);
        using(var axis=new Pen(Axis,2))
        using(var focus=new Pen(Ink,3))
        {
            g.DrawRectangle(axis,box);
            if(m.Pick!=null)
                using(var guide=new Pen(Axis,2){DashStyle=DashStyle.Dot})
                    g.DrawLine(guide,m.Pick.At.X,box.Top,m.Pick.At.X,box.Bottom);
            foreach(var s in m.Sides)
            {
                stop.ThrowIfCancellationRequested();
                using(var edge=new Pen(ColorTranslator.FromHtml(s.ColorHex),4))
                    foreach(var line in s.Edges)
                    {
                        stop.ThrowIfCancellationRequested();g.DrawLine(edge,line.A,line.B);
                    }
            }
            foreach(var s in m.Sides)
            {
                stop.ThrowIfCancellationRequested();
                var hue=ColorTranslator.FromHtml(s.ColorHex);
                using(var pen=new Pen(hue,3))
                using(var labels=new SolidBrush(hue))
                {
                    int headLeft=s.Right?1220:85;const int headWidth=1095;
                    var align=s.Right?StringAlignment.Far:StringAlignment.Near;
                    Text(g,s.Label,body,labels,headLeft,185,headWidth,42,align);
                    Text(g,s.Name+" · "+s.Count,small,ink,headLeft,234,headWidth,38,align);
                    if(s.NoValues.Length!=0)Text(g,s.NoValues,small,labels,headLeft,284,headWidth,38,align);
                    Text(g,s.Right?(m.Chinese?"右 Y":"Right Y"):(m.Chinese?"左 Y":"Left Y"),small,labels,
                        85,box.Bottom+5+s.Index*DualAxisPlotExport.GapPitch,box.Left-106,36,StringAlignment.Far);
                    foreach(var j in s.Gaps)g.FillRectangle(labels,j.Area);
                    foreach(var mark in s.Marks)
                    {
                        stop.ThrowIfCancellationRequested();
                        var p=mark.At;int r=s.Radius;
                        var rect=new RectangleF(p.X-r,p.Y-r,2*r,2*r);
                        if(mark.Style==ScienceMark.MixedGap)g.DrawRectangle(pen,rect.X,rect.Y,rect.Width,rect.Height);
                        else if(mark.Style==ScienceMark.Envelope)
                            g.DrawPolygon(pen,new[]{new PointF(p.X,p.Y-r),new PointF(p.X+r,p.Y),new PointF(p.X,p.Y+r),new PointF(p.X-r,p.Y)});
                        else if(s.Right)g.DrawEllipse(pen,rect);
                        else g.FillEllipse(labels,rect);
                    }
                    foreach(var tick in s.Ticks)
                    {
                        float x=s.Right?box.Right:box.Left;
                        g.DrawLine(pen,x,tick.Y,x+(s.Right?12:-12),tick.Y);
                        Text(g,tick.Caption,small,labels,s.Right?box.Right+22:85,tick.Y-17,
                            s.Right?380:box.Left-105,34,s.Right?StringAlignment.Near:StringAlignment.Far);
                    }
                }
            }
            if(m.Pick!=null)g.DrawEllipse(focus,m.Pick.At.X-16,m.Pick.At.Y-16,32,32);
        }
        if(m.Plan.Left==m.Plan.Right)Text(g,m.TimeStart,small,ink,box.Left,1170,box.Width,46,StringAlignment.Center);
        else
        {
            Text(g,m.TimeStart,small,ink,box.Left,1170,box.Width/2,46);
            Text(g,m.TimeEnd,small,ink,box.Left+box.Width/2,1170,box.Width/2,46,StringAlignment.Far);
        }
        Text(g,m.Axis,body,ink,box.Left,1220,box.Width,44,StringAlignment.Center);
        Heading(g,m.Legend,small,ink,1303);Heading(g,m.Rule,small,ink,1355);Heading(g,m.PickText,small,ink,1415);
    }
}

internal sealed partial class FiberSvg
{
    private void DualRole(DualAxisPlotExport.Side s)
    {Attr("data-axis",s.AxisSide);Attr("data-channel",Int(s.Index));Attr("data-source-column",Int(s.SourceColumn));}

    private void DrawDualAxis(CancellationToken stop)
    {
        var m=input.DualAxis;var box=m.Box;
        Text(m.Title,85,102,"heading",46);Text((m.Chinese?"来源文件：":"Source file: ")+m.SourceName,85,153,"source-file");
        Rectangle(box,"none",Axis,"axes-frame");
        if(m.Pick!=null)Segment(new PointF(m.Pick.At.X,box.Top),new PointF(m.Pick.At.X,box.Bottom),Axis,2,"dual-time-cursor",true);
        foreach(var s in m.Sides)
        {
            stop.ThrowIfCancellationRequested();
            Open("g");Class("dual-segments");DualRole(s);
            foreach(var line in s.Edges)
            {
                stop.ThrowIfCancellationRequested();Segment(line.A,line.B,s.ColorHex,4,"dual-observed-segment");
            }
            End();
        }
        foreach(var s in m.Sides)
        {
            stop.ThrowIfCancellationRequested();
            Open("g");Class("dual-channel");DualRole(s);
            int label=s.Right?2315:85;string align=s.Right?"end":"start";
            Open("g");Class("dual-labels");Attr("fill",s.ColorHex);
            Text(s.Label,label,215,"dual-axis-unit",29,align);Text(s.Name+" · "+s.Count,label,260,"dual-channel-count",25,align);
            if(s.NoValues.Length!=0)Text(s.NoValues,label,311,"dual-empty-axis",25,align);
            Text(s.Right?(m.Chinese?"右 Y":"Right Y"):(m.Chinese?"左 Y":"Left Y"),
                box.Left-20,box.Bottom+23+s.Index*DualAxisPlotExport.GapPitch,"dual-gap-lane",23,"end");
            foreach(var tick in s.Ticks)
            {
                float x=s.Right?box.Right:box.Left;
                Segment(new PointF(x,tick.Y),new PointF(x+(s.Right?12:-12),tick.Y),s.ColorHex,3,"dual-reading-tick");
                Text(tick.Caption,x+(s.Right?22:-22),tick.Y+9,"dual-reading-label",25,s.Right?"start":"end");
            }
            End();
            foreach(var gap in s.Gaps)
            {
                Open("g");Class("dual-missing-bin");Attr("data-bucket",Int(gap.Bucket));Attr("data-missing",Int(gap.Missing));
                Rectangle(gap.Area,s.ColorHex);End();
            }
            foreach(var mark in s.Marks)
            {
                stop.ThrowIfCancellationRequested();
                var p=mark.At;int r=s.Radius;
                Open("g");Class("dual-source-marker");Attr("data-marker",Int(mark.Id));Attr("data-local",Int(mark.Local));
                Attr("data-bucket",Int(mark.Bin));Attr("data-kind",mark.Kind);
                if(mark.Style==ScienceMark.MixedGap)Rectangle(new RectangleF(p.X-r,p.Y-r,2*r,2*r),"none",s.ColorHex);
                else if(mark.Style==ScienceMark.Envelope)
                {
                    Open("polygon");Attr("points",XY(new PointF(p.X,p.Y-r))+" "+XY(new PointF(p.X+r,p.Y))+" "+
                        XY(new PointF(p.X,p.Y+r))+" "+XY(new PointF(p.X-r,p.Y)));
                    Attr("fill","none");Stroke(s.ColorHex,3);End();
                }
                else if(s.Right)Dot(p,r,"none",s.ColorHex,3);
                else Dot(p,r,s.ColorHex);
                End();
            }
            End();
        }
        if(m.Pick!=null)
        {
            Open("g");Class("dual-selected");Attr("data-marker",Int(m.Pick.Id));DualRole(m.Sides[m.Pick.Side]);
            Dot(m.Pick.At,16,"none",Ink,3);End();
        }
        if(m.Plan.Left==m.Plan.Right)Text(m.TimeStart,box.Left+box.Width/2,1203,"dual-time-label",26,"middle");
        else
        {
            Text(m.TimeStart,box.Left,1203,"dual-time-label",26);
            Text(m.TimeEnd,box.Right,1203,"dual-time-label",26,"end");
        }
        Text(m.Axis,box.Left+box.Width/2,1252,"dual-time-axis",29,"middle");
        Text(m.Legend,85,1330,"dual-legend",26);Text(m.Rule,85,1382,"dual-rule",26);
        Text(m.PickText,85,1442,"dual-pick-text",26);
    }
}

// Thin UI integration: old figure serialization and atomic cancellation path
// are shared. No request starts or commits from an unrelated visible plan.
internal sealed partial class Workbench
{
    private bool HasExportableDualAxis(DocumentTab doc)
    {
        if(doc==null||doc!=Active||doc.Archive!=null||doc.Science.LogY||!ScienceIndependentActive(doc)||
            pendingCategory!=null||currentCsvRefresh!=null||currentSeries!=null||archiveStop!=null)return false;
        var cfg=doc.Science;
        return cfg.CsvRefresh!=null&&cfg.CsvRefresh.View==cfg.View&&independentPlot.Visible&&
            independentPlot.View==cfg.Independent&&DualAxisPlotExport.Supported(cfg.Independent);
    }

    private FiberPng FreezeDualAxis(DocumentTab doc)
    {
        if(!HasExportableDualAxis(doc))throw new InvalidOperationException("This displayed comparison cannot be saved as a two-axis figure.");
        var cfg=doc.Science;var accepted=cfg.CsvRefresh;
        return new FiberPng(new DualAxisPlotExport(cfg.Independent,cfg.OverlayPoint,appearance.Chinese,accepted.Digest,accepted.Bytes));
    }

    private bool MatchesDualAxis(DocumentTab doc,DualAxisPlotExport frozen)
    {
        if(!HasExportableDualAxis(doc)||HasProcessingMarkers(doc)||OriginalDerivedVisible(doc)||frozen.Chinese!=appearance.Chinese)return false;
        var cfg=doc.Science;
        return cfg.Independent==frozen.Plan&&cfg.View==frozen.Plan.Source&&cfg.OverlayPoint==frozen.Selection&&
            cfg.CsvRefresh.Digest==frozen.Digest&&cfg.CsvRefresh.Bytes==frozen.SourceBytes;
    }
}
