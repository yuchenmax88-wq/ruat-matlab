using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Windows.Forms;

internal sealed class SciencePoint
{
    internal readonly double Time,Value;
    internal SciencePoint(double time,double value){Time=time;Value=value;}
}

internal sealed class ScienceBin
{
    internal int Valid,Missing;
    internal SciencePoint Minimum,Maximum;

    internal static ScienceBin Decode(object raw,double start,double end)
    {
        var fields=JsonView.List(raw);
        if(fields.Count!=4)throw new InvalidDataException("Invalid science bin shape.");
        var bin=new ScienceBin{Valid=SciencePreview.Count(fields[0],0,10000000),Missing=SciencePreview.Count(fields[1],0,10000000),
            Minimum=SciencePreview.DecodePoint(fields[2]),Maximum=SciencePreview.DecodePoint(fields[3])};
        if(bin.Valid==0&&(bin.Minimum!=null||bin.Maximum!=null)||
            bin.Valid>0&&(bin.Minimum==null||bin.Maximum==null||bin.Minimum.Value>bin.Maximum.Value||
                bin.Minimum.Time<start||bin.Minimum.Time>end||bin.Maximum.Time<start||bin.Maximum.Time>end||
                bin.Minimum.Time==bin.Maximum.Time&&bin.Minimum.Value!=bin.Maximum.Value)||
            bin.Valid==1&&(bin.Minimum.Time!=bin.Maximum.Time||bin.Minimum.Value!=bin.Maximum.Value))
            throw new InvalidDataException("Invalid science extrema.");
        return bin;
    }
}

internal sealed class ScienceSeries
{
    internal string Name,Unit;
    internal double? Distance,Mean;
    internal int Valid,Missing;
    internal ScienceBin[] Bins;
    internal int? SourceRow;
    internal LegacyCell[] LegacyCells;

    internal string Caption
    {
        get{return Name+" ["+Unit+"]"+(Distance.HasValue?" · "+Distance.Value.ToString("G17",CultureInfo.InvariantCulture)+" m":"");}
    }
}

internal sealed class SciencePreview
{
    internal readonly string Path;
    internal readonly string ArchiveCaptureDigest;
    internal readonly bool Utc,Automatic;
    internal readonly int Rows,Bins;
    internal readonly double Start,End,First,Last;
    internal readonly List<ScienceSeries> Series=new List<ScienceSeries>();
    internal readonly ScienceLegacy Legacy;
    internal readonly MappedSource Mapping;
    internal readonly WorkbookOrigin Workbook;

    internal SciencePreview(ScienceLegacy legacy,string captureDigest):this(null,legacy)
    {
        if(captureDigest==null||captureDigest.Length!=64)
            throw new InvalidDataException("Missing scientific capture SHA-256.");
        foreach(char ch in captureDigest)
            if(!((ch>='0'&&ch<='9')||(ch>='a'&&ch<='f')))
                throw new InvalidDataException("Invalid scientific capture SHA-256.");
        ArchiveCaptureDigest=captureDigest;
    }

    internal SciencePreview(string path,ScienceLegacy legacy)
    {
        Path=path;Legacy=legacy;Automatic=true;Utc=true;
        Rows=Bins=legacy.Observations.Count;
        First=legacy.Observations[0].Time;Last=legacy.Observations[Rows-1].Time;
        Start=Rows==1?First-1:First;End=Rows==1?Last+1:Last;
        Series.AddRange(legacy.Series);
    }

    internal static int Count(object raw,int minimum,int maximum)
    {
        if(!(raw is int)||(int)raw<minimum||(int)raw>maximum)throw new InvalidDataException("Invalid native science count.");
        return (int)raw;
    }
    internal static double Value(object raw)
    {
        var text=raw as string;
        ulong bits;
        if(text==null||text.Length!=16||!UInt64.TryParse(text,NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture,out bits))
            throw new InvalidDataException("Invalid native science value bits.");
        double value=BitConverter.Int64BitsToDouble(unchecked((long)bits));
        if(Double.IsNaN(value)||Double.IsInfinity(value))throw new InvalidDataException("Expected finite science value.");
        return value;
    }
    internal static SciencePoint DecodePoint(object raw)
    {
        if(raw==null)return null;
        var point=JsonView.List(raw);
        if(point.Count!=2)throw new InvalidDataException("Invalid native science point.");
        return new SciencePoint(Value(point[0]),Value(point[1]));
    }

