// Isolated C#5 controller candidate, no WinForms/Workbench/Engine dependency.
// Intent stamps are owned by the Workbench UI; no old engineering tab state
// or Canvas source is used to hold a science project.
using System;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

internal sealed class ScienceProjectSelection
{
    internal readonly string CsvPath, Offset, Unit, Gap, Minimum, Maximum;
    internal readonly int First, Last;

    // No model path here: this first desktop entry never implicitly or
    // automatically adds an existing tab's engineering project.
    internal ScienceProjectSelection(string csv,int first,int last,string offset,string unit,
        string gap,string minimum,string maximum)
    {
        if(first<4||last<first||last>16384||last-first>=256)
            throw new InvalidDataException("Select a bounded inclusive original data-row range.");
        CsvPath=ScienceProjectPaths.Explicit(csv,".csv");
        First=first;Last=last;
        Offset=Required(offset);Unit=Required(unit);
        Gap=Optional(gap);Minimum=Optional(minimum);Maximum=Optional(maximum);
        if((Minimum==null)!=(Maximum==null))
            throw new InvalidDataException("Supply both threshold endpoints or neither.");
    }

    private static string Required(string text)
    {
        if(String.IsNullOrWhiteSpace(text)||text.Length>96||text.IndexOfAny(new[]{'\0','\r','\n'})>=0)
            throw new InvalidDataException("Explicit bounded science options are required.");
        return text;
    }

    private static string Optional(string text)
    {return String.IsNullOrEmpty(text)?null:Required(text);}
}

