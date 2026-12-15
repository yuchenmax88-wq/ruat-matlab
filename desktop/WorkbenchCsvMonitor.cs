using System;
using System.Diagnostics;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private const int CsvWatchIntervalMs=2000,CsvWatchLifetimeMs=15000,CsvWatchReadLimit=6,CsvWatchMaxFailures=2;
    private readonly Button csvWatchButton=new Button();
    private readonly Timer csvWatchTimer=new Timer {Interval=CsvWatchIntervalMs};
    private readonly Stopwatch csvWatchClock=Stopwatch.StartNew();
    private CsvWatch csvWatch;
    private bool manualRefreshHandoff;
    private long manualRefreshEpoch;

#if RUAT_AUTO_REFRESH_PROBE
    internal Func<long> TestCsvWatchClock;
    internal bool TestCsvWatchSkipNativeTimer;
#endif

    private sealed class CsvWatch
    {
        internal readonly DocumentTab Owner;
        internal readonly long Revision,End;
        internal CommittedCsv Accepted;
        internal long Next;
        internal int Attempts,Failures;
        internal bool Running;
        internal CsvWatch(DocumentTab doc,long now)
        {
            Owner=doc;Revision=doc.Revision;Accepted=doc.Science.CsvRefresh;
            Next=now+CsvWatchIntervalMs;End=now+CsvWatchLifetimeMs;
        }
    }

    private long CsvWatchNow()
    {
#if RUAT_AUTO_REFRESH_PROBE
        var source=TestCsvWatchClock;
        if(source!=null)return source();
#endif
        return csvWatchClock.ElapsedMilliseconds;
    }

    private void InstallCsvWatch(FlowLayoutPanel commands)
    {
        csvWatchButton.Name="WatchCommittedCsv";
        ButtonLabel(csvWatchButton,"Monitor CSV (15 s)");csvWatchButton.Width=146;
        commands.Controls.Add(csvWatchButton);commands.Controls.SetChildIndex(csvWatchButton,3);
        Translate(csvWatchButton,"Monitor CSV (15 s)","监看 CSV（15 秒）","Explicit, temporary monitoring of the current ordinary CSV",
            "仅在明确开启后限时监看当前普通 CSV");
        csvWatchButton.Click+=(o,e)=>{
            if(csvWatch!=null)StopCsvWatch(Caption("Monitoring stopped. Last accepted chart kept.","已停止监看，保留最后确认的图表。"));
            else StartCsvWatch(Active);
        };
        csvWatchTimer.Tick+=async(o,e)=>await RunCsvWatchTick();
        Deactivate+=(o,e)=>{if(csvWatch!=null)CancelRefresh(null);};
        Resize+=(o,e)=>{if(WindowState==FormWindowState.Minimized&&csvWatch!=null)CancelRefresh(null);};
        VisibleChanged+=(o,e)=>{if(!Visible&&csvWatch!=null)CancelRefresh(null);};
        Disposed+=(o,e)=>{csvWatch=null;csvWatchTimer.Stop();csvWatchTimer.Dispose();};
    }

    private bool WatchSurface(DocumentTab doc)
    {
        return !IsDisposed&&!Disposing&&Visible&&WindowState!=FormWindowState.Minimized&&Active==doc&&
            doc!=null&&doc.Archive==null&&resultPages!=null&&resultPages.SelectedTab==sciencePage&&
            doc.Science.CsvRefresh!=null&&doc.Science.CsvRefresh.View==doc.Science.View&&!doc.Science.LogY&&!ScienceCompareActive(doc);
    }

    private bool WatchMatches(CsvWatch state,long now)
    {
        return state!=null&&state==csvWatch&&now<state.End&&WatchSurface(state.Owner)&&
            state.Owner.Revision==state.Revision&&state.Owner.Science.CsvRefresh==state.Accepted;
    }

    private void StartCsvWatch(DocumentTab doc)
    {
        if(csvWatch!=null||manualRefreshHandoff||currentCsvRefresh!=null||!WatchSurface(doc)||!CanRefreshOrdinaryCsv(doc))return;
        var now=CsvWatchNow();
        if(now<0||now>long.MaxValue-CsvWatchLifetimeMs)return;
        csvWatch=new CsvWatch(doc,now);
#if RUAT_AUTO_REFRESH_PROBE
        if(!TestCsvWatchSkipNativeTimer)
#endif
        csvWatchTimer.Start();
        ScienceNote(doc,Caption("Monitoring this CSV for up to 15 seconds. The last accepted chart is still displayed.",
            "限时监看此 CSV，最多 15 秒；当前仍显示最后确认的图表。"));
        RefreshScienceControls();
    }

    private void StopCsvWatch(string reason=null)
    {
        var prior=csvWatch;
        if(prior==null)return;
        // Disarm before cancellation, even if a successful response already
        // exists on a producer or after a reactivated result tab.
        csvWatch=null;csvWatchTimer.Stop();
        var request=currentCsvRefresh;
        if(request!=null&&request.Automatic==prior&&!request.Stop.IsCancellationRequested)request.Stop.Cancel();
        if(reason!=null&&prior.Owner==Active&&!IsDisposed&&!Disposing)ScienceNote(prior.Owner,reason);
        if(!IsDisposed&&!Disposing)RefreshScienceControls();
    }

    private async Task RunCsvWatchTick()
    {
        var watch=csvWatch;
        if(watch==null)return;
        long now=CsvWatchNow();
        if(!WatchMatches(watch,now)){
            StopCsvWatch(Caption("Monitoring ended. The chart retains the last accepted data.","监看已结束，图表保留最后确认的数据。"));
            return;
        }
        if(watch.Running||currentCsvRefresh!=null||now<watch.Next||!CanRefreshOrdinaryCsv(watch.Owner))return;
        if(watch.Attempts>=CsvWatchReadLimit){
            StopCsvWatch(Caption("Monitoring ended at its read limit.","监看达到读取上限，已结束。"));
            return;
        }
        watch.Attempts++;watch.Next=now+CsvWatchIntervalMs;watch.Running=true;
        bool ok=false;
        try{ok=await RefreshOrdinaryCsv(watch.Owner,watch);}
        finally{watch.Running=false;}
        if(csvWatch!=watch)return;
        if(!WatchMatches(watch,CsvWatchNow())){
            StopCsvWatch(Caption("Monitoring ended. The chart retains the last accepted data.","监看已结束，图表保留最后确认的数据。"));
            return;
        }
        watch.Failures=ok?0:watch.Failures+1;
        if(watch.Failures>=CsvWatchMaxFailures)
            StopCsvWatch(Caption("Monitoring stopped after two failed refreshes; last accepted chart kept.","连续两次刷新失败，已停止监看并保留旧图。"));
        else if(watch.Attempts>=CsvWatchReadLimit)
            StopCsvWatch(Caption("Monitoring ended at its read limit.","监看达到读取上限，已结束。"));
        else RefreshScienceControls();
    }

    private void RefreshCsvWatchControls(DocumentTab doc)
    {
        bool armed=csvWatch!=null&&csvWatch.Owner==doc;
        bool visible=WatchSurface(doc);
        csvWatchButton.Visible=visible;
        csvWatchButton.Enabled=visible&&(armed||!manualRefreshHandoff&&currentCsvRefresh==null&&CanRefreshOrdinaryCsv(doc));
        csvWatchButton.Text=armed?Caption("Stop CSV monitor","停止监看 CSV"):Caption("Monitor CSV (15 s)","监看 CSV（15 秒）");
        csvWatchButton.AccessibleName=csvWatchButton.Text;
    }

    private async Task RequestManualCsvRefresh()
    {
        var owner=Active;
        var old=currentCsvRefresh;
        if(manualRefreshHandoff||old!=null&&old.Automatic==null||!CanRefreshOrdinaryCsv(owner))return;
        var capture=owner.Science.CsvRefresh;long revision=owner.Revision;
        long epoch=++manualRefreshEpoch;manualRefreshHandoff=true;
        try{
            StopCsvWatch();
            RefreshScienceControls();
            if(old!=null)await old.Complete.Task;
            if(epoch!=manualRefreshEpoch||owner!=Active||owner.Revision!=revision||owner.Science.CsvRefresh!=capture)return;
            await RefreshOrdinaryCsv(owner);
        }
        finally{
            manualRefreshHandoff=false;
            if(!IsDisposed&&!Disposing)RefreshScienceControls();
        }
    }
}
