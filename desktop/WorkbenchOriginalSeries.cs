using System;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly Button analyzeSeries=new Button(),inspectSeriesSamples=new Button();
    private ScienceProjectClient frozenScienceClient;
    private SeriesAnalysisTicket currentSeries;

    private sealed class SeriesAnalysisTicket:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly SeriesInputSnapshot Input;
        internal readonly SciencePreview View;
        internal readonly int Selected;
        internal readonly long Revision;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal SeriesAnalysisTicket(DocumentTab owner)
        {
            Owner=owner;Input=owner.Science.OriginalInput;View=owner.Science.View;
            Selected=owner.Science.Channel;Revision=owner.Revision;
        }
        public void Dispose(){Stop.Dispose();}
    }

    private ScienceProjectClient FrozenScienceClient()
    {
        return frozenScienceClient??(frozenScienceClient=new ScienceProjectClient());
    }

    private void InstallOriginalSeries(FlowLayoutPanel commands)
    {
        analyzeSeries.Name="AnalyzeOriginalSeries";inspectSeriesSamples.Name="InspectOriginalSeries";
        ButtonLabel(analyzeSeries,"Analyze values…");analyzeSeries.Width=116;
        ButtonLabel(inspectSeriesSamples,"Source points…");inspectSeriesSamples.Width=111;
        commands.Controls.Add(analyzeSeries);commands.Controls.SetChildIndex(analyzeSeries,3);
        commands.Controls.Add(inspectSeriesSamples);commands.Controls.SetChildIndex(inspectSeriesSamples,4);
        Translate(analyzeSeries,"Analyze values…","分析原值…","Analyze the frozen original column, not chart bins","分析已冻结的原始数据列，不使用绘图统计桶");
        Translate(inspectSeriesSamples,"Source points…","原始记录…","Show original physical cells after analysis","分析后查看原始物理单元格");
        analyzeSeries.Click+=async(o,e)=>await ChooseOriginalSeries();
        inspectSeriesSamples.Click+=(o,e)=>ShowOriginalSeriesSamples();
        Disposed+=(o,e)=>CancelOriginalSeries(null,false);
    }

    private bool OriginalSeriesAvailable(DocumentTab doc)
    {
        if(Disposing||IsDisposed||busy||doc==null||doc!=Active||doc.Archive!=null||
            resultPages==null||resultPages.SelectedTab!=sciencePage||
            pendingScience!=null||pendingFiberPng!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null)return false;
        var state=doc.Science;var v=state.View;
        return v!=null&&v.Legacy==null&&state.OriginalInput!=null&&state.OriginalInput.View==v&&
            !state.LogY&&!ScienceCompareActive(doc)&&state.Channel>=0&&state.Channel<v.Series.Count;
    }

    private OriginalSeriesFrame CurrentOriginalSeriesFrame(DocumentTab doc)
    {
        if(!OriginalSeriesAvailable(doc))return null;
        var o=doc.Science.OriginalResult;
        return o!=null&&o.Channel==doc.Science.Channel&&o.Input==doc.Science.OriginalInput?o:null;
    }

    private void PresentOriginalSeries(DocumentTab doc)
    {
        sciencePlot.SetOriginalSeries(CurrentOriginalSeriesFrame(doc));
    }

    private bool OriginalDerivedVisible(DocumentTab doc)
    {
        // The export lock is independent of pendingFiberPng: during the final
        // publication recheck, an already started export must not bypass it.
        var settings=doc.Science;var result=settings.OriginalResult;
        return result!=null&&result.Smooth.Length!=0&&result.Channel==settings.Channel&&
            result.Input==settings.OriginalInput&&result.Input.View==settings.View&&!settings.LogY&&!ScienceCompareActive(doc);
    }

    private void RefreshOriginalSeriesControls(DocumentTab doc)
    {
        bool ordinary=doc.Archive==null&&doc.Science.View!=null&&doc.Science.View.Legacy==null;
        analyzeSeries.Visible=ordinary;
        analyzeSeries.Enabled=OriginalSeriesAvailable(doc)&&currentSeries==null&&currentCsvRefresh==null;
        inspectSeriesSamples.Visible=ordinary;
        inspectSeriesSamples.Enabled=OriginalSeriesAvailable(doc)&&CurrentOriginalSeriesFrame(doc)!=null;
        if(currentSeries!=null&&currentSeries.Owner==doc&&!currentSeries.Stop.IsCancellationRequested)scienceCancel.Enabled=true;
    }

    private void CancelOriginalSeries(DocumentTab doc,bool clear)
    {
        var job=currentSeries;
        if(job!=null&&(doc==null||job.Owner==doc)&&!job.Stop.IsCancellationRequested)job.Stop.Cancel();
        if(clear&&doc!=null)doc.Science.OriginalResult=null;
    }

    private bool SameOriginalRequest(SeriesAnalysisTicket job)
    {
        return currentSeries==job&&!job.Stop.IsCancellationRequested&&OriginalSeriesAvailable(job.Owner)&&
            job.Owner.Revision==job.Revision&&job.Owner.Science.OriginalInput==job.Input&&job.Owner.Science.View==job.View&&
            job.Owner.Science.Channel==job.Selected;
    }

    private async Task ChooseOriginalSeries()
    {
        var doc=Active;
        if(!OriginalSeriesAvailable(doc)||currentSeries!=null||currentCsvRefresh!=null)return;
        var state=doc.Science;var v=state.View;var input=state.OriginalInput;int idx=state.Channel;long rev=doc.Revision;
        double lo=Math.Max(v.First,v.Start),hi=Math.Min(v.Last,v.End);
        if(lo>hi){ScienceNote(doc,Caption("The displayed time window does not overlap recorded input.","显示时间窗与记录不重叠。"));return;}
        using(var dialog=new ProcessingDialog(appearance.Chinese,lo,hi,0,v.Utc,v.Series[idx].Name))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||!OriginalSeriesAvailable(doc)||doc.Revision!=rev||doc.Science!=state||
                state.Channel!=idx||state.OriginalInput!=input||state.View!=v)return;
            await AnalyzeOriginalSeries(doc,dialog.Smooth,dialog.First,dialog.Last,dialog.Gap,dialog.WidthSamples);
        }
    }

    private async Task<OriginalSeriesFrame> AnalyzeOriginalSeries(DocumentTab doc,bool smooth,double lo,double hi,double? gap,int width)
    {
        if(!OriginalSeriesAvailable(doc)||currentSeries!=null||currentCsvRefresh!=null)return null;
        var view=doc.Science.View;
        if(Double.IsNaN(lo)||Double.IsNaN(hi)||lo>hi||lo<Math.Max(view.Start,view.First)||hi>Math.Min(view.End,view.Last))
        {
            ScienceNote(doc,Caption("Analyze only inside the displayed recorded time window.","处理范围必须在当前图表已记录的时间窗内。"));
            return null;
        }
        using(var job=new SeriesAnalysisTicket(doc))
        {
            currentSeries=job;RefreshScienceControls();
            var ci=CultureInfo.InvariantCulture;var args=new System.Collections.Generic.List<string>{
                "science-series-process",smooth?"smooth":"fit",lo.ToString("R",ci),hi.ToString("R",ci),gap.HasValue?gap.Value.ToString("R",ci):"none"};
            if(smooth)args.Add(width.ToString(ci));
            args.AddRange(job.Input.SourceArguments(job.Selected));
            try{
                var text=await FrozenScienceClient().ReadFrozenSeries(args.ToArray(),job.Input.SendTo,true,job.Stop.Token);
                var frame=await Task.Run(()=>OriginalSeriesFrame.Decode(text,job.Input,job.Selected,smooth,lo,hi,gap,width),job.Stop.Token);
                if(!SameOriginalRequest(job))return null;
                doc.Science.OriginalResult=frame;
                PresentOriginalSeries(doc);ScienceNote(doc,frame.Summary);
                return frame;
            }
            catch(OperationCanceledException){return null;}
            catch(Exception error){
                if(SameOriginalRequest(job))ScienceNote(doc,Caption("No analysis applied; original chart kept. ","未应用分析，保留原图。 ")+ScienceError(error));
                return null;
            }
            finally{
                if(currentSeries==job)currentSeries=null;
                if(!Disposing&&!IsDisposed)RefreshScienceControls();
            }
        }
    }

    private static string ScienceError(Exception error)
    {
        string message=error.GetBaseException().Message;
        if(message.StartsWith("{",StringComparison.Ordinal))
            try{var d=JsonView.Parse(message);var text=d["message"] as string;if(!String.IsNullOrEmpty(text))return text;}
            catch(InvalidDataException){}
        return message;
    }

    private void ShowOriginalSeriesSamples()
    {
        var k=CurrentOriginalSeriesFrame(Active);
        if(k==null)return;
        var ci=CultureInfo.InvariantCulture;
        var msg=new StringBuilder();
        msg.AppendLine(Caption("Original physical cells. Empty measurements are missing; this table does not show derived samples.","原始物理单元格。空值为缺测；此表不含派生数据。"));
        msg.AppendLine((k.Input.Workbook==null?"":k.Input.Workbook.Options.Sheet+"!"+k.Input.Workbook.Options.Range.Text+" · ")+
            Caption("source SHA-256 ","来源 SHA-256 ")+k.Input.Digest);
        msg.AppendLine(Caption("Row / time col / measurement col / original time / measurement [","行 / 时间列 / 测量列 / 原始时间 / 测量 [")+k.Unit+"]");
        foreach(var v in k.Raw)msg.Append(v.Row.ToString(ci)).Append(" / ").Append(v.TimeColumn.ToString(ci)).Append(" / ")
            .Append(v.ValueColumn.ToString(ci)).Append(" / ").Append(v.OriginalTime).Append(" / ").AppendLine(v.OriginalValue??"—");
        using(var dialog=new Form{Text=Caption("Frozen original points","冻结的原始数据点"),StartPosition=FormStartPosition.CenterParent,
            ShowInTaskbar=false,Width=765,Height=460})
        {
            var text=new TextBox{Multiline=true,ReadOnly=true,Dock=DockStyle.Fill,ScrollBars=ScrollBars.Both,WordWrap=false,Text=msg.ToString()};
            dialog.Controls.Add(text);dialog.ShowDialog(this);
        }
    }
}
