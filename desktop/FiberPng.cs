using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// Render-only input: no live controls, source file reads, or mutable camera reference.
internal sealed partial class FiberPng
{
    internal const int Width=2400,Height=1600;
    private const int MaxImageBytes=16*1024*1024,MaxMetadataBytes=2*1024*1024;
    private static readonly Color Ink=Color.FromArgb(23,34,45),Axis=Color.FromArgb(85,105,123),
        Blue=Color.FromArgb(18,88,144),Red=Color.FromArgb(158,39,34),Violet=Color.FromArgb(112,41,136);
    internal readonly SciencePreview View;
    internal readonly bool Is3D,Chinese;
    internal readonly int Channel,Observation;
    internal readonly FiberSurfaceCamera Camera;
    internal readonly NarrowPlotExport Narrow;
    internal readonly OverlayPlotExport Overlay;
    internal readonly DualAxisPlotExport DualAxis;
    internal readonly ScatterFigure Scatter;
    internal readonly CapturedFiberReport Report;
    internal bool IsLegacy {get{return View!=null&&View.Legacy!=null;}}

    internal FiberPng(ScatterFigure scatter)
    {
        if(scatter==null)throw new ArgumentNullException("scatter");
        Scatter=scatter;Chinese=scatter.Chinese;Channel=-1;Observation=-1;
    }

    internal FiberPng(OverlayPlotExport overlay)
    {
        if(overlay==null)throw new ArgumentNullException("overlay");
        Overlay=overlay;View=overlay.Plan.Source;Chinese=overlay.Chinese;Channel=-1;Observation=-1;
    }

    internal FiberPng(DualAxisPlotExport figure)
    {
        if(figure==null)throw new ArgumentNullException("figure");
        DualAxis=figure;View=figure.Plan.Source;Chinese=figure.Chinese;Channel=-1;Observation=-1;
    }

    internal FiberPng(SciencePreview view,int channel,int observation,bool surface,FiberSurfaceCamera camera,bool chinese,CapturedFiberReport report=null)
    {
        if(view==null||channel<0||channel>=view.Series.Count||observation<-1||
            (surface&&(!FiberSurfaceScene.Supports(view)||camera==null)))
            throw new InvalidOperationException("Figure export needs a supported frozen CSV view.");
        if(report!=null&&(surface||report.View!=view||report.Geometry.Series!=view.Series[channel]))
            throw new InvalidOperationException("Report must use the exact frozen 2D archived row.");
        Report=report;View=view;Channel=channel;Observation=observation;Is3D=surface;Chinese=chinese;
        if(IsLegacy)
        {
            if(observation>=view.Rows||view.Rows>512)throw new InvalidOperationException("Invalid legacy plot selection.");
        }
        else Narrow=new NarrowPlotExport(view,channel,observation,chinese);
        if(surface)Camera=new FiberSurfaceCamera{Azimuth=camera.Azimuth,Elevation=camera.Elevation,Zoom=camera.Zoom};
    }

    private static string N(double x){return x.ToString("G17",CultureInfo.InvariantCulture);}
    private static string B(double? x){return x.HasValue?unchecked((ulong)BitConverter.DoubleToInt64Bits(x.Value)).ToString("x16",CultureInfo.InvariantCulture):null;}
    private static string Origin(LegacyCell cell){return cell.Kind.ToString().ToLowerInvariant();}
    private string L(string en,string zh){return Chinese?zh:en;}
    internal string SourceHeading
    {
        get{return View.ArchiveCaptureDigest==null?L("Source file: ","来源文件：")+Path.GetFileName(View.Path):
            L("Archived selection (original CSV name not stored)","归档选段（未保留原 CSV 文件名）");}
    }
    private static string Time(double x){return SciencePlotPanel.ExactTime(x,true);}
    private static string Unit(string text){return text.Length<=82?text:text.Substring(0,80)+"… (iTXt)";}

    private object One(ScienceSeries s,LegacyCell c)
    {
        return new {source_row=s.SourceRow,source_column=c.Observation.Column,distance_m=B(s.Distance),
            unit=s.Unit,utc_unix_s=B(c.Observation.Time),origin=Origin(c),original=B(c.Original),
            projected=B(c.Value),left_utc_s=B(c.Left),right_utc_s=B(c.Right)};
    }

