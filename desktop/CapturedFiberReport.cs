using System;
using System.Drawing;
using System.Globalization;
using System.IO;

internal sealed class CapturedCenter
{
    internal readonly int Segment,FirstColumn,CenterColumn,LastColumn;
    internal readonly double FirstUtc,CenterUtc,LastUtc,Mean;
    internal readonly string Precision;
    internal CapturedCenter(int segment,int first,int center,int last,double from,double time,double to,double value,string precision)
    {Segment=segment;FirstColumn=first;CenterColumn=center;LastColumn=last;FirstUtc=from;CenterUtc=time;LastUtc=to;Mean=value;Precision=precision;}
}

internal sealed class CapturedFiberReport
{
    internal const string PngSchema="ruat-legacy-fiber-processed-png/1",SvgSchema="ruat-legacy-fiber-processed-svg/1";
    internal const string SvgInk="#AA3159";
    internal static readonly Color Ink=Color.FromArgb(0xaa,0x31,0x59);
    internal readonly SciencePreview View;
    internal readonly CaptureProcessingFrame Analysis;
    internal readonly FiberTraceExport Geometry;
    internal readonly CapturedCenter[] Centers;
    internal const float Radius=9f;
    internal CapturedFiberReport(SciencePreview view,int channel,CaptureProcessingFrame analysis)
    {
        if(view==null||view.ArchiveCaptureDigest==null||view.Legacy==null||analysis==null||
            analysis.Capture!=view.ArchiveCaptureDigest||analysis.Width<3||analysis.Details.Length==0||
            analysis.Details.Length>512||channel<0||channel>=view.Series.Count||
            analysis.Row!=view.Series[channel].SourceRow||analysis.Unit!=view.Series[channel].Unit)
            throw new InvalidDataException("Only the displayed single archived fiber row with computed, validated smooth centers may be reported.");
        View=view;Analysis=analysis;Geometry=new FiberTraceExport(view,channel);
        Centers=(CapturedCenter[])analysis.Details.Clone();
        var cells=Geometry.Series.LegacyCells;
        foreach(var c in Centers)
        {
            if(c.CenterUtc<view.First||c.CenterUtc>view.Last||c.Mean<Geometry.Minimum||c.Mean>Geometry.Maximum||
                c.FirstColumn<2||c.LastColumn>cells.Length+1||c.CenterColumn-c.FirstColumn!=analysis.Width/2||
                c.LastColumn-c.CenterColumn!=analysis.Width/2||
                c.FirstUtc!=cells[c.FirstColumn-2].Observation.Time||c.CenterUtc!=cells[c.CenterColumn-2].Observation.Time||
                c.LastUtc!=cells[c.LastColumn-2].Observation.Time)
                throw new InvalidDataException("A derived marker is not an in-domain window anchored to this archived row.");
        }
    }

    internal PointF Pixel(CapturedCenter c)
    {return Geometry.Project(new SciencePoint(c.CenterUtc,c.Mean));}

    internal string Legend(bool chinese)
    {
        return chinese?"十字：完整窗口平滑中心（非原始观测），不连线。"
            :"Cross: centered full-window mean (derived, not a measurement); no connecting lines.";
    }

    internal string Window(bool chinese)
    {
        string a=SciencePlotPanel.ExactTime(Analysis.First,true),z=SciencePlotPanel.ExactTime(Analysis.Last,true);
        string gap=Analysis.Gap.HasValue?Analysis.Gap.Value.ToString("G9",CultureInfo.InvariantCulture)+" s":(chinese?"无":"none");
        return (chinese?"分析窗 UTC：":"Analysis window UTC: ")+a+" → "+z+(chinese?" · 间隔：":" · gap: ")+gap+
            (chinese?" · 样本数/窗：":" · samples/window: ")+Analysis.Width.ToString(CultureInfo.InvariantCulture);
    }

    private static string Bits(double? x)
    {return x.HasValue?unchecked((ulong)BitConverter.DoubleToInt64Bits(x.Value)).ToString("x16",CultureInfo.InvariantCulture):null;}

    internal object Metadata()
    {
        var centers=new object[Centers.Length][];
        for(int i=0;i<centers.Length;i++){
            var c=Centers[i];
            centers[i]=new object[]{c.Segment,c.FirstColumn,c.CenterColumn,c.LastColumn,Bits(c.FirstUtc),Bits(c.CenterUtc),Bits(c.LastUtc),Bits(c.Mean),c.Precision};
        }
        var rect=Geometry.Bounds;var a=Analysis;
        return new {method=CaptureProcessingFrame.SmoothMethod,time_basis="utc_unix_seconds",width=a.Width,source_row=a.Row,
            window_first_utc_s=Bits(a.First),window_last_utc_s=Bits(a.Last),max_analysis_gap_s=Bits(a.Gap),
            observed=a.Observed,missing=a.Missing,suspect=a.Suspect,outside=a.Outside,segments=a.Segments,
            display_domain=new[]{Bits(View.First),Bits(View.Last),Bits(Geometry.Minimum),Bits(Geometry.Maximum)},
            plot_bounds=new[]{rect.Left,rect.Top,rect.Width,rect.Height},
            center_columns=new[]{"segment","first_col","center_col","last_col","first_utc_s","center_utc_s","last_utc_s","mean","precision"},
            centers=centers};
    }
}