    internal SciencePreview(string path,IDictionary<string,object> raw,WorkbookOrigin workbook=null)
    {
        if(!Object.Equals(raw["schema"],1)||!Object.Equals(raw["operation"],"science-data")||!Object.Equals(raw["status"],"computed"))
            throw new InvalidDataException("Unexpected native science response. Keep matching app and engine builds together.");
        Path=path;Workbook=workbook;Automatic=(bool)raw["automatic"];
        object mapping;
        if(raw.TryGetValue("mapping",out mapping))Mapping=new MappedSource(JsonView.Map(mapping));
        string axis=(string)raw["time_axis"];
        if(axis!="utc_unix_seconds"&&axis!="numeric_seconds")throw new InvalidDataException("Unknown time axis.");
        Utc=axis=="utc_unix_seconds";
        Rows=Count(raw["rows"],1,10000000);Bins=Count(raw["bins"],1,256);
        Start=Value(raw["start"]);End=Value(raw["end"]);First=Value(raw["first"]);Last=Value(raw["last"]);
        if(Start>=End||Double.IsInfinity(End-Start)||First>Last||
            Automatic&&(First<Start||Last>End))
            throw new InvalidDataException("Invalid native science time window.");
        var seen=new HashSet<string>(StringComparer.Ordinal);
        var series=JsonView.List(raw["series"]);
        if(Mapping!=null&&(series.Count!=1||Mapping.Axis!=axis))throw new InvalidDataException("Invalid mapped stream channels.");
        if(series.Count<1||series.Count>32)throw new InvalidDataException("Invalid native science channels.");
        foreach(object rawSeries in series)
        {
            var s=JsonView.Map(rawSeries);
            var channel=new ScienceSeries{Name=(string)s["name"],Unit=(string)s["unit"],Valid=Count(s["valid"],0,Rows),
                Missing=Count(s["missing"],0,Rows),Distance=s["distance"]==null?(double?)null:Value(s["distance"]),
                Mean=s["mean"]==null?(double?)null:Value(s["mean"]),Bins=new ScienceBin[Bins]};
            if(String.IsNullOrEmpty(channel.Name)||channel.Name.Length>(Mapping==null?48:96)||String.IsNullOrEmpty(channel.Unit)||
                channel.Unit.Length>16384||!seen.Add(channel.Name)||channel.Valid+channel.Missing!=Rows||
                channel.Distance.HasValue&&channel.Distance.Value<0||channel.Mean.HasValue!=(channel.Valid>0))
                throw new InvalidDataException("Invalid native science channel metadata.");
            if(Mapping!=null&&(channel.Name!=Mapping.ValueName||channel.Unit!=Mapping.Unit||channel.Distance.HasValue))
                throw new InvalidDataException("Mapped source and displayed channel do not agree.");
            var envelope=JsonView.List(s["envelope"]);
            if(envelope.Count!=Bins)throw new InvalidDataException("Incorrect native science envelope size.");
            int valid=0,missing=0;
            for(int i=0;i<Bins;i++)
            {
                var bin=ScienceBin.Decode(envelope[i],Start,End);
                channel.Bins[i]=bin;
                if(bin.Valid>channel.Valid-valid||bin.Missing>channel.Missing-missing)throw new InvalidDataException("Native science window counts disagree.");
                valid+=bin.Valid;missing+=bin.Missing;
            }
            if(Automatic&&(valid!=channel.Valid||missing!=channel.Missing))throw new InvalidDataException("Automatic window must contain every raw row.");
            Series.Add(channel);
        }
    }
}

internal enum ScienceMark { Exact, Envelope, MixedGap, Suspect, Estimate }
internal sealed class ScienceMarker
{
    internal readonly SciencePoint Data;
    internal readonly ScienceMark Mark;
    internal readonly LegacyCell Legacy;
    internal readonly int Bucket;
    internal ScienceMarker(SciencePoint data,ScienceMark mark,LegacyCell legacy=null,int bucket=-1)
    {Data=data;Mark=mark;Legacy=legacy;Bucket=bucket;}
}
internal sealed class ScienceConnection
{
    internal readonly SciencePoint A,B;
    internal ScienceConnection(SciencePoint a,SciencePoint b){A=a;B=b;}
}

