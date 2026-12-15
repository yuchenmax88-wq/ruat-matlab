using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

// Layout is print-sized, but the point and marker geometry is the same
// ScatterFrame used by the actual workbench plot. No source file access.
internal sealed class ScatterFigure
{
    internal readonly ScatterFrame Frame;
    internal readonly bool Chinese;
    internal ScatterSnapshot View {get{return Frame.View;}}
    internal ScatterFigure(ScatterSnapshot view,int selected,bool chinese)
    {
        if(view==null||selected < -1||selected>=view.Pairs.Count)
            throw new ArgumentException("Invalid frozen XY selection.");
        Frame=new ScatterFrame(view,new Rectangle(490,325,1790,830),selected,5.4f);
        Chinese=chinese;
    }

    internal string L(string en,string zh){return Chinese?zh:en;}
    internal string Title {get{return L("XY scatter · frozen observations","XY 散点 · 冻结实测");}}
    internal string Source {get{return L("Source file: ","来源文件：")+System.IO.Path.GetFileName(View.Path);}}
    internal string Counts
    {
        get{return String.Format(CultureInfo.InvariantCulture,L(
            "Complete pairs: {0} / {1} source rows · missing X only: {2} · Y only: {3} · both: {4}",
            "完整配对：{1} 行中 {0} 对 · 仅缺 X：{2} · 仅缺 Y：{3} · 均缺：{4}"),
            View.Pairs.Count,View.Rows,View.MissingX,View.MissingY,View.MissingBoth);}
    }
    private static string Short(string text,int limit)
    {
        if(text.Length<=limit)return text;
        if(Char.IsHighSurrogate(text[limit-1]))limit--;
        return text.Substring(0,limit)+"…";
    }
    internal string XAxis {get{return Axis(true);}}
    internal string YAxis {get{return Axis(false);}}
    private string Axis(bool x)
    {
        var s=View.Spec;
        return (x?"X":"Y")+L(" (column ","（源列 ")+(x?s.X:s.Y).ToString(CultureInfo.InvariantCulture)+
            L("): ","）：")+Short(x?s.XName:s.YName,58)+" ["+Short(x?s.XUnit:s.YUnit,35)+"]";
    }

    internal string Empty {get{return L("No complete X/Y pairs. Blank coordinates are not plotted.",
        "没有完整的 X/Y 配对。缺测坐标未绘制。");}}
    internal string Legend {get{return L("● complete observed pair · outer ring: coincident coordinates · larger ring: selected row",
        "● 原始完整配对 · 圆环：坐标重合 · 更大圆环：选中的源行");}}
    internal string Rule {get{return L("Original source order and units. No lines, sorting, sampling, interpolation or inferred values.",
        "保留原文件行序与单位。不连线、不排序、不抽样、不插补。");}}
    internal string Selected
    {
        get{
            if(Frame.Selection<0)return L("No selected observation; full precise pairs are in the provenance.","未选择观测；完整精确配对见元数据。");
            var p=View.Pairs[Frame.Selection];int n=View.Coincident(p);
            return L("Selected source row: ","所选源文件物理行：")+p.Row.ToString(CultureInfo.InvariantCulture)+
                (n>1?L(" · coincident original rows: "," · 重合原始行数：")+n.ToString(CultureInfo.InvariantCulture):"");
        }
    }
    internal string SelectedValues
    {
        get{
            if(Frame.Selection<0)return "";
            var p=View.Pairs[Frame.Selection];
            return "X = "+ScatterSnapshot.Exact(p.X)+" "+Short(View.Spec.XUnit,35)+"     Y = "+
                ScatterSnapshot.Exact(p.Y)+" "+Short(View.Spec.YUnit,35);
        }
    }

