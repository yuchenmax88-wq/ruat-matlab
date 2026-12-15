using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Xml;

// Both exporters project the exact same trace segments, measured coordinates
// and status-bearing source cells. The screen is not used as an input surface.
internal sealed class FiberTraceExport
{
    internal readonly Rectangle Bounds=new Rectangle(600,295,1690,910);
    internal readonly ScienceSeries Series;
    internal readonly ScienceTrace Trace;
    internal readonly double Minimum,Maximum;
    private readonly SciencePreview view;

    internal FiberTraceExport(SciencePreview source,int channel)
    {
        view=source;Series=source.Series[channel];Trace=new ScienceTrace(Series);
        Minimum=Trace.Points.Count==0?0:Trace.Points.Min(m=>m.Data.Value);
        Maximum=Trace.Points.Count==0?0:Trace.Points.Max(m=>m.Data.Value);
    }
    internal PointF Project(SciencePoint p)
    {
        return new PointF((float)(Bounds.Left+SciencePlotPanel.Fraction(p.Time,view.First,view.Last)*Bounds.Width),
            (float)(Bounds.Bottom-SciencePlotPanel.Fraction(p.Value,Minimum,Maximum)*Bounds.Height));
    }
}

internal sealed partial class FiberSvg
{
    private const string Ns="http://www.w3.org/2000/svg",Ink="#17222d",Axis="#55697b",Blue="#125890",
        Red="#9e2722",Violet="#702988",Surface="#c4d5e3";
    private const int MaxVectorBytes=12*1024*1024;
    private readonly FiberPng input;
    private const string Clip="url(#plot)";
    private XmlWriter xml;
    private static readonly UTF8Encoding utf8=new UTF8Encoding(false,true);

    internal FiberSvg(FiberPng snapshot){input=snapshot;}
    private static string Point(float x){return x.ToString("R",CultureInfo.InvariantCulture);}
    private static string Number(double x){return x.ToString("G17",CultureInfo.InvariantCulture);}
    private static string Int(int x){return x.ToString(CultureInfo.InvariantCulture);}
    private static string XY(PointF p){return Point(p.X)+","+Point(p.Y);}
    private string L(string en,string zh){return input.Chinese?zh:en;}
    private static string Time(double x){return SciencePlotPanel.ExactTime(x,true);}
    private static string Unit(string x){return x.Length<=82?x:x.Substring(0,80)+"…";}
    private void Open(string name){xml.WriteStartElement(name,Ns);}
    private void End(){xml.WriteEndElement();}
    private void Attr(string n,string v){xml.WriteAttributeString(n,v);}
    private void Float(string n,float x){Attr(n,Point(x));}
    private void Class(string name){if(name!=null)Attr("class",name);}
    private void Stroke(string color,float width)
    {Attr("stroke",color);Float("stroke-width",width);}

    private static string SafeText(string text,bool json=false)
    {
        var chars=new StringBuilder(text.Length);
        for(int i=0;i<text.Length;i++)
        {
            char c=text[i];
            if(i+1<text.Length&&Char.IsSurrogatePair(c,text[i+1])){chars.Append(c).Append(text[++i]);continue;}
            if(XmlConvert.IsXmlChar(c))chars.Append(c);
            else if(json)chars.Append("\\u").Append(((int)c).ToString("x4",CultureInfo.InvariantCulture));
            else chars.Append('\ufffd');
        }
        return chars.ToString();
    }

    private void Text(string value,float x,float y,string key,int size=29,string align="start")
    {
        Open("text");Class(key);Float("x",x);Float("y",y);Attr("font-size",Int(size));Attr("text-anchor",align);
        if(key=="heading")Attr("font-weight","bold");
        xml.WriteString(SafeText(value));End();
    }

    private void Segment(PointF a,PointF b,string ink,float width,string key,bool dotted=false)
    {
        Open("line");Class(key);Float("x1",a.X);Float("y1",a.Y);Float("x2",b.X);Float("y2",b.Y);
        Stroke(ink,width);if(dotted)Attr("stroke-dasharray","3 8");End();
    }

    private void Rectangle(RectangleF bounds,string fill,string stroke=null,string key=null)
    {
        Open("rect");Class(key);Float("x",bounds.Left);Float("y",bounds.Top);
        Float("width",bounds.Width);Float("height",bounds.Height);Attr("fill",fill);
        if(stroke!=null)Stroke(stroke,2);
        End();
    }

    private void Dot(PointF p,float radius,string fill,string stroke=null,float width=4)
    {
        Open("circle");Float("cx",p.X);Float("cy",p.Y);Float("r",radius);Attr("fill",fill);
        if(stroke!=null)Stroke(stroke,width);End();
    }