// Used by OnPaint and the native regression, so the tested segment rules
// are exactly the rules used by the displayed chart.
internal sealed class ScienceTrace
{
    internal readonly List<ScienceMarker> Points=new List<ScienceMarker>();
    internal readonly List<ScienceConnection> Segments=new List<ScienceConnection>();
    internal readonly List<int> Gaps=new List<int>();
    internal readonly List<double> LegacyGaps=new List<double>();
    internal int Valid,Missing,Suspect,Estimated;

    internal ScienceTrace(ScienceSeries series)
    {
        SciencePoint previous=null;
        if(series.LegacyCells!=null)
        {
            foreach(var cell in series.LegacyCells)
            {
                if(cell.Original.HasValue)Valid++;
                else{Missing++;LegacyGaps.Add(cell.Observation.Time);}
                if(!cell.Value.HasValue){previous=null;continue;}
                var point=new SciencePoint(cell.Observation.Time,cell.Value.Value);
                var mark=ScienceMark.Exact;
                if(cell.Kind==LegacyCellKind.Suspect){mark=ScienceMark.Suspect;Suspect++;}
                else if(cell.Kind==LegacyCellKind.Linear){mark=ScienceMark.Estimate;Estimated++;}
                Points.Add(new ScienceMarker(point,mark,cell));
                if(mark==ScienceMark.Exact&&previous!=null)
                    Segments.Add(new ScienceConnection(previous,point));
                previous=mark==ScienceMark.Exact?point:null;
            }
            return;
        }
        for(int i=0;i<series.Bins.Length;i++)
        {
            var bin=series.Bins[i];
            Valid+=bin.Valid;Missing+=bin.Missing;
            if(bin.Missing!=0){Gaps.Add(i);previous=null;}
            if(bin.Valid==0)continue;
            SciencePoint first=bin.Minimum,last=bin.Maximum;
            if(first.Time>last.Time){first=bin.Maximum;last=bin.Minimum;}
            bool two=first.Time!=last.Time;
            // A tie keeps only the first timestamp, even in a two-reading
            // bin. An incomplete bin can't supply verified line endpoints.
            var mark=bin.Missing>0?ScienceMark.MixedGap:
                bin.Valid==1||(bin.Valid==2&&two)?ScienceMark.Exact:ScienceMark.Envelope;
            Points.Add(new ScienceMarker(first,mark,null,i));
            if(two)Points.Add(new ScienceMarker(last,mark,null,i));
            if(mark!=ScienceMark.Exact){previous=null;continue;}
            if(previous!=null&&previous.Time<first.Time)Segments.Add(new ScienceConnection(previous,first));
            if(two)Segments.Add(new ScienceConnection(first,last));
            previous=last;
        }
    }
}

internal sealed class SciencePlotPanel : Control
{
    private SciencePreview current;
    private ScienceSeries series;
    internal ScienceTrace Trace {get;private set;}
    private bool chinese;
    private int activePoint=-1,hoverPoint=-1,legacyRecord=-1;
    private Color frame=Color.SlateGray,trace=Color.SteelBlue,caution=Color.DarkRed,estimate=Color.DarkViolet;
    internal event Action<string> PointChanged;
    internal event Action<int> LegacyObservationChanged;
    internal event Action NarrowPointChanged;
    internal int NarrowPoint {get{return current!=null&&current.Legacy==null?activePoint:-1;}}
    private readonly ToolTip tooltip=new ToolTip();
    private Rectangle plot;
    internal Rectangle PaintedPlotBounds {get{return plot;}}
    private double xmin,xmax,ymin,ymax;
    internal bool LogY {get;private set;}