    internal byte[] Metadata(FiberSurfaceScene scene,CancellationToken stop,bool vector=false)
    {
        if(Scatter!=null)return Scatter.Metadata(vector,stop);
        if(Overlay!=null)return Overlay.Metadata(vector,stop);
        if(DualAxis!=null)return DualAxis.Metadata(vector,stop);
        if(!IsLegacy)return Narrow.Metadata(stop,vector);
        var legacy=View.Legacy;
        var series=(Is3D?View.Series:View.Series.Skip(Channel).Take(1)).Select(s=>{
            stop.ThrowIfCancellationRequested();
            return new {source_row=s.SourceRow,distance_m=B(s.Distance),cells=s.LegacyCells.Select(c=>
                new string[]{Origin(c),B(c.Original),B(c.Value),B(c.Left),B(c.Right)}).ToArray()};
        }).ToArray();
                string schema=Report==null?(vector?"ruat-legacy-fiber-svg/1":"ruat-legacy-fiber-png/1"):
            (vector?CapturedFiberReport.SvgSchema:CapturedFiberReport.PngSchema);
        var doc=new {schema=schema,mode=Is3D?"3d":"2d",width=Width,height=Height,
            binary64="16 lowercase hexadecimal digits (IEEE 754 bits in conventional big-endian notation); null = absent",
            cell_columns=new[]{"origin","original","projected","left_utc_s","right_utc_s"},
            source_file=View.ArchiveCaptureDigest==null?Path.GetFileName(View.Path):null,source_format="legacy-fiber wide CSV",source_row_first=legacy.FirstRow,
            source_row_last=legacy.LastRow,time_basis="utc_unix_seconds",first_utc_s=B(View.First),last_utc_s=B(View.Last),
            default_offset=legacy.Offset,max_gap_s=B(legacy.Gap),suspect_lower=B(legacy.Minimum),suspect_upper=B(legacy.Maximum),
            unit=View.Series[Channel].Unit,distance_unit="m",selected_source_row=View.Series[Channel].SourceRow,
            selected=Observation<0?null:One(View.Series[Channel],View.Series[Channel].LegacyCells[Observation]),
            camera=Is3D?new {azimuth_rad=Camera.Azimuth,elevation_rad=Camera.Elevation,zoom=Camera.Zoom}:null,
            surface_triangles=scene==null?(int?)null:scene.Faces.Count,
            observations=legacy.Observations.Select(o=>new {source_column=o.Column,identifier=o.Label,original_date=o.Date,
                original_clock=o.Clock,offset=o.Offset,uses_default=o.FromDefault,utc_unix_s=B(o.Time)}).ToArray(),series=series};
        string json=new JavaScriptSerializer {MaxJsonLength=MaxMetadataBytes,RecursionLimit=32}.Serialize(doc);
        // Only the typed archive has these fields; the verified hex digest cannot alter JSON structure.
        if(View.ArchiveCaptureDigest!=null)json=json.Insert(json.Length-1,
            ",\"source_kind\":\"archived_legacy_selection\",\"capture_sha256\":\""+View.ArchiveCaptureDigest+"\"");
        if(Report!=null)
        {
            string extra=new JavaScriptSerializer {MaxJsonLength=MaxMetadataBytes,RecursionLimit=32}.Serialize(Report.Metadata());
            json=json.Insert(json.Length-1,",\"analysis\":"+extra);
        }
        var utf8=new UTF8Encoding(false,true).GetBytes(json);
        if(utf8.Length>MaxMetadataBytes)throw new InvalidDataException("Figure provenance exceeds its 2 MiB limit.");
        return utf8;
    }

    private static void Text(Graphics g,string text,Font font,Brush ink,float x,float y,float width,float height,
        StringAlignment alignment=StringAlignment.Near,bool wrap=false)
    {
        using(var format=new StringFormat{Alignment=alignment,LineAlignment=StringAlignment.Near,
            Trimming=StringTrimming.EllipsisCharacter,FormatFlags=wrap?0:StringFormatFlags.NoWrap})
            g.DrawString(text,font,ink,new RectangleF(x,y,width,height),format);
    }

    private static void Heading(Graphics g,string body,Font font,Brush ink,int y)
    {Text(g,body,font,ink,85,y,Width-170,43);}