    internal byte[] Metadata(bool vector,CancellationToken stop)
    {
        var s=View.Spec;var b=Frame.Box;var present=View.Pairs.Count!=0;
        int first=s.Header?2:1;
        var pairs=View.Pairs.Select(p=>{
            stop.ThrowIfCancellationRequested();
            return new {source_row=p.Row,x=NarrowPlotExport.Bits(p.X),y=NarrowPlotExport.Bits(p.Y)};
        }).ToArray();
        var groups=View.CoincidenceGroups.Select(g=>{
            stop.ThrowIfCancellationRequested();
            return g.Select(i=>View.Pairs[i].Row).ToArray();
        }).ToArray();
        var record=new {
            schema=vector?"ruat-scatter-svg/1":"ruat-scatter-png/1",mode="xy_scatter",width=FiberPng.Width,height=FiberPng.Height,
            source_file=System.IO.Path.GetFileName(View.Path),delimiter=s.Delimiter,header=s.Header,
            source_row_first=first,source_row_last=first+View.Rows-1,source_rows=View.Rows,
            complete_pairs=pairs.Length,missing_x_only=View.MissingX,missing_y_only=View.MissingY,missing_both=View.MissingBoth,
            sampled=false,connected=false,plot_box=new[]{b.Left,b.Top,b.Width,b.Height},
            axes=new[]{
                new {axis="x",column=s.X,name=s.XName,unit=s.XUnit,scale="linear",
                    minimum=present?NarrowPlotExport.Bits(View.XLow):null,maximum=present?NarrowPlotExport.Bits(View.XHigh):null},
                new {axis="y",column=s.Y,name=s.YName,unit=s.YUnit,scale="linear",
                    minimum=present?NarrowPlotExport.Bits(View.YLow):null,maximum=present?NarrowPlotExport.Bits(View.YHigh):null}
            },
            rows_at_coincident_coordinates=groups,selected_source_row=Frame.Selection<0?(int?)null:View.Pairs[Frame.Selection].Row,
            row_rule="One marker per complete source row, in physical order. Blank coordinates contribute only to the disjoint omission counts.",
            coincidence_rule="Rows at the same numerical X/Y coordinate; original bits, including signed zero, remain in each pair.",
            binary64="IEEE 754 binary64 bits as 16 hexadecimal digits; null axis limits when there are no complete pairs.",
            pairs=pairs
        };
        const int limit=2*1024*1024;
        var json=new JavaScriptSerializer{MaxJsonLength=limit,RecursionLimit=24}.Serialize(record);
        var bytes=new UTF8Encoding(false,true).GetBytes(json);stop.ThrowIfCancellationRequested();
        if(bytes.Length>limit)throw new InvalidDataException("Scatter provenance exceeds its 2 MiB limit.");
        return bytes;
    }
}

internal sealed partial class FiberPng
{
    private void DrawScatter(Graphics g,Font title,Font body,Font small,Brush text,CancellationToken stop)
    {
        var m=Scatter;var f=m.Frame;var b=f.Box;var v=f.View;
        Text(g,m.Title,title,text,85,52,2230,65);
        Heading(g,m.Source,body,text,126);Heading(g,m.Counts,small,text,176);
        Heading(g,m.YAxis,body,text,254);
        using(var axis=new Pen(Axis,2))g.DrawRectangle(axis,b);
        if(v.Pairs.Count==0)
            Text(g,m.Empty,body,text,b.Left,b.Top+b.Height/2-25,b.Width,50,StringAlignment.Center);
        else
        {
            f.PaintMarks(g,Blue,Ink,stop);
            if(v.XLow==v.XHigh)
                Text(g,ScatterFrame.Tick(v.XLow,v.XLow,v.XHigh),small,text,b.Left,1175,b.Width,40,StringAlignment.Center);
            else
            {
                Text(g,ScatterFrame.Tick(v.XLow,v.XLow,v.XHigh),small,text,b.Left,1175,b.Width/2,40);
                Text(g,ScatterFrame.Tick(v.XHigh,v.XLow,v.XHigh),small,text,b.Left+b.Width/2,1175,b.Width/2,40,StringAlignment.Far);
            }
            if(v.YLow==v.YHigh)
                Text(g,ScatterFrame.Tick(v.YLow,v.YLow,v.YHigh),small,text,62,b.Top+b.Height/2-18,b.Left-87,38,StringAlignment.Far);
            else
            {
                Text(g,ScatterFrame.Tick(v.YHigh,v.YLow,v.YHigh),small,text,62,b.Top-18,b.Left-87,38,StringAlignment.Far);
                Text(g,ScatterFrame.Tick(v.YLow,v.YLow,v.YHigh),small,text,62,b.Bottom-18,b.Left-87,38,StringAlignment.Far);
            }
        }
        Text(g,m.XAxis,body,text,b.Left,1225,b.Width,52,StringAlignment.Center);
        Heading(g,m.Legend,small,text,1300);Heading(g,m.Rule,small,text,1350);
        Heading(g,m.Selected,small,text,1417);Heading(g,m.SelectedValues,small,text,1464);
    }
}