    // Every occupied bucket retains the true minimum over the displayed
    // window. Do not discard zeros or negatives hidden in a dense bucket.
    internal static bool PositiveWindow(ScienceSeries selected)
    {
        if(selected==null||selected.LegacyCells!=null||selected.Bins==null)return false;
        bool any=false;
        foreach(var b in selected.Bins)
        {
            if(b.Valid==0)continue;
            if(b.Minimum==null||b.Maximum==null||!(b.Minimum.Value>0)||!(b.Maximum.Value>=b.Minimum.Value)||
                Double.IsInfinity(b.Maximum.Value))return false;
            any=true;
        }
        return any;
    }

    internal void SetLogY(bool enabled)
    {
        if(enabled&&!PositiveWindow(series))throw new InvalidOperationException("Log Y requires a positive window.");
        if(LogY==enabled)return;
        LogY=enabled;
        plot=Rectangle.Empty;
        SetHover(-1);
        Invalidate();
    }

    // log(hi / lo) for 0 < lo <= hi. Handle quotient overflow and
    // cancellation when adjacent large doubles have identical logs.
    private static double LogSpan(double lo,double hi)
    {
        double delta=hi-lo;
        if(delta>=lo)
        {
            double wide=hi/lo;
            return Double.IsInfinity(wide)?Math.Log(hi)-Math.Log(lo):Math.Log(wide);
        }
        double ratio=delta/lo,plus=1+ratio;
        return plus==1?ratio:Math.Log(plus)*(ratio/(plus-1));
    }

    internal static double LogFraction(double value,double low,double high)
    {
        if(!(low>0&&value>=low&&value<=high)||Double.IsInfinity(high))
            throw new ArgumentOutOfRangeException("value");
        if(low==high)return 0.5;
        if(value==low)return 0;
        if(value==high)return 1;
        return Math.Max(0,Math.Min(1,LogSpan(low,value)/LogSpan(low,high)));
    }

    private void DrawDecades(Graphics canvas)
    {
        if(!LogY||ymin==ymax||plot.Height<48)return;
        int first=(int)Math.Ceiling(Math.Log10(ymin));
        int last=(int)Math.Floor(Math.Log10(ymax));
        int stride=Math.Max(1,(int)Math.Ceiling((last-first+1)*24.0/plot.Height));
        int lastPixel=plot.Bottom;
        using(var grid=new Pen(frame){DashStyle=System.Drawing.Drawing2D.DashStyle.Dot})
        {
            for(int power=first;power<=last;power+=stride)
            {
                double value=Math.Pow(10,power);
                if(value<=ymin||value>=ymax)continue;
                int y=plot.Bottom-(int)Math.Round(LogFraction(value,ymin,ymax)*plot.Height);
                if(y-plot.Top<19||lastPixel-y<19)continue;
                canvas.DrawLine(grid,plot.Left,y,plot.Right,y);
                TextRenderer.DrawText(canvas,"1E"+power.ToString(CultureInfo.InvariantCulture),Font,
                    new Rectangle(1,y-8,plot.Left-3,17),ForeColor,TextFormatFlags.Right|TextFormatFlags.SingleLine);
                lastPixel=y;
            }
        }
    }

    internal SciencePlotPanel()
    {
        Dock=DockStyle.Fill;DoubleBuffered=true;TabStop=true;
        AccessibleName="Scientific line plot. Left or right selects a recorded point.";
    }

    protected override void Dispose(bool disposing)
    {
        if(disposing)tooltip.Dispose();
        base.Dispose(disposing);
    }

    internal void Present(WorkbenchPalette palette,bool zh)
    {
        chinese=zh;BackColor=palette.Surface;ForeColor=palette.Text;
        frame=palette.Outline;trace=palette.Plot;caution=palette.Caution;estimate=palette.Keyword;
        AccessibleName=zh?"科学二维图。左右方向键查看真实显示点。":
            "Scientific line plot. Left or right selects a recorded point.";
        ReportPoint();
        Invalidate();
    }

    internal void SetChannel(SciencePreview data,int index)
    {
        current=data;series=data==null||index<0||index>=data.Series.Count?null:data.Series[index];
        LogY=false;Trace=series==null?null:new ScienceTrace(series);
        activePoint=hoverPoint=legacyRecord=-1;plot=Rectangle.Empty;tooltip.SetToolTip(this,null);
        ReportPoint();Invalidate();
    }

