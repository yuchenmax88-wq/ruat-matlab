// Native live Scope host. Uses the same CanvasWorker and document lease as edit.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private TabPage nativeLiveResults;
    private TabControl nativeLiveTabs;
    private NativeCanvasLive shownLive;

    private sealed class CanvasLiveLease
    {
        private int valid=1;
        internal readonly CanvasWaveOwner Owner;
        internal readonly CancellationTokenSource Lifetime=new CancellationTokenSource();
        internal CanvasLiveLease(CanvasWaveOwner owner){Owner=owner;}
        // Called by the background protocol pipe. Do not touch a Form or
        // document collection from this callback.
        internal CanvasWaveOwner Current(){return Volatile.Read(ref valid)!=0?Owner:default(CanvasWaveOwner);}
        internal void Invalidate()
        {
            if(Interlocked.Exchange(ref valid,0)!=0)Lifetime.Cancel();
        }
        internal void Dispose(){Lifetime.Dispose();}
    }
    private sealed class NativeCanvasLive
    {
        internal readonly CanvasScopeView View=new CanvasScopeView();
        internal readonly Panel PageBody=new Panel{Dock=DockStyle.Fill};
        internal readonly Button CancelCsv=new Button{Name="CanvasScopeCancelCsv",Dock=DockStyle.Bottom,Height=27,Visible=false};
        internal CanvasLiveLease Lease;
        internal CanvasLiveController Run;
        internal CanvasWavePage Page,Recent;
        internal NativeCanvasDocument RunDocument;
        internal CanvasWorker RunWorker;
        internal CancellationTokenSource ExportCancel,ViewReadCancel;
        internal long Epoch,Sequence,FocusEpoch;
        internal bool InFlight,InForeground,SelectWhenShown,Review,Stopped,Failed;
        internal int Scope;
    }

    private void AttachCanvasLive(DocumentTab doc,NativeCanvasHost host)
    {
        var l=new NativeCanvasLive();
        host.Live=l;l.SelectWhenShown=true;
        l.PageBody.Controls.Add(l.View);l.PageBody.Controls.Add(l.CancelCsv);
        l.CancelCsv.Click+=(sender,e)=>{var cancel=l.ExportCancel;if(cancel!=null)cancel.Cancel();};
        l.View.Intent+=async intent=>await AcceptCanvasScopeIntent(doc,host,l,intent);
        ResetCanvasLive(host,false,false);
    }

    private void RefreshCanvasLiveResults(DocumentTab active)
    {
        // The lower result area of the existing Workbench is already in the
        // same window as the canvas editor. No new top-level window and no
        // second controller for playback.
        var next=active.NativeCanvas==null?null:active.NativeCanvas.Live;
        if(shownLive!=next&&shownLive!=null)
        {
            shownLive.InForeground=false;
            CancelCanvasViewConsumers(shownLive);
            if(shownLive.Run!=null&&shownLive.InFlight)shownLive.Run.RequestPause();
            if(nativeLiveResults!=null)nativeLiveResults.Controls.Remove(shownLive.PageBody);
        }
        shownLive=next;
        var results=signalPage==null?null:signalPage.Parent as TabControl;
        if(results==null)return;
        if(nativeLiveTabs==null)
        {
            nativeLiveTabs=results;
            results.SelectedIndexChanged+=(s,e)=>{
                if(shownLive!=null&&!CanvasScopePaneSelected())CancelCanvasViewConsumers(shownLive);
            };
        }
        if(next==null)
        {
            if(nativeLiveResults!=null&&results.TabPages.Contains(nativeLiveResults))
                results.TabPages.Remove(nativeLiveResults);
            return;
        }
        if(nativeLiveResults==null)nativeLiveResults=new TabPage{Name="native-live-scope-results"};
        nativeLiveResults.Text=Caption("Live Scope","实时示波");
        next.View.SetLanguage(appearance.Chinese);
        next.CancelCsv.Text=Caption("Cancel CSV export","取消 CSV 导出");
        next.InForeground=true;
        if(!results.TabPages.Contains(nativeLiveResults))results.TabPages.Add(nativeLiveResults);
        if(next.PageBody.Parent!=nativeLiveResults)nativeLiveResults.Controls.Add(next.PageBody);
        if(next.SelectWhenShown)
        {
            RevealResultDock(); // same nonpersistent reveal used by native Results utilities
            results.SelectedTab=nativeLiveResults;next.SelectWhenShown=false;
        }
    }

    private bool CanvasScopePaneSelected()
    {return nativeLiveTabs!=null&&nativeLiveResults!=null&&nativeLiveTabs.SelectedTab==nativeLiveResults;}

    private static void CancelCanvasViewConsumers(NativeCanvasLive l)
    {
        l.FocusEpoch=checked(l.FocusEpoch+1);
        if(l.ViewReadCancel!=null)l.ViewReadCancel.Cancel();
        if(l.ExportCancel!=null)l.ExportCancel.Cancel();
        // Selecting another result pane in the same engineering tab cancels
        // view consumers, not the solver. Leaving the document itself pauses.
    }

    private static bool CanvasLiveBlocksLegacy(NativeCanvasHost host)
    {
        var l=host.Live;
        if(l==null)return false;
        var m=l.Run==null?null:l.Run.Mark;
        return l.InFlight||(m!=null&&(m.Status==CanvasWaveStatus.Running||m.Status==CanvasWaveStatus.Paused));
    }

    private void ResetCanvasLive(NativeCanvasHost host,bool stopped,bool failed)
    {
        var l=host.Live;
        if(l==null)return;
        if(l.Lease!=null)
        {
            l.Lease.Invalidate();l.Lease.Dispose();l.Lease=null;
        }
        l.Run=null;l.RunWorker=null;l.RunDocument=null;l.Page=null;l.Recent=null;
        l.Review=false;l.Scope=0;l.Stopped=stopped;l.Failed=failed;
        l.Epoch=checked(l.Epoch+1);
        if(!l.View.Reset(l.Epoch))throw new InvalidOperationException("Cannot reset native Scope generation.");
        DrawCanvasLive(host,l.InFlight);
    }

    private void RetireCanvasLive(NativeCanvasHost host)
    {
        var l=host.Live;
        if(l==null)return;
        l.InForeground=false;
        if(l.Lease!=null){l.Lease.Invalidate();if(!l.InFlight)l.Lease.Dispose();}
        if(l.ExportCancel!=null)l.ExportCancel.Cancel();
        if(l.ViewReadCancel!=null)l.ViewReadCancel.Cancel();
        if(shownLive==l)
        {
            shownLive=null;
            if(nativeLiveResults!=null)nativeLiveResults.Controls.Remove(l.PageBody);
            var results=signalPage==null?null:signalPage.Parent as TabControl;
            if(results!=null&&nativeLiveResults!=null&&results.TabPages.Contains(nativeLiveResults))
                results.TabPages.Remove(nativeLiveResults);
        }
        host.Live=null;l.PageBody.Dispose();
    }

    private bool OwnsCanvasLive(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l)
    {return NativeCanvasOwned(doc,host)&&Object.ReferenceEquals(host.Live,l);}

    private bool OwnsCanvasRun(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l)
    {
        if(!OwnsCanvasLive(doc,host,l)||l.Run==null||l.Lease==null||
            !Object.ReferenceEquals(l.RunWorker,host.Worker)||!Object.ReferenceEquals(l.RunDocument,host.Document))
            return false;
        var expected=new CanvasWaveOwner(doc,host.Document.Revision,host.Document.WorkerGeneration,l.Epoch);
        return expected.Matches(l.Lease.Current())&&expected.Matches(l.Run.Owner);
    }

    private static List<CanvasWaveChannel> DeclaredCanvasScopes(NativeCanvasHost host)
    {
        if(host.Document.IsHierarchy)
        {
            if(!HierarchyOnVerifiedRoot(host))throw new InvalidOperationException("Return to the verified hierarchy root before starting a run.");
            return new List<CanvasWaveChannel>(host.HierarchyRoot.Channels);
        }
        if(host.Document.Layout.Source.Diagnostic!=null)
            throw new InvalidDataException(host.Document.Layout.Source.Diagnostic.Message);
        var scopes=new List<CanvasWaveChannel>();
        foreach(var node in host.Document.Layout.Source.Nodes)
            if(String.Equals(node.Kind,"scope",StringComparison.Ordinal))
                scopes.Add(new CanvasWaveChannel(node.Name,node.Unit));
        if(scopes.Count==0||scopes.Count>CanvasWaveReader.MaxChannels)
            throw new InvalidOperationException("Use one to twelve confirmed scalar Scope blocks.");
        return scopes;
    }

    private void DrawCanvasLive(NativeCanvasHost host,bool working)
    {
        var l=host.Live;
        if(l==null||l.View.IsDisposed)return;
        var run=l.Run;var mark=run==null?null:run.Mark;
        var frameState=l.Failed?CanvasScopeState.Failed:l.Stopped?CanvasScopeState.Stopped:CanvasScopeState.Ready;
        if(mark!=null)
        {
            switch(mark.Status)
            {
                case CanvasWaveStatus.Paused:frameState=CanvasScopeState.Paused;break;
                case CanvasWaveStatus.Running:frameState=CanvasScopeState.Running;break;
                case CanvasWaveStatus.Finished:frameState=CanvasScopeState.Finished;break;
                default:frameState=CanvasScopeState.Failed;break;
            }
        }
        var names=new List<CanvasScopeChannelInfo>();var samples=new List<CanvasScopeSample>();
        int committed=mark==null?0:mark.Committed;
        int first=committed;
        int scope=-1;
        bool sealedTrace=run!=null&&run.Seal!=null;
        bool review=sealedTrace&&l.Review;
        if(mark!=null&&mark.Headers.Count>0)
        {
            foreach(var c in mark.Headers)names.Add(new CanvasScopeChannelInfo(c.Name,c.Unit));
            scope=l.Scope;
            var page=l.Page;
            if(page!=null&&l.Run.Owner.Matches(page.Owner)&&page.Committed==committed&&
                (review?page.Phase==CanvasWavePhase.Result:page.Next==committed)&&
                (review||page.RowCount<=CanvasScopeFrame.RecentLimit)&&
                page.Channels[page.ScopeColumn-1].Matches(mark.Headers[scope]))
            {
                first=page.Start;
                for(int i=0;i<page.RowCount;i++)samples.Add(new CanvasScopeSample(page.Value(i,0),page.Value(i,page.ScopeColumn)));
            }
        }
        bool allowResult=sealedTrace&&!working&&l.InForeground;
        var frame=new CanvasScopeFrame(l.Epoch,checked(++l.Sequence),frameState,working,sealedTrace,review,
            allowResult,allowResult,committed,first,scope,names,samples);
        if(!l.View.Present(frame))throw new InvalidDataException("Rejected stale or inconsistent Scope frame.");
    }

    private async Task AcceptCanvasScopeIntent(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l,CanvasScopeIntent intent)
    {
        if(!OwnsCanvasLive(doc,host,l)||doc!=Active||!l.InForeground||
            l.View.Current==null||l.View.Current.DisplaySequence!=intent.DisplaySequence||l.Epoch!=intent.RunToken)return;
        bool pause=intent.Kind==CanvasScopeIntentKind.Pause,stop=intent.Kind==CanvasScopeIntentKind.Stop;
        if(l.InFlight)
        {
            if(OwnsCanvasRun(doc,host,l))
            {
                if(stop)l.Run.RequestStop();
                else if(pause)l.Run.RequestPause();
            }
            return;
        }
        if(busy||host.Document.Busy)return;
        if(host.Document.IsHierarchy&&intent.Kind==CanvasScopeIntentKind.Start&&!HierarchyOnVerifiedRoot(host))return;
        if(intent.Kind!=CanvasScopeIntentKind.Start&&!OwnsCanvasRun(doc,host,l))return;
        if(host.View.HasUnappliedInputs&&intent.Kind==CanvasScopeIntentKind.Start)
        {CanvasNote(doc,host,Caption("Apply or clear form input first.","请先应用或清空未提交的参数。"));DrawCanvasLive(host,false);return;}
        var wd=host.Document;
        var ticket=wd.Begin(wd.ViewToken);
        if(ticket==null)return;
        l.InFlight=true;
        DrawCanvasLive(host,true);
        RefreshControls();
        try
        {
            if(intent.Kind==CanvasScopeIntentKind.Start)
            {
                var scopes=DeclaredCanvasScopes(host);
                if(host.Worker==null||!host.Worker.IsUsable)throw new IOException("Reopen the confirmed draft with the matching native CLI.");
                ResetCanvasLive(host,false,false);
                CanvasNote(doc,host,Caption("Starting a new session from the confirmed current draft.","正在从当前已确认草稿启动新会话。"));
                var owner=new CanvasWaveOwner(doc,wd.Revision,wd.WorkerGeneration,l.Epoch);
                var lease=new CanvasLiveLease(owner);var worker=host.Worker;
                l.RunDocument=wd;l.RunWorker=worker;l.Lease=lease;
                l.Run=new CanvasLiveController(owner,scopes,worker.RequestAsync,lease.Current,lease.Lifetime.Token);
                DrawCanvasLive(host,true);
                await Task.Run(()=>l.Run.InitializeAsync());
            }
            else if(pause||stop)
            {
                if(stop)l.Run.RequestStop();else l.Run.RequestPause();
                await Task.Run(()=>l.Run.ApplyDemandAsync());
            }
            else if(intent.Kind==CanvasScopeIntentKind.Step)
                await Task.Run(()=>l.Run.StepAsync());
            else if(intent.Kind==CanvasScopeIntentKind.Continue)
            {
                CanvasNote(doc,host,Caption("Running the current Canvas. Pause or Stop before editing or closing this tab.",
                    "正在求解当前画布。编辑或关闭此标签前请暂停或停止。"));
                await Task.Run(()=>l.Run.ResumeAsync());
                while(OwnsCanvasRun(doc,host,l)&&l.Run.Mark!=null&&l.Run.Mark.Status==CanvasWaveStatus.Running)
                {
                    if(!l.InForeground)l.Run.RequestPause();
                    if(l.InForeground)DrawCanvasLive(host,true);
                    await Task.Run(()=>l.Run.DriveAsync());
                    await CaptureCanvasLivePage(doc,host,l);
                }
            }
            else if(intent.Kind==CanvasScopeIntentKind.SelectScope)
            {
                int s=intent.ScopeIndex;
                var headers=l.Run.Mark.Headers;
                if(s<0||s>=headers.Count)throw new InvalidDataException("Scope selection no longer belongs to this result.");
                if(l.Run.Seal!=null)
                {
                    int first=l.Review?intent.StartIndex:0;
                    var q=await ReadOwnedCanvasPage(doc,host,l,first,s,true);
                    if(q!=null&&OwnsCanvasRun(doc,host,l)&&l.InForeground)
                    {l.Page=q;l.Scope=s;l.Review=true;}
                }
                else
                {
                    var q=await ReadOwnedCanvasPage(doc,host,l,0,s,false);
                    if(q!=null&&OwnsCanvasRun(doc,host,l)&&l.InForeground)
                    {l.Scope=s;l.Page=l.Recent=q;}
                }
            }
            else if(intent.Kind==CanvasScopeIntentKind.Live)
            {
                var run=l.Run;
                var remembered=l.Recent;
                if(run.Seal!=null&&(remembered==null||!remembered.Channels[remembered.ScopeColumn-1].Matches(run.Seal.Channels[l.Scope])))
                {
                    int tail=((run.Seal.Committed-1)/CanvasLiveController.PageRows)*CanvasLiveController.PageRows;
                    var read=await ReadOwnedCanvasPage(doc,host,l,tail,l.Scope,true);
                    if(read==null)return;
                    if(OwnsCanvasRun(doc,host,l)&&l.InForeground)l.Recent=read;
                }
                if(OwnsCanvasRun(doc,host,l)&&l.InForeground)
                {l.Review=false;l.Page=l.Recent;} // actual final window, never a rerun
            }
            else if(intent.Kind==CanvasScopeIntentKind.Review||intent.Kind==CanvasScopeIntentKind.PreviousPage||intent.Kind==CanvasScopeIntentKind.NextPage)
            {
                var q=await ReadOwnedCanvasPage(doc,host,l,intent.StartIndex,l.Scope,true);
                if(q!=null&&OwnsCanvasRun(doc,host,l)&&l.InForeground){l.Page=q;l.Review=true;}
            }
            else if(intent.Kind==CanvasScopeIntentKind.ExportCsv)
                await ChooseLiveCanvasCsv(doc,host,l);

            if(!OwnsCanvasRun(doc,host,l))return;
            var runAfter=l.Run;
            if(runAfter.HasDemand)await Task.Run(()=>runAfter.ApplyDemandAsync());
            if(!OwnsCanvasRun(doc,host,l))return;
            if(runAfter.Stopped)
            {
                ResetCanvasLive(host,true,false);
                CanvasNote(doc,host,Caption("Stopped; the confirmed Canvas draft was not changed.","已停止，已确认画布草稿未改动。"));
                return;
            }
            if(intent.Kind==CanvasScopeIntentKind.Start||intent.Kind==CanvasScopeIntentKind.Step||pause)
                await CaptureCanvasLivePage(doc,host,l);
            if(!OwnsCanvasRun(doc,host,l))return;
            var mark=runAfter.Mark;
            if(mark!=null&&mark.Status==CanvasWaveStatus.Finished&&runAfter.Seal==null)
            {
                DrawCanvasLive(host,true);
                CanvasNote(doc,host,Caption("Finished; validating the same result before review and export.","求解完成，正在封存同一结果供回看或导出。"));
                await Task.Run(()=>runAfter.SealAsync());
                if(OwnsCanvasRun(doc,host,l)&&runAfter.Stopped)
                {
                    ResetCanvasLive(host,true,false);
                    CanvasNote(doc,host,Caption("Stopped; result cleared.","已停止，结果已清除。"));
                    return;
                }
                if(OwnsCanvasRun(doc,host,l)&&runAfter.Seal!=null)
                    CanvasNote(doc,host,Caption("Finished and sealed: review or export the actual committed samples.","求解完成且已封存，可回看或导出真实已提交采样。"));
            }
            if(OwnsCanvasRun(doc,host,l)&&mark!=null&&mark.Status==CanvasWaveStatus.Failed)
                CanvasNote(doc,host,Caption("Solver failed; displayed prefix is not a complete result. ","求解失败，显示的已提交片段不代表完整结果。")+mark.Error);
        }
        catch(OperationCanceledException)
        {
            if(OwnsCanvasRun(doc,host,l)&&l.InForeground&&intent.Kind==CanvasScopeIntentKind.ExportCsv)
                CanvasNote(doc,host,Caption("CSV export canceled, no new file was published.","CSV 导出已取消，未发布新文件。"));
        }
        catch(Exception ex)
        {
            if(!OwnsCanvasLive(doc,host,l))return;
            if(intent.Kind!=CanvasScopeIntentKind.ExportCsv||host.Worker==null||!host.Worker.IsUsable)
            {
                ResetCanvasLive(host,false,true);
                if(host.Worker!=null&&!host.Worker.IsUsable)
                {
                    var worker=host.Worker;host.Worker=null;host.Document.InvalidateWorker();
                    BindCanvasView(host,false);ReleaseCanvasWorker(worker);
                }
            }
            CanvasNote(doc,host,ex.GetBaseException().Message);
        }
        finally
        {
            l.InFlight=false;wd.Finish(ticket);
            if(OwnsCanvasLive(doc,host,l))
            {
                DrawCanvasLive(host,false);
                if(doc==Active)RefreshControls();
            }
            else if(l.Lease!=null){l.Lease.Dispose();l.Lease=null;}
        }
    }

    private async Task CaptureCanvasLivePage(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l)
    {
        if(!OwnsCanvasRun(doc,host,l)||l.Run.Seal!=null||l.Run.Mark==null||l.Run.Mark.Committed==0)return;
        var run=l.Run;
        if(l.Page!=null&&l.Page.Committed==run.Mark.Committed&&l.Page.Status==run.Mark.Status)return;
        CanvasWavePage page=await Task.Run(()=>run.FetchLiveAsync(l.Scope));
        if(OwnsCanvasRun(doc,host,l)&&page!=null)l.Page=l.Recent=page;
    }

    private async Task<CanvasWavePage> ReadOwnedCanvasPage(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l,
        int first,int scope,bool sealedPage)
    {
        if(!OwnsCanvasRun(doc,host,l)||doc!=Active||!l.InForeground||!CanvasScopePaneSelected())return null;
        if(l.ViewReadCancel!=null)throw new InvalidOperationException("Another Scope view read is pending.");
        var run=l.Run;long focus=l.FocusEpoch;
        using(var cancel=new CancellationTokenSource())
        {
            l.ViewReadCancel=cancel;
            try
            {
                var p=sealedPage?await Task.Run(()=>run.FetchResultAsync(first,scope,cancel.Token)):
                    await Task.Run(()=>run.FetchLiveAsync(scope));
                // The live branch reads exactly one page. The sealed branch can
                // scan anchors and checks this consumer token between every page.
                cancel.Token.ThrowIfCancellationRequested();
                if(!OwnsCanvasRun(doc,host,l)||doc!=Active||!l.InForeground||
                    focus!=l.FocusEpoch||!CanvasScopePaneSelected()||!Object.ReferenceEquals(run,l.Run))return null;
                return p;
            }
            finally
            {
                if(Object.ReferenceEquals(l.ViewReadCancel,cancel))l.ViewReadCancel=null;
            }
        }
    }

    private async Task ChooseLiveCanvasCsv(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l)
    {
        if(!OwnsCanvasRun(doc,host,l)||l.Run.Seal==null||doc!=Active||!l.InForeground||!CanvasScopePaneSelected())return;
        var run=l.Run;var seal=run.Seal;long focus=l.FocusEpoch;
        string chosen;
        using(var dialog=new SaveFileDialog{
            Filter="CSV (*.csv)|*.csv",DefaultExt="csv",AddExtension=true,OverwritePrompt=false,CheckPathExists=true,
            Title=Caption("Export sealed samples to a new CSV","将封存采样导出到新 CSV"),
            FileName=(Path.GetFileNameWithoutExtension(doc.Path??"canvas"))+"-waveforms.csv"})
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK)return;
            chosen=dialog.FileName;
        }
        if(!OwnsCanvasRun(doc,host,l)||doc!=Active||!l.InForeground||!CanvasScopePaneSelected()||focus!=l.FocusEpoch||
            !Object.ReferenceEquals(run,l.Run)||!Object.ReferenceEquals(seal,l.Run.Seal))return;
        await ExportCanvasLiveCsv(doc,host,l,chosen);
    }

    private async Task ExportCanvasLiveCsv(DocumentTab doc,NativeCanvasHost host,NativeCanvasLive l,string path)
    {
        if(!OwnsCanvasRun(doc,host,l)||l.Run.Seal==null||doc!=Active||!l.InForeground||!CanvasScopePaneSelected())return;
        string full=PlainLocalCanvasPath(path,".csv",false);
        if(Path.GetFileName(full).IndexOfAny(Path.GetInvalidFileNameChars())>=0)
            throw new InvalidDataException("Choose a regular CSV filename.");
        if(File.Exists(full)||Directory.Exists(full))throw new IOException("CSV destination already exists; it was not replaced.");
        var run=l.Run;var seal=run.Seal;long focus=l.FocusEpoch;
        string temp=Path.Combine(Path.GetDirectoryName(full),".ruat-wave-"+Guid.NewGuid().ToString("N")+".stage");
        bool owned=false;
        using(var cancel=new CancellationTokenSource())
        {
            l.ExportCancel=cancel;l.CancelCsv.Visible=true;
            try
            {
                await Task.Run(async ()=>{
                    using(var file=new FileStream(temp,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                    {
                        owned=true;
                        await run.WriteCsvAsync(file,cancel.Token).ConfigureAwait(false);
                        cancel.Token.ThrowIfCancellationRequested();
                        file.Flush(true);
                    }
                });
                if(!OwnsCanvasRun(doc,host,l)||doc!=Active||!l.InForeground||!CanvasScopePaneSelected()||l.FocusEpoch!=focus||
                    !Object.ReferenceEquals(l.Run,run)||!Object.ReferenceEquals(l.Run.Seal,seal))
                    throw new OperationCanceledException("The sealed result left the active tab before publication.");
                cancel.Token.ThrowIfCancellationRequested();
                if(!String.Equals(PlainLocalCanvasPath(full,".csv",false),full,StringComparison.Ordinal))
                    throw new IOException("The export destination changed.");
                // Source and destination are in the same approved local directory.
                // File.Move without an overwrite flag atomically fails on a race.
                File.Move(temp,full);
                owned=false;
                CanvasNote(doc,host,Caption("New CSV saved from the sealed run.","已从封存的同一次求解保存新 CSV。"));
            }
            finally
            {
                l.ExportCancel=null;if(!l.CancelCsv.IsDisposed)l.CancelCsv.Visible=false;
                if(owned)File.Delete(temp);
            }
        }
    }
}