    private void Draw2D(Graphics g,Font font,Brush ink)
    {
        var geometry=Report==null?new FiberTraceExport(View,Channel):Report.Geometry;
        var series=geometry.Series;var trace=geometry.Trace;var plot=geometry.Bounds;
        const int ticks=5;
        double min=geometry.Minimum,max=geometry.Maximum;
        Func<SciencePoint,PointF> point=geometry.Project;
        using(var axis=new Pen(Axis,2))
        using(var dotted=new Pen(Red,3){DashStyle=DashStyle.Dot})
        using(var lines=new Pen(Blue,3))
        using(var dots=new SolidBrush(Blue))
        using(var suspect=new Pen(Red,4))
        using(var estimate=new Pen(Violet,4))
        using(var picked=new Pen(Ink,4))
        {
            g.DrawRectangle(axis,plot);
            foreach(double t in trace.LegacyGaps)
            {float x=point(new SciencePoint(t,min)).X;g.DrawLine(dotted,x,plot.Top,x,plot.Bottom);}
            foreach(var segment in trace.Segments)g.DrawLine(lines,point(segment.A),point(segment.B));
            foreach(var marker in trace.Points)
            {
                var p=point(marker.Data);
                if(marker.Mark==ScienceMark.Suspect)g.DrawRectangle(suspect,p.X-8,p.Y-8,16,16);
                else if(marker.Mark==ScienceMark.Estimate)g.DrawPolygon(estimate,new[]{new PointF(p.X,p.Y-9),new PointF(p.X-9,p.Y+7),new PointF(p.X+9,p.Y+7)});
                else g.FillEllipse(dots,p.X-5,p.Y-5,10,10);
            }
            if(Report!=null)
            {
                var state=g.Save();
                try{
                    g.SetClip(plot,CombineMode.Intersect);
                    using(var marker=new Pen(CapturedFiberReport.Ink,4f))
                        foreach(var c in Report.Centers)
                        {
                            var xy=Report.Pixel(c);var r=CapturedFiberReport.Radius;
                            g.DrawLine(marker,xy.X-r,xy.Y,xy.X+r,xy.Y);
                            g.DrawLine(marker,xy.X,xy.Y-r,xy.X,xy.Y+r);
                        }
                }
                finally{g.Restore(state);}
            }
            if(Observation>=0)
            {
                var c=series.LegacyCells[Observation];var xy=point(new SciencePoint(c.Observation.Time,c.Value??min));
                if(c.Value.HasValue)g.DrawEllipse(picked,xy.X-14,xy.Y-14,28,28);
                else g.DrawLine(picked,xy.X,plot.Bottom-23,xy.X,plot.Bottom+2);
            }
            if(trace.Points.Count>0)
            {
                for(int i=0;i<ticks;i++)
                {
                    if(min==max&&i!=2)continue;
                    double f=i/4.0;float y=plot.Bottom-(float)(f*plot.Height);
                    g.DrawLine(axis,plot.Left-12,y,plot.Left,y);
                    double level=(1-f)*min+f*max; // convex combination avoids overflow for extreme opposite endpoints
                    Text(g,(i==0?N(min):i==4?N(max):level.ToString("G8",CultureInfo.InvariantCulture)),font,ink,80,y-19,490,42,StringAlignment.Far);
                }
            }
            else Text(g,L("No valid readings in this trace.","此测距没有有效读数。"),font,ink,plot.Left,plot.Top+plot.Height/2,plot.Width,42,StringAlignment.Center);
        }
        Text(g,L("Reading [","读数 [")+Unit(series.Unit)+"]",font,ink,85,242,Width-170,42);
        if(View.First==View.Last)
            Text(g,Time(View.First),font,ink,plot.Left,1218,plot.Width,44,StringAlignment.Center);
        else
        {
            Text(g,Time(View.First),font,ink,plot.Left,1218,plot.Width/2,44);
            Text(g,Time(View.Last),font,ink,plot.Left+plot.Width/2,1218,plot.Width/2,44,StringAlignment.Far);
        }
        Text(g,L("Time [UTC]","时间 [UTC]"),font,ink,plot.Left,1266,plot.Width,49,StringAlignment.Center);
        Heading(g,L("Source row ","物理行 ")+series.SourceRow+L(" · distance "," · 距离 ")+N(series.Distance.Value)+" m",font,ink,177);
    }