    internal static string ExactTime(double t,bool utc)
    {
        if(utc&&t>=-62135596800.0&&t<253402300800.0)
        {
            long seconds=(long)Math.Floor(t);
            long tick=(long)Math.Round((t-seconds)*TimeSpan.TicksPerSecond);
            try
            {
                var instant=new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc).AddSeconds(seconds).AddTicks(tick);
                return instant.ToString("yyyy-MM-dd HH:mm:ss.ffffff'Z'",CultureInfo.InvariantCulture);
            }
            catch(ArgumentOutOfRangeException){}
        }
        return t.ToString("G17",CultureInfo.InvariantCulture)+(utc?" Unix s":" s");
    }

    private string Mark(ScienceMark mark)
    {
        if(mark==ScienceMark.Envelope)return chinese?"箱内原始极值":"raw bin extremum";
        if(mark==ScienceMark.MixedGap)return chinese?"含缺测箱的原始极值":"raw extremum in a bin with missing values";
        return chinese?"原始样本":"raw sample";
    }

    internal string PointCaption(int i)
    {
        if(current==null||Trace==null||i<0||i>=Trace.Points.Count)return "";
        var p=Trace.Points[i];
        if(p.Legacy!=null)return current.Legacy.PointCaption(series,p.Legacy,chinese);
        return ExactTime(p.Data.Time,current.Utc)+" · "+p.Data.Value.ToString("G17",CultureInfo.InvariantCulture)+
            " "+series.Unit+" · "+Mark(p.Mark);
    }

    private void ReportPoint()
    {
        var callback=PointChanged;
        if(callback!=null)
            callback(legacyRecord>=0&&series!=null&&series.LegacyCells!=null?
                current.Legacy.PointCaption(series,series.LegacyCells[legacyRecord],chinese):PointCaption(activePoint));
    }
    private void SelectPoint(int i)
    {
        if(Trace==null||i<0||i>=Trace.Points.Count||i==activePoint)return;
        var marker=Trace.Points[i];
        if(marker.Legacy!=null){ShowLegacyObservation(marker.Legacy.Observation.Column-2);return;}
        activePoint=i;
        var callback=NarrowPointChanged;if(callback!=null)callback();
        ReportPoint();Invalidate();
    }

    internal void ShowLegacyObservation(int index)
    {
        if(series==null||series.LegacyCells==null||index<0||index>=series.LegacyCells.Length||index==legacyRecord)return;
        legacyRecord=index;
        activePoint=Trace.Points.FindIndex(p=>p.Legacy==series.LegacyCells[index]);
        ReportPoint();Invalidate();
        var callback=LegacyObservationChanged;
        if(callback!=null)callback(index);
    }

    protected override bool IsInputKey(Keys key)
    {
        if(key==Keys.Left||key==Keys.Right)return true;
        return base.IsInputKey(key);
    }
    protected override void OnKeyDown(KeyEventArgs e)
    {
        if(series!=null&&series.LegacyCells!=null&&(e.KeyCode==Keys.Left||e.KeyCode==Keys.Right)&&e.Modifiers==Keys.None)
        {
            int i=legacyRecord<0?0:Math.Max(0,Math.Min(series.LegacyCells.Length-1,legacyRecord+(e.KeyCode==Keys.Left?-1:1)));
            ShowLegacyObservation(i);e.Handled=true;e.SuppressKeyPress=true;
        }
        else if(Trace!=null&&Trace.Points.Count>0&&(e.KeyCode==Keys.Left||e.KeyCode==Keys.Right)&&e.Modifiers==Keys.None)
        {
            int i=activePoint<0?0:Math.Max(0,Math.Min(Trace.Points.Count-1,activePoint+(e.KeyCode==Keys.Left?-1:1)));
            SelectPoint(i);e.Handled=true;e.SuppressKeyPress=true;
        }
        base.OnKeyDown(e);
    }
    protected override void OnMouseDown(MouseEventArgs e)
    {
        if(e.Button==MouseButtons.Left){Focus();PickPoint(e.Location);}
        base.OnMouseDown(e);
    }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        PickPoint(e.Location);
        base.OnMouseMove(e);
    }
    protected override void OnMouseLeave(EventArgs e)
    {
        SetHover(-1);
        base.OnMouseLeave(e);
    }

    private void SetHover(int index)
    {
        if(hoverPoint==index)return;
        hoverPoint=index;
        tooltip.SetToolTip(this,index<0?null:PointCaption(index));
    }
    private void PickPoint(Point cursor)
    {
        // GDI paints boundary centers at Right and Bottom; Rectangle.Contains
        // excludes both. Accept exactly those pixels, not the outside margin.
        if(Trace==null||plot.IsEmpty||cursor.X<plot.Left||cursor.X>plot.Right||
            cursor.Y<plot.Top||cursor.Y>plot.Bottom){SetHover(-1);return;}
        float best=144;
        int bestIndex=-1;
        for(int i=0;i<Trace.Points.Count;i++)
        {
            var at=Pixel(Trace.Points[i].Data);
            float dx=at.X-cursor.X,dy=at.Y-cursor.Y;
            float distance=dx*dx+dy*dy;
            if(distance<best){bestIndex=i;best=distance;}
        }
        SetHover(bestIndex);
        if(bestIndex>=0)SelectPoint(bestIndex);
    }

    internal static double Fraction(double value,double low,double high)
    {
        if(low==high)return 0.5;
        var span=high-low;
        return Double.IsInfinity(span)?(value*0.5-low*0.5)/(high*0.5-low*0.5):(value-low)/span;
    }
    private PointF Pixel(SciencePoint point)
    {
        return new PointF((float)(plot.Left+Fraction(point.Time,xmin,xmax)*plot.Width),
            (float)(plot.Bottom-(LogY?LogFraction(point.Value,ymin,ymax):Fraction(point.Value,ymin,ymax))*plot.Height));
    }

    private CaptureProcessingFrame originalRowProcessing;
    private OriginalSeriesFrame originalSeries;
    internal PointF[] DrawnOriginalSeries {get;private set;}

    internal void SetOriginalSeries(OriginalSeriesFrame next)
    {
        if(next!=null&&(current==null||next.Input.View!=current||next.Input.View.Series[next.Channel]!=series))next=null;
        if(next==originalSeries)return;
        originalSeries=next;DrawnOriginalSeries=null;Invalidate();
    }

    private void DrawOriginalSeries(Graphics g)
    {
        DrawnOriginalSeries=null;
        if(originalSeries==null||originalSeries.Width==0||current!=originalSeries.Input.View||
            series!=current.Series[originalSeries.Channel]||LogY)return;
        var saved=g.Save();var painted=new List<PointF>();
        try{
            g.SetClip(plot,System.Drawing.Drawing2D.CombineMode.Intersect);
            using(var pen=new Pen(ProcessingInk,2f))
                foreach(var value in originalSeries.Smooth)
                {
                    if(value.Time<xmin||value.Time>xmax||value.Value<ymin||value.Value>ymax)continue;
                    var xy=Pixel(value);
                    g.DrawLine(pen,xy.X-4,xy.Y,xy.X+4,xy.Y);
                    g.DrawLine(pen,xy.X,xy.Y-4,xy.X,xy.Y+4);
                    painted.Add(xy);
                }
        }
        finally{g.Restore(saved);}
        DrawnOriginalSeries=painted.ToArray();
    }
    internal PointF[] DrawnProcessingMarkers {get;private set;}
        internal Color ProcessingInk {get{return SystemInformation.HighContrast?ForeColor:
        originalRowProcessing!=null?CapturedFiberReport.Ink:Color.MediumVioletRed;}}

    internal void SetCaptureProcessing(CaptureProcessingFrame next)
    {
        if(next!=null&&(series==null||current==null||next.Capture!=current.ArchiveCaptureDigest||series.SourceRow!=next.Row))
            next=null;
        if(originalRowProcessing==next)return;
        originalRowProcessing=next;
        DrawnProcessingMarkers=null;
        Invalidate();
    }

    private void DrawCaptureProcessing(Graphics g)
    {
        DrawnProcessingMarkers=null;
        if(originalRowProcessing==null||originalRowProcessing.Width==0||series==null||current==null||
            current.ArchiveCaptureDigest!=originalRowProcessing.Capture||series.SourceRow!=originalRowProcessing.Row)return;
        var drawn=new List<PointF>();
        var graphicsState=g.Save();
        try
        {
            g.SetClip(plot,System.Drawing.Drawing2D.CombineMode.Intersect);
            using(var pen=new Pen(ProcessingInk,2f))
                foreach(var point in originalRowProcessing.Smooth)
                {
                    if(point.Time<xmin||point.Time>xmax||point.Value<ymin||point.Value>ymax)continue;
                    var q=Pixel(point);
                    // Only marks on actual window centers; never connect a
                    // fit or smooth across missing data and never alter raw pickers.
                    g.DrawLine(pen,q.X-4,q.Y,q.X+4,q.Y);
                    g.DrawLine(pen,q.X,q.Y-4,q.X,q.Y+4);
                    drawn.Add(q);
                }
        }
        finally{g.Restore(graphicsState);}
        DrawnProcessingMarkers=drawn.ToArray();
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        plot=Rectangle.Empty;DrawnProcessingMarkers=null;
        var caption=series==null?(chinese?"选择本机 CSV，显示实际时序。":"Choose a local CSV to display a recorded time series."):series.Caption;
        if(LogY)caption=(chinese?"对数 Y (log10) · ":"Log Y (log10) · ")+caption;
        bool compact=Height<155;
        int top=compact?21:31,bottomMargin=compact?35:48;
        TextRenderer.DrawText(e.Graphics,caption,Font,new Rectangle(8,2,Math.Max(1,Width-16),top-4),ForeColor,
            TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|TextFormatFlags.VerticalCenter);
        if(series==null||Width<185||Height-top-bottomMargin<16)return;
        plot=new Rectangle(74,top,Width-91,Height-top-bottomMargin);
        if(current.Automatic&&current.First==current.Last)xmin=xmax=current.First;
        else{xmin=current.Start;xmax=current.End;}
        ymin=ymax=0;
        if(Trace.Points.Count>0)
        {
            ymin=ymax=Trace.Points[0].Data.Value;
            foreach(var p in Trace.Points){ymin=Math.Min(ymin,p.Data.Value);ymax=Math.Max(ymax,p.Data.Value);}
        }
        int labelWidth=71;
        if(LogY)
        {
            // Near-equal endpoints may need all 17 digits to disambiguate.
            string a=ymin.ToString("G17",CultureInfo.InvariantCulture),b=ymax.ToString("G17",CultureInfo.InvariantCulture);
            int want=Math.Max(TextRenderer.MeasureText(e.Graphics,a,Font).Width,TextRenderer.MeasureText(e.Graphics,b,Font).Width);
            labelWidth=Math.Max(labelWidth,Math.Min(Width-100,want+3));
            plot=new Rectangle(labelWidth+3,top,Width-labelWidth-20,Height-top-bottomMargin);
            DrawDecades(e.Graphics);
        }
        using(var stroke=new Pen(trace,1.5f))
        using(var axes=new Pen(frame))
        using(var pointInk=new SolidBrush(trace))
        using(var warn=new Pen(caution,1.5f))
        using(var estimation=new Pen(estimate,1.5f))
        using(var rawGap=new Pen(caution,1){DashStyle=System.Drawing.Drawing2D.DashStyle.Dot})
        using(var missing=new SolidBrush(Color.FromArgb(35,caution)))
        using(var focusInk=new Pen(ForeColor,1.5f))
        {
            foreach(int gap in Trace.Gaps)
            {
                float left=plot.Left+(float)gap*plot.Width/current.Bins;
                float right=plot.Left+(float)(gap+1)*plot.Width/current.Bins;
                e.Graphics.FillRectangle(missing,left,plot.Top,Math.Max(1,right-left),plot.Height);
                e.Graphics.DrawLine(warn,left,plot.Bottom-4,right,plot.Bottom-4);
            }
            foreach(double time in Trace.LegacyGaps)
            {
                var x=Pixel(new SciencePoint(time,ymin)).X;
                e.Graphics.DrawLine(rawGap,x,plot.Top,x,plot.Bottom);
            }
            e.Graphics.DrawRectangle(axes,plot);
            foreach(var segment in Trace.Segments)e.Graphics.DrawLine(stroke,Pixel(segment.A),Pixel(segment.B));
            foreach(var marker in Trace.Points)
            {
                var xy=Pixel(marker.Data);
                if(marker.Mark==ScienceMark.MixedGap||marker.Mark==ScienceMark.Suspect)
                    e.Graphics.DrawRectangle(warn,xy.X-3,xy.Y-3,6,6);
                else if(marker.Mark==ScienceMark.Estimate)
                    e.Graphics.DrawPolygon(estimation,new[]{new PointF(xy.X,xy.Y-4),new PointF(xy.X+4,xy.Y+3),new PointF(xy.X-4,xy.Y+3)});
                else if(marker.Mark==ScienceMark.Envelope)
                    e.Graphics.DrawPolygon(stroke,new[]{new PointF(xy.X,xy.Y-3),new PointF(xy.X+3,xy.Y),
                        new PointF(xy.X,xy.Y+3),new PointF(xy.X-3,xy.Y)});
                else e.Graphics.FillEllipse(pointInk,xy.X-2,xy.Y-2,4,4);
            }
            DrawCaptureProcessing(e.Graphics);
        DrawOriginalSeries(e.Graphics);
            if(activePoint>=0&&activePoint<Trace.Points.Count)
            {
                var mark=Pixel(Trace.Points[activePoint].Data);
                e.Graphics.DrawEllipse(focusInk,mark.X-5,mark.Y-5,10,10);
            }
            else if(legacyRecord>=0)
            {
                var mark=Pixel(new SciencePoint(series.LegacyCells[legacyRecord].Observation.Time,ymin));
                e.Graphics.DrawLine(focusInk,mark.X,plot.Bottom-8,mark.X,plot.Bottom);
            }
        }
        int half=plot.Width/2;
        var txFlags=TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis;
        string from=ExactTime(xmin,current.Utc),to=ExactTime(xmax,current.Utc);
        if(xmin==xmax)
            TextRenderer.DrawText(e.Graphics,from,Font,new Rectangle(plot.Left,plot.Bottom+4,plot.Width,19),ForeColor,txFlags|TextFormatFlags.HorizontalCenter);
        else
        {
            TextRenderer.DrawText(e.Graphics,from,Font,new Rectangle(plot.Left,plot.Bottom+4,half,19),ForeColor,txFlags);
            TextRenderer.DrawText(e.Graphics,to,Font,new Rectangle(plot.Left+half,plot.Bottom+4,plot.Width-half,19),ForeColor,txFlags|TextFormatFlags.Right);
        }
        TextRenderer.DrawText(e.Graphics,current.Utc?(chinese?"时间 [UTC]":"Time [UTC]"):(chinese?"时间 [s]":"Time [s]"),Font,
            new Rectangle(plot.Left,plot.Bottom+(compact?19:23),plot.Width,compact?15:20),ForeColor,txFlags|TextFormatFlags.HorizontalCenter);
        if(Trace.Points.Count>0)
        {
            string lo=ymin.ToString("G7",CultureInfo.InvariantCulture),hi=ymax.ToString("G7",CultureInfo.InvariantCulture);
            if(lo==hi&&ymin!=ymax){lo=ymin.ToString("G17",CultureInfo.InvariantCulture);hi=ymax.ToString("G17",CultureInfo.InvariantCulture);}
            var flags=txFlags|TextFormatFlags.Right;
            if(ymin==ymax)TextRenderer.DrawText(e.Graphics,lo,Font,new Rectangle(1,plot.Top+plot.Height/2-8,labelWidth,17),ForeColor,flags);
            else
            {
                TextRenderer.DrawText(e.Graphics,hi,Font,new Rectangle(1,plot.Top-6,labelWidth,17),ForeColor,flags);
                TextRenderer.DrawText(e.Graphics,lo,Font,new Rectangle(1,plot.Bottom-9,labelWidth,17),ForeColor,flags);
            }
        }
        else TextRenderer.DrawText(e.Graphics,chinese?"窗口内没有有效读数":"No valid readings in this window.",Font,plot,ForeColor,
            txFlags|TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);
        if(Focused)ControlPaint.DrawFocusRectangle(e.Graphics,new Rectangle(1,1,Width-2,Height-2),ForeColor,BackColor);
    }
}