    private void Triangle(PointF a,PointF b,PointF c,string fill,string stroke,float width,bool faint=false)
    {
        Open("polygon");Attr("points",XY(a)+" "+XY(b)+" "+XY(c));Attr("fill",fill);
        Stroke(stroke,width);if(faint)Attr("stroke-opacity","0.47");
        End();
    }

    private void CellIdentity(ScienceSeries series,LegacyCell cell)
    {
        Attr("data-row",Int(series.SourceRow.Value));
        Attr("data-column",Int(cell.Observation.Column));
        Attr("data-origin",cell.Kind.ToString().ToLowerInvariant());
    }

    private void Marker(ScienceSeries series,LegacyCell cell,PointF p,bool surface,int count=0)
    {
        float k=surface?2.3f:2f;
        Open("g");Class("source-cell");CellIdentity(series,cell);
        switch(cell.Kind)
        {
            case LegacyCellKind.Observed:
                Dot(p,surface?(count>128?1.25f:2f)*k:5,Blue);break;
            case LegacyCellKind.Suspect:
                Rectangle(new RectangleF(p.X-3*k,p.Y-3*k,6*k,6*k),"none",Red);break;
            case LegacyCellKind.Linear:
                Triangle(new PointF(p.X,p.Y-4*k),new PointF(p.X-4*k,p.Y+3*k),new PointF(p.X+4*k,p.Y+3*k),"none",Violet,1.4f*k);break;
            default:
                if(!surface)throw new InvalidOperationException("A 2D missing observation is a gap, not a point.");
                float d=2.5f*k;
                Segment(new PointF(p.X-d,p.Y-d),new PointF(p.X+d,p.Y+d),Axis,k,"missing-arm");
                Segment(new PointF(p.X-d,p.Y+d),new PointF(p.X+d,p.Y-d),Axis,k,"missing-arm");break;
        }
        End();
    }

    private void Selected(ScienceSeries series,LegacyCell cell,PointF p,bool surface)
    {
        Open("g");Class("selected-cell");CellIdentity(series,cell);
        if(surface||cell.Value.HasValue)Dot(p,14,"none",Ink);
        else Segment(new PointF(p.X,p.Y-23),new PointF(p.X,p.Y+2),Ink,4,"selected-gap");
        End();
    }

    private void Trace(CancellationToken stop)
    {
        var data=input.View;
        var model=input.Report==null?new FiberTraceExport(data,input.Channel):input.Report.Geometry;
        var box=model.Bounds;
        var series=model.Series;var trace=model.Trace;
        Rectangle(box,"none",Axis,"axes-frame");
        foreach(var cell in series.LegacyCells)
        {
            if(cell.Original.HasValue)continue;
            float x=model.Project(new SciencePoint(cell.Observation.Time,model.Minimum)).X;
            Open("g");Class("original-gap");CellIdentity(series,cell);
            Segment(new PointF(x,box.Top),new PointF(x,box.Bottom),Red,3,null,true);End();
        }
        foreach(var line in trace.Segments)
            Segment(model.Project(line.A),model.Project(line.B),Blue,3,"observed-segment");
        foreach(var marker in trace.Points)
        {
            stop.ThrowIfCancellationRequested();
            Marker(series,marker.Legacy,model.Project(marker.Data),false);
        }
        if(input.Report!=null)
        {
            var report=input.Report;
            Open("defs");Open("clipPath");Attr("id","c1-plot");Rectangle(box,"white");End();End();
            Open("g");Class("derived-layer");Attr("clip-path","url(#c1-plot)");
            foreach(var center in report.Centers)
            {
                stop.ThrowIfCancellationRequested();
                var at=report.Pixel(center);float r=CapturedFiberReport.Radius;
                Open("g");Class("derived-center");Attr("data-row",Int(report.Analysis.Row));
                Attr("data-column",Int(center.CenterColumn));Attr("data-segment",Int(center.Segment));
                Segment(new PointF(at.X-r,at.Y),new PointF(at.X+r,at.Y),CapturedFiberReport.SvgInk,4,"derived-cross");
                Segment(new PointF(at.X,at.Y-r),new PointF(at.X,at.Y+r),CapturedFiberReport.SvgInk,4,"derived-cross");
                End();
            }
            End();
        }
        if(input.Observation>=0)
        {
            var cell=series.LegacyCells[input.Observation];
            Selected(series,cell,model.Project(new SciencePoint(cell.Observation.Time,cell.Value??model.Minimum)),false);
        }
        Text(L("Source row ","物理行 ")+Int(series.SourceRow.Value)+L(" · distance "," · 距离 ")+Number(series.Distance.Value)+" m",85,203,"distance-summary");
        Text(L("Reading [","读数 [")+Unit(series.Unit)+"]",85,270,"reading-axis");
        if(trace.Points.Count==0)
            Text(L("No valid readings.","没有有效读数。"),box.Left+box.Width/2,750,"empty",29,"middle");
        else
            for(int i=0;i<5;i++)
            {
                if(model.Minimum==model.Maximum&&i!=2)continue;
                double f=i/4.0,value=(1-f)*model.Minimum+f*model.Maximum;
                float y=box.Bottom-(float)(f*box.Height);
                Segment(new PointF(box.Left-12,y),new PointF(box.Left,y),Axis,2,"reading-tick");
                Text(value.ToString("G8",CultureInfo.InvariantCulture),570,y+10,"reading-label",28,"end");
            }
        if(data.First==data.Last)
            Text(Time(data.First),box.Left+box.Width/2,1246,"utc-label",29,"middle");
        else
        {
            Text(Time(data.First),box.Left,1246,"utc-label");
            Text(Time(data.Last),box.Right,1246,"utc-label",29,"end");
        }
        Text(L("Time [UTC]","时间 [UTC]"),box.Left+box.Width/2,1296,"time-axis",29,"middle");
    }