    private void Draw3D(Graphics g,Font font,Brush ink,FiberSurfaceScene scene)
    {
        var plot=new Rectangle(90,310,Width-180,943);
        var frame=new FiberSurfaceFrame(scene,plot,Camera);
        FiberSurfacePanel.DrawScene(g,frame,Observation<0?-1:scene.Index(Channel,Observation),Color.White,Axis,Blue,Red,Violet,Ink,2.3f);
        var t=frame.Transform;
        Action<PointF,string> axisAt=(p,s)=>{
            if(plot.Contains((int)p.X,(int)p.Y))
            {
                float x=Math.Max(plot.Left,Math.Min(plot.Right-360,p.X-60));
                float y=Math.Max(plot.Top,Math.Min(plot.Bottom-44,p.Y+10));
                Text(g,s,font,ink,x,y,360,44);
            }
        };
        axisAt(t.Project(1,-1,-1).Pixel,L("Time [s]","时间 [s]"));
        axisAt(t.Project(-1,1,-1).Pixel,L("Distance [m]","距离 [m]"));
        if(scene.HasValues)axisAt(t.Project(-1,-1,1).Pixel,L("Reading [","读数 [")+Unit(scene.Unit)+"]");
        Heading(g,L("Distance [m]: ","距离 [m]：")+N(scene.MinDistance)+" … "+N(scene.MaxDistance)+"   ·   "+
            L("Reading [","读数 [")+Unit(scene.Unit)+"]: "+
            (scene.HasValues?N(scene.MinValue)+" … "+N(scene.MaxValue):L("no reading","无读数")),font,ink,177);
        Heading(g,L("Time [s]: 0 … ","时间 [s]：0 … ")+N(View.Last-View.First)+"   ·   t₀ (UTC) = "+Time(View.First),font,ink,228);
        Heading(g,L("Mesh only across four original, in-range readings. × at floor means no reading, not zero.",
            "曲面仅连接四角均为合规原值的网格；底面 × 表示缺测，不是零。"),font,ink,1268);
    }

    private byte[] Render(byte[] metadata,FiberSurfaceScene scene,CancellationToken stop)
    {
        using(var bitmap=new Bitmap(Width,Height,PixelFormat.Format32bppRgb))
        using(var graphics=Graphics.FromImage(bitmap))
        using(var title=new Font("Segoe UI",46,FontStyle.Bold,GraphicsUnit.Pixel))
        using(var body=new Font("Segoe UI",29,FontStyle.Regular,GraphicsUnit.Pixel))
        using(var selected=new Font("Segoe UI",26,FontStyle.Regular,GraphicsUnit.Pixel))
        using(var ink=new SolidBrush(Ink))
        using(var raw=new MemoryStream())
        {
            graphics.Clear(Color.White);graphics.SmoothingMode=SmoothingMode.AntiAlias;
            graphics.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            if(Scatter!=null)DrawScatter(graphics,title,body,selected,ink,stop);
            else if(Overlay!=null)DrawOverlay(graphics,title,body,selected,ink,stop);
            else if(DualAxis!=null)DrawDualAxis(graphics,title,body,selected,ink,stop);
            else if(!IsLegacy)DrawNarrow(graphics,title,body,selected,ink);
            else
            {
            Text(graphics,Is3D?L("Optical fiber · 3D frozen surface","光纤 · 三维快照曲面"):
                L("Optical fiber · 2D frozen trace","光纤 · 二维快照曲线"),title,ink,80,54,Width-160,64);
            Heading(graphics,SourceHeading+
                L(" · physical rows "," · 物理行 ")+View.Legacy.FirstRow+"–"+View.Legacy.LastRow+
                L(" · fallback offset "," · 缺省时区 ")+View.Legacy.Offset,body,ink,126);
            if(Is3D)Draw3D(graphics,body,ink,scene);else Draw2D(graphics,body,ink);
            if(Report!=null){
                Heading(graphics,Report.Legend(Chinese),selected,ink,1418);
                Heading(graphics,Report.Window(Chinese),selected,ink,1465);
            }
            Heading(graphics,L("● observed  ·  □ raw outside threshold  ·  △ explicit estimate  ·  ",
                "● 原始实测  ·  □ 超阈值原值  ·  △ 显式估计  ·  ")+(Is3D?L("× missing","× 缺测"):L("⋮ original missing","⋮ 原始缺测")),
                body,ink,1331);
            if(Report==null&&Observation>=0)
                Text(graphics,View.Legacy.PointCaption(View.Series[Channel],View.Series[Channel].LegacyCells[Observation],Chinese),
                    selected,ink,85,1393,Width-170,145,StringAlignment.Near,true);
            else if(Report==null)Heading(graphics,L("No selected observation · exact provenance in PNG metadata.",
                "未选择测次 · 精确数据来源写入 PNG 元数据。"),selected,ink,1393);
            }
            stop.ThrowIfCancellationRequested();
            bitmap.Save(raw,ImageFormat.Png);
            stop.ThrowIfCancellationRequested();
            if(raw.Length<45||raw.Length>MaxImageBytes)throw new InvalidDataException("Unexpected PNG encoder size.");
            // W3C PNG 3: iTXt (uncompressed UTF-8), with CRC over type and data.
            // Insert between IHDR and the remaining chunks; image pixels are unchanged.
            var data=raw.GetBuffer();
            byte[] header={137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82};
            for(int i=0;i<header.Length;i++)if(data[i]!=header[i])throw new InvalidDataException("Unexpected PNG header.");
            byte[] keyword=Encoding.ASCII.GetBytes("RUAT Provenance");
            var png=new byte[checked((int)raw.Length+12+keyword.Length+5+metadata.Length)];
            Buffer.BlockCopy(data,0,png,0,33);
            Put(png,33,(uint)(keyword.Length+5+metadata.Length));
            int type=37;png[type]=(byte)'i';png[type+1]=(byte)'T';png[type+2]=(byte)'X';png[type+3]=(byte)'t';
            Buffer.BlockCopy(keyword,0,png,type+4,keyword.Length);
            int text=type+4+keyword.Length+5;Buffer.BlockCopy(metadata,0,png,text,metadata.Length);
            int crc=text+metadata.Length;Put(png,crc,Crc(png,type,crc));
            Buffer.BlockCopy(data,33,png,crc+4,(int)raw.Length-33);
            stop.ThrowIfCancellationRequested();
            return png;
        }
    }

