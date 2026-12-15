using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly Button refreshCommittedCsv=new Button();
    private CsvRefreshRequest currentCsvRefresh;
#if RUAT_REFRESH_PROBE
    // Only the isolated test harness defines this symbol. No handler or
    // alternate parser is present in an ordinary workbench build.
    internal Func<FrozenScienceTable,Func<Task<SciencePreview>>,Task<SciencePreview>> TestRefreshGate;
#endif

    private sealed class CommittedCsv
    {
        internal readonly SciencePreview View;
        internal readonly string Path,Start,End,Digest;
        internal readonly int Bins,Bytes;

        internal CommittedCsv(SciencePreview view,FrozenScienceTable table,string start,string end,int bins)
        {
            View=view;Path=table.Path;Digest=table.Digest;Bytes=table.Length;Bins=bins;
            Start=String.IsNullOrWhiteSpace(start)?null:start.Trim();
            End=String.IsNullOrWhiteSpace(end)?null:end.Trim();
        }
    }

    private sealed class CsvRefreshRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly CommittedCsv Accepted;
        internal readonly long Revision;
        internal readonly int Channel;
        internal readonly CsvWatch Automatic;
        internal readonly TaskCompletionSource<bool> Complete=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal CsvRefreshRequest(DocumentTab owner,CsvWatch monitor)
        {
            Owner=owner;Accepted=owner.Science.CsvRefresh;Revision=owner.Revision;Channel=owner.Science.Channel;Automatic=monitor;
        }
        public void Dispose(){Stop.Dispose();}
    }

    private void InstallCsvRefresh(FlowLayoutPanel commands)
    {
        refreshCommittedCsv.Name="RefreshCommittedCsv";
        ButtonLabel(refreshCommittedCsv,"Refresh CSV now");refreshCommittedCsv.Width=126;
        commands.Controls.Add(refreshCommittedCsv);commands.Controls.SetChildIndex(refreshCommittedCsv,2);
        Translate(refreshCommittedCsv,"Refresh CSV now","立即刷新 CSV","Manually re-read the currently displayed ordinary CSV, using its last accepted settings",
            "手动重读当前已确认的普通 CSV，沿用图表上次接受的设置");
        refreshCommittedCsv.Click+=async(o,e)=>await RequestManualCsvRefresh();
        Disposed+=(o,e)=>CancelRefresh(null);
    }

    private bool CanRefreshOrdinaryCsv(DocumentTab doc,bool starting=true)
    {
        if(Disposing||IsDisposed||doc==null||doc!=Active||busy||doc.Archive!=null||
            resultPages==null||resultPages.SelectedTab!=sciencePage||
            pendingScience!=null||starting&&pendingFiberPng!=null||currentSeries!=null||pendingScatter!=null||pendingHistogram!=null||
            pendingCategory!=null)return false;
        var state=doc.Science;var current=state.View;var accepted=state.CsvRefresh;
        return current!=null&&accepted!=null&&accepted.View==current&&current.Legacy==null&&
            current.Workbook==null&&current.Mapping==null&&!state.LogY&&!ScienceCompareActive(doc);
    }

    private void RefreshCsvControls(DocumentTab doc)
    {
        refreshCommittedCsv.Visible=doc.Archive==null&&doc.Science.CsvRefresh!=null;
        refreshCommittedCsv.Enabled=!manualRefreshHandoff&&CanRefreshOrdinaryCsv(doc)&&
            (currentCsvRefresh==null||currentCsvRefresh.Automatic!=null&&currentCsvRefresh.Owner==doc);
        if(currentCsvRefresh!=null&&currentCsvRefresh.Owner==doc&&!currentCsvRefresh.Stop.IsCancellationRequested)
            scienceCancel.Enabled=true;
    }

    private void CancelRefresh(DocumentTab owner)
    {
        manualRefreshEpoch++;
        if(csvWatch!=null&&(owner==null||owner==csvWatch.Owner))StopCsvWatch();
        var request=currentCsvRefresh;
        if(request!=null&&(owner==null||owner==request.Owner)&&!request.Stop.IsCancellationRequested)
            request.Stop.Cancel();
    }

    private bool CurrentRefresh(CsvRefreshRequest request)
    {
        return currentCsvRefresh==request&&!request.Stop.IsCancellationRequested&&CanRefreshOrdinaryCsv(request.Owner,false)&&
            request.Owner.Revision==request.Revision&&request.Owner.Science.CsvRefresh==request.Accepted&&
            request.Owner.Science.View==request.Accepted.View&&request.Owner.Science.Channel==request.Channel&&
            (request.Automatic==null||WatchMatches(request.Automatic,CsvWatchNow()));
    }

    private static bool SameExact(double a,double b)
    {
        return BitConverter.DoubleToInt64Bits(a)==BitConverter.DoubleToInt64Bits(b);
    }

    private static void PreserveRefreshScope(CommittedCsv describe,FrozenScienceTable bytes,SciencePreview next)
    {
        var old=describe.View;
        if(bytes.Length<describe.Bytes||next.Rows<old.Rows||!SameExact(next.First,old.First)||next.Last<old.Last)
            throw new InvalidDataException("The source lost recorded coverage. Import it as a new chart if the shorter capture was intentional.");
        if(next.Series.Count!=old.Series.Count||next.Utc!=old.Utc||next.Bins!=old.Bins||next.Automatic!=old.Automatic||
            !next.Automatic&&(!SameExact(next.Start,old.Start)||!SameExact(next.End,old.End)))
            throw new InvalidDataException("The source schema or the accepted view changed. Open a fresh chart to use it.");
        for(int i=0;i<old.Series.Count;i++){
            var a=old.Series[i];var b=next.Series[i];
            if(a.Name!=b.Name||a.Unit!=b.Unit||a.Distance!=b.Distance)
                throw new InvalidDataException("A physical channel name, unit or distance changed. Import it as a new chart.");
        }
    }

    private async Task<SciencePreview> ParseFrozenRefresh(CommittedCsv accepted,FrozenScienceTable bytes,CancellationToken token)
    {
        var args=new List<string>{"science-frozen-csv",accepted.Bins.ToString(CultureInfo.InvariantCulture)};
        if(accepted.Start!=null){args.Add(accepted.Start);args.Add(accepted.End);}
        string response=await FrozenScienceClient().ReadFrozenSeries(args.ToArray(),bytes.SendTo,false,token);
        return await Task.Run(()=>new SciencePreview(accepted.Path,JsonView.Parse(response)),token);
    }

    private async Task<bool> RefreshOrdinaryCsv(DocumentTab doc,CsvWatch monitor=null)
    {
        if(currentCsvRefresh!=null||!CanRefreshOrdinaryCsv(doc))return false;
        if(monitor!=null&&!WatchMatches(monitor,CsvWatchNow()))return false;
        using(var request=new CsvRefreshRequest(doc,monitor))
        {
            currentCsvRefresh=request;RefreshScienceControls();
            try{
                var accepted=request.Accepted;
                var table=await Task.Run(()=>FrozenScienceTable.Acquire(LocalScienceFile(accepted.Path),request.Stop.Token),request.Stop.Token);
                if(!CurrentRefresh(request))return false;
                if(table.Length<accepted.Bytes)
                    throw new InvalidDataException("The source became shorter. Import it as a new chart if that was intentional.");
                // Identical accepted content cannot produce a new plot under
                // these same committed settings. Automatic cycles do not run Rust.
                if(request.Automatic!=null&&table.Digest==accepted.Digest)return true;
                SciencePreview result;
#if RUAT_REFRESH_PROBE
                var gate=TestRefreshGate;
                if(gate!=null)result=await gate(table,()=>ParseFrozenRefresh(accepted,table,request.Stop.Token));
                else
#endif
                result=await ParseFrozenRefresh(accepted,table,request.Stop.Token);
                if(!CurrentRefresh(request))return false;
                PreserveRefreshScope(accepted,table,result);
                // This is the single synchronous publication point on the UI thread.
                var state=doc.Science;
                if(table.Digest==accepted.Digest){
                    ScienceNote(doc,Caption("CSV unchanged; kept the accepted snapshot.","CSV 内容未变，保留已确认快照。"));
                    return true;
                }
                // Files already exported retain the old source identity.
                // An undelivered old export must not publish after this point.
                CancelFiberPng();
                state.View=result;state.OriginalResult=null;
                state.OriginalInput=result.Rows<=4096&&table.Length<=FrozenScienceTable.RetentionLimit?
                    new SeriesInputSnapshot(result,table,null,null):null;
                state.CsvRefresh=new CommittedCsv(result,table,accepted.Start,accepted.End,accepted.Bins);
                if(request.Automatic!=null)request.Automatic.Accepted=state.CsvRefresh;
                state.Note=request.Automatic!=null?Caption("Monitoring: accepted a new complete CSV snapshot.","监看中：已接受完整的新 CSV 快照。"):
                    Caption("CSV snapshot refreshed using its last accepted settings. This is not automatic monitoring.",
                    "已沿用上次确认设置刷新 CSV 快照。不会自动监视源文件。");
                PresentScience(doc);
                return true;
            }
            catch(OperationCanceledException){return false;}
            catch(Exception error){
                if(CurrentRefresh(request))ScienceNote(doc,Caption("Refresh not applied; the previous chart remains. ","刷新未应用；保留上次已确认图表。 ")+ScienceError(error));
                return false;
            }
            finally{
                if(currentCsvRefresh==request)currentCsvRefresh=null;
                request.Complete.TrySetResult(true);
                if(!Disposing&&!IsDisposed)RefreshScienceControls();
            }
        }
    }
}