    private void SurfacePlot(FiberSurfaceScene scene,CancellationToken stop)
    {
        var plot=new Rectangle(90,310,FiberPng.Width-180,943);
        var frame=new FiberSurfaceFrame(scene,plot,input.Camera);
        Open("defs");Open("clipPath");Attr("id","plot");Rectangle(plot,"white");End();End();
        Open("g");Class("surface");Attr("clip-path",Clip);
        var t=frame.Transform;
        var a=t.Project(-1,-1,-1).Pixel;var b=t.Project(1,-1,-1).Pixel;
        var c=t.Project(-1,1,-1).Pixel;var d=t.Project(1,1,-1).Pixel;
        var z=t.Project(-1,-1,1).Pixel;
        Segment(a,b,Axis,2.3f,"time-axis-line");
        Segment(a,c,Axis,2.3f,"distance-axis-line");
        Segment(b,d,Axis,2.3f,"floor-border");Segment(c,d,Axis,2.3f,"floor-border");
        if(scene.HasValues)Segment(a,z,Axis,2.3f,"reading-axis-line");
        Open("g");Class("depth-order");
        foreach(int item in frame.BackToFront)
        {
            stop.ThrowIfCancellationRequested();
            if(item<frame.Points.Length)
            {
                var vertex=scene.Vertices[item];
                Marker(vertex.Series,vertex.Cell,frame.Points[item].Pixel,true,frame.Points.Length);
            }
            else
            {
                var face=scene.Faces[item-frame.Points.Length];
                Open("g");Class("raw-face");Attr("data-a",Int(face.A));Attr("data-b",Int(face.B));Attr("data-c",Int(face.C));
                Triangle(frame.Points[face.A].Pixel,frame.Points[face.B].Pixel,frame.Points[face.C].Pixel,Surface,Blue,2.3f,true);
                End();
            }
        }
        End();
        if(input.Observation>=0)
        {
            int i=scene.Index(input.Channel,input.Observation);
            var selected=scene.Vertices[i];Selected(selected.Series,selected.Cell,frame.Points[i].Pixel,true);
        }
        AxisLabel(plot,b,L("Time [s]","时间 [s]"),"time-axis");
        AxisLabel(plot,c,L("Distance [m]","距离 [m]"),"distance-axis");
        if(scene.HasValues)AxisLabel(plot,z,L("Reading [","读数 [")+Unit(scene.Unit)+"]","reading-axis");
        End();
        Text(L("Distance [m]: ","距离 [m]：")+Number(scene.MinDistance)+" … "+Number(scene.MaxDistance)+
            L("   ·   Reading [","   ·   读数 [")+Unit(scene.Unit)+"]: "+
            (scene.HasValues?Number(scene.MinValue)+" … "+Number(scene.MaxValue):L("no reading","无读数")),85,203,"range-summary");
        Text(L("Time [s]: 0 … ","时间 [s]：0 … ")+Number(input.View.Last-input.View.First)+"   ·   t₀ (UTC) = "+
            Time(input.View.First),85,255,"utc-origin");
        Text(L("Faces join only intact original data. × on the floor is missing, not a numeric zero.",
            "仅原始观测完整时连接曲面。底面 × 表示缺测，并非数值零。"),85,1302,"surface-rule");
    }