    private static void Put(byte[] bytes,int at,uint x)
    {for(int i=3;i>=0;i--){bytes[at+i]=(byte)x;x>>=8;}}
    private static uint Crc(byte[] png,int start,int stop)
    {
        uint crc=0xffffffffU;
        for(int i=start;i<stop;i++)
        {
            crc^=png[i];
            for(int bit=0;bit<8;bit++)crc=(crc&1)!=0?(crc>>1)^0xedb88320U:crc>>1;
        }
        return crc^0xffffffffU;
    }

    internal byte[] Render(CancellationToken stop)
    {
        stop.ThrowIfCancellationRequested();
        var scene=Is3D?new FiberSurfaceScene(View):null;
        return Render(Metadata(scene,stop),scene,stop);
    }

    internal static string NewPath(string file,bool vector=false)
    {
        if(String.IsNullOrEmpty(file)||file.Length<7||file.Length>=248||!Char.IsLetter(file[0])||file[1]!=':'||file[2]!='\\')
            throw new InvalidDataException("Choose an absolute local "+(vector?".svg":".png")+" path.");
        string path=Path.GetFullPath(file);
        if(path.Length<7||!Char.IsLetter(path[0])||path[1]!=':'||path[2]!='\\'||path.IndexOf(':',2)>=0||
            !String.Equals(Path.GetExtension(path),vector?".svg":".png",StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Choose a "+(vector?".svg":".png")+" path on a local drive.");
        string stem=Path.GetFileNameWithoutExtension(path).Split('.')[0].TrimEnd(' ').ToUpperInvariant();
        if(stem=="CON"||stem=="PRN"||stem=="AUX"||stem=="NUL"||stem=="CONIN$"||stem=="CONOUT$"||
            (stem.Length==4&&(stem.StartsWith("COM",StringComparison.Ordinal)||stem.StartsWith("LPT",StringComparison.Ordinal))
                &&"0123456789¹²³".Contains(stem.Substring(3))))
            throw new InvalidDataException("A Windows device name is not an export file.");
        var drive=new DriveInfo(Path.GetPathRoot(path));
        if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
            throw new InvalidDataException("Figure export needs a local drive.");
        for(var dir=new DirectoryInfo(Path.GetDirectoryName(path));dir!=null;dir=dir.Parent)
            if(!dir.Exists||(dir.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new IOException("Choose an existing, non-redirected local folder.");
        if(File.Exists(path)||Directory.Exists(path))throw new IOException("An export never replaces an existing item.");
        return path;
    }

    internal static void SaveNew(string file,byte[] bytes,CancellationToken stop,bool vector=false)
    {
        stop.ThrowIfCancellationRequested();
        string path=NewPath(file,vector),temp=Path.Combine(Path.GetDirectoryName(path),(vector?".ruat-svg-":".ruat-png-")+Guid.NewGuid().ToString("N")+".tmp");
        bool owned=false;
        try
        {
            using(var stream=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            {owned=true;stream.Write(bytes,0,bytes.Length);stream.Flush(true);}
            stop.ThrowIfCancellationRequested();
            // Same directory, atomic name publication; File.Move never clobbers.
            File.Move(temp,NewPath(path,vector));owned=false;
        }
        finally{if(owned)File.Delete(temp);}
    }
}