internal static class ScienceProjectPaths
{
    // Lexical validation only; ScienceProjectClient and the companion
    // enforce file existence/type, local drives and new-only publication.
    internal static string Explicit(string value,string suffix)
    {
        if(String.IsNullOrEmpty(value)||value.Length<4||value[1]!=':'||value[2]!='\\'||
            !((value[0]>='A'&&value[0]<='Z')||(value[0]>='a'&&value[0]<='z'))||
            value.IndexOf(':',2)>=0||value.IndexOf('/')>=0||Array.IndexOf(value.Split('\\'),"..")>=0||
            !String.Equals(Path.GetExtension(value),suffix,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Expected an explicit absolute "+suffix+" path.");
        return Path.GetFullPath(value);
    }
}

internal interface IScienceProjectTransport
{
    Task<ScienceProjectClient.Snapshot> Stage(ScienceProjectSelection selection,CancellationToken token);
    Task<ScienceProjectClient.Snapshot> Open(string path,CancellationToken token);
    Task<string> Preview(ScienceProjectClient.Snapshot snapshot,CancellationToken token);
    Task<string> InspectModel(ScienceProjectClient.Snapshot snapshot,CancellationToken token);
    Task Save(ScienceProjectClient.Snapshot snapshot,string destination,CancellationToken beforeCommit);
}

internal sealed class ScienceProjectTransport:IScienceProjectTransport
{
    private readonly ScienceProjectClient client;
    internal ScienceProjectTransport(ScienceProjectClient cli)
    {
        if(cli==null)throw new ArgumentNullException("cli");
        client=cli;
    }

    public Task<ScienceProjectClient.Snapshot> Stage(ScienceProjectSelection s,CancellationToken token)
    {
        return client.Stage(s.CsvPath,s.First.ToString(CultureInfo.InvariantCulture),
            s.Last.ToString(CultureInfo.InvariantCulture),s.Offset,s.Unit,s.Gap,s.Minimum,s.Maximum,
            null,true,token); // existing compound projects may reopen; no implicit attach
    }
    public Task<ScienceProjectClient.Snapshot> Open(string path,CancellationToken token)
    {return client.Open(path,token);}
    public Task<string> Preview(ScienceProjectClient.Snapshot snapshot,CancellationToken token)
    {return client.Preview(snapshot,token);}
    public Task<string> InspectModel(ScienceProjectClient.Snapshot snapshot,CancellationToken token)
    {return client.InspectModelSource(snapshot,true,token);}
    public Task Save(ScienceProjectClient.Snapshot snapshot,string destination,CancellationToken beforeCommit)
    {return client.SaveNew(snapshot,destination,true,beforeCommit);}
}

internal sealed class ScienceProjectFocus
{
    internal readonly Guid DocumentId;
    internal readonly long Revision;
    // Host passes a stable, identity-bearing object (e.g. its ScienceDocument).
    // Revision belongs to that tab: navigation and structural mutations revoke it.
    internal readonly object TabIdentity;

    internal ScienceProjectFocus(Guid id,long revision,object identity)
    {
        if(id==Guid.Empty||identity==null||revision<0)
            throw new ArgumentException("A live document context is required.");
        DocumentId=id;Revision=revision;TabIdentity=identity;
    }

    internal bool Matches(ScienceProjectFocus other)
    {
        return other!=null&&DocumentId==other.DocumentId&&Revision==other.Revision&&
            Object.ReferenceEquals(TabIdentity,other.TabIdentity);
    }
}

internal sealed class ScienceProjectTab<T> where T:class
{
    internal readonly Guid DocumentId;
    internal readonly object TabIdentity;
    internal readonly ScienceProjectClient.Snapshot Frozen;
    internal readonly T Preview;
    internal readonly string SavedPath;

    internal ScienceProjectTab(Guid id,object identity,ScienceProjectClient.Snapshot frozen,T view,string path)
    {DocumentId=id;TabIdentity=identity;Frozen=frozen;Preview=view;SavedPath=path;}

    internal bool Unsaved {get{return SavedPath==null;}}
    internal bool EmbeddedModel {get{return Frozen.HasEngineering;}}
    internal int ChargedBytes
    {
        get
        {
            return ScienceProjectTab<T>.Charge(Frozen);
        }
    }
    internal static int Charge(ScienceProjectClient.Snapshot frozen)
    {
        // Account for the exact archive bytes and the resident UTF-16
        // preview, conservatively no less than its UTF-8 payload size.
        int utf8=Encoding.UTF8.GetByteCount(frozen.PreviewJson);
        if(frozen.ArchiveBytes>ScienceProjectClient.ArchiveLimit||utf8>ScienceProjectClient.PreviewLimit)
            throw new InvalidDataException("Science archive exceeds the desktop budget.");
        return checked(frozen.ArchiveBytes+Math.Max(utf8,2*frozen.PreviewJson.Length));
    }
    internal string FigureCaptureDigest {get{return Frozen.CaptureDigest;}}
    internal const string FigureSourceLabel="Archived legacy fiber selection (original CSV name not stored)";
    internal const string ScopeNotice="Stores source header lines 1–3 (including A1–A3) and the selected original rows. Titles or labels can themselves contain path text; no automatic redaction.";
}

internal sealed class ScienceProjectController<T>:IDisposable where T:class
{
    internal sealed class Read<TValue>
    {
        internal readonly ScienceProjectFocus Focus;
        internal readonly object Generation;
        internal readonly CancellationToken CallerCancellation;
        internal readonly TValue Value;
        internal Read(ScienceProjectFocus focus,object generation,CancellationToken callerCancellation,TValue value)
        {Focus=focus;Generation=generation;CallerCancellation=callerCancellation;Value=value;}
    }

    internal sealed class Prepared
    {
        internal readonly ScienceProjectClient.Snapshot Frozen;
        internal readonly T Preview;
        internal readonly string Path;
        internal Prepared(ScienceProjectClient.Snapshot frozen,T preview,string path)
        {Frozen=frozen;Preview=preview;Path=path;}
        internal int ChargedBytes {get{return ScienceProjectTab<T>.Charge(Frozen);}}
    }

    // Describe obtains the scope for the separate Save As dialog. It alone
    // grants no consent; a later affirmative click and the same owner, kind,
    // snapshot and destination are required.
    internal sealed class SaveDescription
    {
        internal readonly string Destination, ArchiveDigest;
        internal readonly ScienceProjectTab<T> Tab;
        internal readonly ScienceProjectFocus Focus;
        internal readonly object Generation;
        internal SaveDescription(string path,ScienceProjectTab<T> tab,ScienceProjectFocus focus,object generation)
        {Destination=path;Tab=tab;Focus=focus;Generation=generation;ArchiveDigest=tab.Frozen.ArchiveDigest;}
        internal bool IncludesEntireEngineeringArchive {get{return Tab.EmbeddedModel;}}
    }

    internal sealed class SaveResult
    {
        // The CLI acknowledged a successful commit for this path. Rebind is
        // null when the original tab/intent is gone; do not attach it elsewhere.
        internal readonly string Destination;
        internal readonly Read<ScienceProjectTab<T>> Rebind;
        internal SaveResult(string destination,Read<ScienceProjectTab<T>> rebind)
        {Destination=destination;Rebind=rebind;}
    }

    private sealed class Work:IDisposable
    {
        internal readonly ScienceProjectFocus Owner;
        internal readonly object Token;
        internal readonly CancellationTokenSource Stop;
        internal readonly bool Publish;
        // Immutable projection after a switch; UI cannot silently retract an
        // already launched SaveNew. It may only refuse to adopt the result.
        internal readonly CancellationToken Cancellation,CallerCancellation;

        internal Work(ScienceProjectFocus owner,object generation,CancellationToken token,bool publish)
        {
            Owner=owner;Token=generation;Publish=publish;CallerCancellation=token;
            Stop=CancellationTokenSource.CreateLinkedTokenSource(token);
            Cancellation=Stop.Token;
        }
        internal void Revoke()
        {
            if(Publish)return;
            try{Stop.Cancel();}
            catch(ObjectDisposedException){}
            catch(AggregateException){}
            // A misbehaving cancellation callback cannot revive the old
            // generation or abort an already-accepted focus transition.
        }
        public void Dispose(){Stop.Dispose();}
    }

    private readonly object gate=new object();
    private readonly IScienceProjectTransport transport;
    private readonly Func<string,T> parse;
    private readonly Action<ScienceProjectSelection,T> checkSelection;
    private object generation=new object();
    private ScienceProjectFocus current;
    private Work pending;
    private bool disposed;

    internal ScienceProjectController(IScienceProjectTransport gateway,Func<string,T> parsePreview,
        Action<ScienceProjectSelection,T> validateSelection)
    {
        if(gateway==null||parsePreview==null||validateSelection==null)
            throw new ArgumentException("The companion and typed preview/scope validators are required.");
        transport=gateway;parse=parsePreview;checkSelection=validateSelection;
    }

    // Call on tab switch, source/revision replacement, and (for a cancelling
    // transition) result-page change. null means no eligible owner context.
    internal void Focus(ScienceProjectFocus next)
    {
        Work revoke;
        lock(gate)
        {
            if(disposed)return;
            if(current==null?next==null:current.Matches(next))return;
            current=next;
            generation=new object();
            revoke=pending;
        }
        if(revoke!=null)revoke.Revoke();
    }

    // Dialog replacement, changed options and explicit cancel may invalidate
    // an intent even without changing the owner or model revision.
    internal void InvalidateIntent()
    {
        Work revoke;
        lock(gate)
        {
            if(disposed)return;
            generation=new object();
            revoke=pending;
        }
        if(revoke!=null)revoke.Revoke();
    }

    internal void Close(Guid id)
    {
        Work revoke;
        lock(gate)
        {
            if(disposed||current==null||current.DocumentId!=id)return;
            current=null;generation=new object();revoke=pending;
        }
        if(revoke!=null)revoke.Revoke();
    }

    private Work Begin(ScienceProjectFocus expected,ScienceProjectTab<T> tab,
        CancellationToken cancel,SaveDescription approval)
    {
        cancel.ThrowIfCancellationRequested();
        Work revoke,next;
        lock(gate)
        {
            NeedOwner(expected,tab);
            if(pending!=null&&pending.Publish)throw new InvalidOperationException("A save is already committing.");
            if(approval!=null&&(!Object.ReferenceEquals(approval.Generation,generation)||
                !Object.ReferenceEquals(approval.Tab,tab)||!approval.Focus.Matches(expected)||
                approval.ArchiveDigest!=tab.Frozen.ArchiveDigest))
                throw new InvalidOperationException("Save approval expired; confirm the current frozen archive.");
            revoke=pending;
            generation=new object();
            next=new Work(expected,generation,cancel,approval!=null);
            pending=next;
        }
        if(revoke!=null)revoke.Revoke();
        return next;
    }

    private void NeedOwner(ScienceProjectFocus focus,ScienceProjectTab<T> tab)
    {
        if(disposed)throw new ObjectDisposedException("ScienceProjectController");
        if(current==null||!current.Matches(focus)||tab!=null&&(tab.DocumentId!=focus.DocumentId||
            !Object.ReferenceEquals(tab.TabIdentity,focus.TabIdentity)))
            throw new InvalidOperationException("The science request no longer belongs to the active tab.");
    }

    private void End(Work work)
    {
        lock(gate){if(Object.ReferenceEquals(pending,work))pending=null;}
        work.Dispose();
    }

    private bool Current(Work work)
    {
        lock(gate)
            return !disposed&&!work.Cancellation.IsCancellationRequested&&current!=null&&current.Matches(work.Owner)&&
                Object.ReferenceEquals(generation,work.Token)&&Object.ReferenceEquals(pending,work);
    }

    internal bool MayApply<TValue>(Read<TValue> result)
    {
        lock(gate)return result!=null&&!disposed&&!result.CallerCancellation.IsCancellationRequested&&current!=null&&current.Matches(result.Focus)&&
            Object.ReferenceEquals(result.Generation,generation);
    }

    private T Decode(string json)
    {
        var document=parse(json);
        if(document==null)throw new InvalidDataException("The archive did not yield a validated legacy science viewport.");
        return document;
    }

    internal async Task<Read<Prepared>> Stage(ScienceProjectFocus expected,ScienceProjectSelection selection,
        bool confirmOriginalHeadersAndRows,CancellationToken cancel)
    {
        if(selection==null)throw new ArgumentNullException("selection");
        if(!confirmOriginalHeadersAndRows)throw new InvalidOperationException("Confirm retention of the original header and row bytes.");
        var work=Begin(expected,null,cancel,null);
        try
        {
            var snapshot=await transport.Stage(selection,work.Cancellation);
            if(!Current(work))return null;
            if(snapshot==null||snapshot.HasEngineering)
                throw new InvalidDataException("A new desktop science capture cannot implicitly include a model.");
            var view=Decode(snapshot.PreviewJson);
            checkSelection(selection,view);
            return Current(work)?new Read<Prepared>(work.Owner,work.Token,work.CallerCancellation,new Prepared(snapshot,view,null)):null;
        }
        catch(Exception){if(!Current(work))return null;throw;}
        finally{End(work);}
    }

    internal async Task<Read<Prepared>> Open(ScienceProjectFocus expected,string archivePath,CancellationToken cancel)
    {
        var path=ScienceProjectPaths.Explicit(archivePath,".rusp");
        var work=Begin(expected,null,cancel,null);
        try
        {
            var snapshot=await transport.Open(path,work.Cancellation);
            if(!Current(work))return null;
            if(snapshot==null)throw new InvalidDataException("Missing archive snapshot.");
            var view=Decode(snapshot.PreviewJson);
            return Current(work)?new Read<Prepared>(work.Owner,work.Token,work.CallerCancellation,new Prepared(snapshot,view,path)):null;
        }
        catch(Exception){if(!Current(work))return null;throw;}
        finally{End(work);}
    }

    // Host checks document budget first and calls Adopt immediately before
    // the synchronous tab attachment. No await/re-read/path lookup between.
    internal ScienceProjectTab<T> Adopt(Read<Prepared> ready,Guid newId,object newIdentity)
    {
        lock(gate)
        {
            if(!MayApply(ready))throw new InvalidOperationException("The prepared science document is stale.");
            if(newId==Guid.Empty||newIdentity==null||newId==ready.Focus.DocumentId||
                Object.ReferenceEquals(newIdentity,ready.Focus.TabIdentity))
                throw new ArgumentException("A fresh typed science tab is required, not an old model tab.");
            generation=new object(); // consume the prepared intent exactly once
            return new ScienceProjectTab<T>(newId,newIdentity,ready.Value.Frozen,ready.Value.Preview,ready.Value.Path);
        }
    }

    internal async Task<Read<T>> Preview(ScienceProjectFocus expected,ScienceProjectTab<T> doc,CancellationToken cancel)
    {
        if(doc==null)throw new ArgumentNullException("doc");
        var work=Begin(expected,doc,cancel,null);
        try
        {
            var json=await transport.Preview(doc.Frozen,work.Cancellation);
            if(!Current(work))return null;
            if(!String.Equals(json,doc.Frozen.PreviewJson,StringComparison.Ordinal))
                throw new InvalidDataException("Recompute differs from the active frozen picture. Reopen explicitly to review.");
            var view=Decode(json);
            return Current(work)?new Read<T>(work.Owner,work.Token,work.CallerCancellation,view):null;
        }
        catch(Exception){if(!Current(work))return null;throw;}
        finally{End(work);}
    }

    internal async Task<Read<string>> InspectModel(ScienceProjectFocus expected,ScienceProjectTab<T> doc,bool explicitlyAsked,
        CancellationToken cancel)
    {
        if(doc==null)throw new ArgumentNullException("doc");
        if(!explicitlyAsked||!doc.EmbeddedModel)
            throw new InvalidOperationException("No explicit read-only embedded model inspection was requested.");
        var work=Begin(expected,doc,cancel,null);
        try
        {
            var text=await transport.InspectModel(doc.Frozen,work.Cancellation);
            if(String.IsNullOrEmpty(text))throw new InvalidDataException("Missing embedded model source.");
            return Current(work)?new Read<string>(work.Owner,work.Token,work.CallerCancellation,text):null;
        }
        catch(Exception){if(!Current(work))return null;throw;}
        finally{End(work);}
    }

    internal SaveDescription DescribeSave(ScienceProjectFocus expected,ScienceProjectTab<T> tab,string newPath)
    {
        if(tab==null)throw new ArgumentNullException("tab");
        var path=ScienceProjectPaths.Explicit(newPath,".rusp");
        if(String.Equals(path,tab.SavedPath,StringComparison.OrdinalIgnoreCase))
            throw new IOException("Save As requires a new .rusp name.");
        lock(gate)
        {
            NeedOwner(expected,tab);
            if(pending!=null)throw new InvalidOperationException("Finish or cancel the previous science request first.");
            generation=new object(); // replacing the dialog expires the prior proposal
            return new SaveDescription(path,tab,expected,generation);
        }
    }

    internal async Task<SaveResult> Save(ScienceProjectFocus expected,ScienceProjectTab<T> doc,
        SaveDescription approved,bool separatelyConfirmed,CancellationToken beforeCommit)
    {
        if(doc==null||approved==null||!separatelyConfirmed)
            throw new InvalidOperationException("Explicitly confirm Save As and its retained original byte scope.");
        var path=ScienceProjectPaths.Explicit(approved.Destination,".rusp");
        if(!String.Equals(path,approved.Destination,StringComparison.Ordinal)||
            String.Equals(path,doc.SavedPath,StringComparison.OrdinalIgnoreCase))
            throw new IOException("Save As requires the exact approved new science-project path.");
        var work=Begin(expected,doc,beforeCommit,approved);
        try
        {
            // The transport may only write the passed snapshot under the
            // approved new name. No CSV path enters this call.
            work.Cancellation.ThrowIfCancellationRequested();
            if(!Current(work))throw new OperationCanceledException("Save approval was revoked before publication.");
            await transport.Save(doc.Frozen,approved.Destination,work.Cancellation);
            var rebound=Current(work)?
                new Read<ScienceProjectTab<T>>(work.Owner,work.Token,work.CallerCancellation,
                    new ScienceProjectTab<T>(doc.DocumentId,doc.TabIdentity,doc.Frozen,doc.Preview,approved.Destination)):null;
            return new SaveResult(approved.Destination,rebound);
            // In particular, do not swallow errors here: a timed-out
            // publication may have produced a file, even without an ACK.
        }
        finally{End(work);}
    }

    public void Dispose()
    {
        Work revoke;
        lock(gate)
        {
            if(disposed)return;
            disposed=true;current=null;generation=new object();revoke=pending;
        }
        if(revoke!=null)revoke.Revoke();
    }
}