    private void AxisLabel(Rectangle where,PointF p,string label,string key)
    {
        if(where.Contains((int)p.X,(int)p.Y))
            Text(label,Math.Max(where.Left,Math.Min(where.Right-400,p.X-60)),
                Math.Max(where.Top+38,Math.Min(where.Bottom-13,p.Y+38)),key);
    }

    internal byte[] Render(CancellationToken stop)
    {
        stop.ThrowIfCancellationRequested();
        var scene=input.Is3D?new FiberSurfaceScene(input.View):null;
        using(var stream=new MemoryStream())
        {
            using(xml=XmlWriter.Create(stream,new XmlWriterSettings {Encoding=utf8,Indent=false,CloseOutput=false,CheckCharacters=true}))
            {
                xml.WriteStartDocument();Open("svg");
                Attr("viewBox","0 0 2400 1600");Attr("width","2400");Attr("height","1600");
                Attr("role","img");Attr("aria-labelledby","svg-title svg-desc");
                Open("title");Attr("id","svg-title");xml.WriteString(input.Scatter!=null?input.Scatter.Title:input.Overlay!=null?input.Overlay.Title:input.DualAxis!=null?input.DualAxis.Title:input.View.Workbook!=null?input.Narrow.Title:!input.IsLegacy?L("Recorded CSV trace","CSV 实际采样曲线"):input.Is3D?L("Optical fiber 3D surface","光纤三维曲面"):
                    L("Optical fiber 2D trace","光纤二维曲线"));End();
                Open("desc");Attr("id","svg-desc");xml.WriteString(L("Frozen measured data. See RUAT source metadata.","冻结测量数据，详见 RUAT 来源元数据。"));End();
                Open("metadata");Attr("id","ruat-provenance");xml.WriteString(SafeText(utf8.GetString(input.Metadata(scene,stop,true)),true));End();
                Rectangle(new Rectangle(0,0,FiberPng.Width,FiberPng.Height),"white");
                Open("g");Attr("font-family","Segoe UI, sans-serif");Attr("fill",Ink);
                if(input.Scatter!=null)DrawScatter(stop);
                else if(input.Overlay!=null)DrawOverlay(stop);
                else if(input.DualAxis!=null)DrawDualAxis(stop);
                else if(!input.IsLegacy)DrawNarrow();
                else
                {
                Text(input.Is3D?L("Optical fiber · 3D frozen surface","光纤 · 三维快照曲面"):
                    L("Optical fiber · 2D frozen trace","光纤 · 二维快照曲线"),85,102,"heading",46);
                Text(input.SourceHeading+L(" · physical rows "," · 物理行 ")+
                    Int(input.View.Legacy.FirstRow)+"–"+Int(input.View.Legacy.LastRow)+L(" · fallback offset "," · 缺省时区 ")+
                    input.View.Legacy.Offset,85,153,"source-file");
                if(scene==null)Trace(stop);else SurfacePlot(scene,stop);
                Text(L("● observed  ·  □ raw outside threshold  ·  △ explicit estimate  ·  ",
                    "● 原始实测  ·  □ 超阈值原值  ·  △ 显式估计  ·  ")+(input.Is3D?L("× missing","× 缺测"):L("⋮ original missing","⋮ 原始缺测")),
                    85,1370,"legend");
                if(input.Report!=null)
                {
                    Text(input.Report.Legend(input.Chinese),85,1435,"derived-legend",26);
                    Text(input.Report.Window(input.Chinese),85,1491,"analysis-window",25);
                }
                else if(input.Observation>=0)
                {
                    var source=input.View.Series[input.Channel];var value=source.LegacyCells[input.Observation];var o=value.Observation;
                    Text(L("Selected physical row ","所选物理行 ")+Int(source.SourceRow.Value)+L(", column ","，列 ")+Int(o.Column)+
                        " · "+o.Label+" · "+Time(o.Time)+" · "+Number(source.Distance.Value)+" m",85,1435,"selection");
                    string detail=input.View.Legacy.PointCaption(source,value,input.Chinese);
                    // The full exact caption remains readable via the selector and metadata.
                    // Split the status/anchor portion onto separate lines in the vector image.
                    int first=detail.IndexOf(" · ",StringComparison.Ordinal);
                    int last=detail.LastIndexOf(" · ",StringComparison.Ordinal);
                    Text(first>=0&&last>first?detail.Substring(last+3):detail,85,1491,"selection-value",25);
                }
                }
                End();End();xml.WriteEndDocument();
            }
            stop.ThrowIfCancellationRequested();
            if(stream.Length>MaxVectorBytes)throw new InvalidDataException("The vector figure exceeds its 12 MiB budget.");
            return stream.ToArray();
        }
    }
}