internal sealed partial class FiberSvg
{
    private void DrawScatter(CancellationToken stop)
    {
        var m=input.Scatter;var f=m.Frame;var b=f.Box;var v=f.View;
        Text(m.Title,85,102,"heading",46);
        Text(m.Source,85,153,"source-file");Text(m.Counts,85,203,"pair-counts",26);
        Text(m.YAxis,85,285,"axis-y");
        Rectangle(b,"none",Axis,"axes-frame");
        if(v.Pairs.Count==0)
            Text(m.Empty,b.Left+b.Width/2,b.Top+b.Height/2,"empty",29,"middle");
        else
        {
            for(int i=0;i<v.Pairs.Count;i++)
            {
                stop.ThrowIfCancellationRequested();
                Open("g");Class("source-pair");Attr("data-row",Int(v.Pairs[i].Row));
                Dot(f.At(i),f.MarkerRadius,Blue);End();
            }
            foreach(var group in v.CoincidenceGroups)
            {
                stop.ThrowIfCancellationRequested();
                Open("g");Class("coincidence");Attr("data-rows",String.Join(" ",group.Select(i=>Int(v.Pairs[i].Row))));
                Dot(f.At(group[0]),f.CoincidenceRadius,"none",Ink,f.RingWidth);End();
            }
            if(f.Selection>=0)
            {
                Open("g");Class("selected-pair");Attr("data-row",Int(v.Pairs[f.Selection].Row));
                Dot(f.At(f.Selection),f.SelectionRadius,"none",Ink,f.RingWidth);End();
            }
            if(v.XLow==v.XHigh)
                Text(ScatterFrame.Tick(v.XLow,v.XLow,v.XHigh),b.Left+b.Width/2,1204,"tick-x",26,"middle");
            else
            {
                Text(ScatterFrame.Tick(v.XLow,v.XLow,v.XHigh),b.Left,1204,"tick-x",26);
                Text(ScatterFrame.Tick(v.XHigh,v.XLow,v.XHigh),b.Right,1204,"tick-x",26,"end");
            }
            if(v.YLow==v.YHigh)
                Text(ScatterFrame.Tick(v.YLow,v.YLow,v.YHigh),b.Left-24,b.Top+b.Height/2+8,"tick-y",26,"end");
            else
            {
                Text(ScatterFrame.Tick(v.YHigh,v.YLow,v.YHigh),b.Left-24,b.Top+8,"tick-y",26,"end");
                Text(ScatterFrame.Tick(v.YLow,v.YLow,v.YHigh),b.Left-24,b.Bottom+8,"tick-y",26,"end");
            }
        }
        Text(m.XAxis,b.Left+b.Width/2,1260,"axis-x",29,"middle");
        Text(m.Legend,85,1330,"legend",26);Text(m.Rule,85,1380,"plot-rule",26);
        Text(m.Selected,85,1447,"selection",26);Text(m.SelectedValues,85,1494,"selected-values",26);
    }
}
