// Isolated 07-B controller. No window, path selection, process creation or worker retry.
using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

internal sealed class CanvasLiveMark
{
    internal readonly CanvasWaveStatus Status;
    internal readonly int Committed, Accepted, Rejected, Events, BoundaryEvents;
    internal readonly long Work;
    internal readonly string Solver, BoundaryKind, TimeText, Error;
    internal readonly ReadOnlyCollection<CanvasWaveChannel> Headers;
    internal readonly ReadOnlyDictionary<string,int> Ticks;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private static readonly CultureInfo Invariant=CultureInfo.InvariantCulture;
    private static readonly string[] SolverNames={"euler","rk2","rk4","rk45","backward","bdf2","discrete"};

    private CanvasLiveMark(CanvasWaveStatus status,int committed,int accepted,int rejected,int events,int boundaryEvents,long work,
        string solver,string kind,string time,string error,IList<CanvasWaveChannel> channels,IDictionary<string,int> ticks)
    {
        Status=status;Committed=committed;Accepted=accepted;Rejected=rejected;Events=events;BoundaryEvents=boundaryEvents;Work=work;
        Solver=solver;BoundaryKind=kind;TimeText=time;Error=error;
        Headers=new ReadOnlyCollection<CanvasWaveChannel>(new List<CanvasWaveChannel>(channels));
        Ticks=new ReadOnlyDictionary<string,int>(new Dictionary<string,int>(ticks,StringComparer.Ordinal));
    }

    internal static CanvasLiveMark Read(CanvasWorkerReply reply)
    {
        if(reply==null||!reply.IsOk)throw new InvalidDataException(reply==null?"Missing live-session reply.":reply.RequestError);
        if(String.IsNullOrEmpty(reply.Json)||Utf8.GetByteCount(reply.Json)>128*1024)
            throw new InvalidDataException("Live acknowledgement exceeds its metadata budget.");
        IDictionary<string,object> map=Map(new JavaScriptSerializer{MaxJsonLength=128*1024,RecursionLimit=48}.DeserializeObject(reply.Json));
        CanvasWaveStatus status;switch(Field(map,"status") as string){
            case "paused":status=CanvasWaveStatus.Paused;break;
            case "running":status=CanvasWaveStatus.Running;break;
            case "finished":status=CanvasWaveStatus.Finished;break;
            case "failed":status=CanvasWaveStatus.Failed;break;
            default:throw Invalid("unrecognized solver state");
        }
        string solver=Field(map,"solver") as string;
        if(Array.IndexOf(SolverNames,solver)<0)throw Invalid("unrecognized solver");
        long work=Whole(Field(map,"work"),Int64.MaxValue);
        int events=(int)Whole(Field(map,"eventCount"),Int32.MaxValue);
        int committed=0,accepted=0,rejected=0,boundaryEvents=0;string time=null,kind=null;
        object boundary=Field(map,"boundary");
        if(boundary!=null)
        {
            var b=Map(boundary);
            committed=1+(int)Whole(Field(b,"index"),CanvasWaveReader.MaxSamples-1);
            accepted=(int)Whole(Field(b,"accepted"),Int32.MaxValue);
            rejected=(int)Whole(Field(b,"rejected"),Int32.MaxValue);
            boundaryEvents=(int)Whole(Field(b,"events"),events);
            kind=Field(b,"kind") as string;
            time=Field(b,"timeText") as string;
            double t;
            if((kind!="calendar"&&kind!="event")||String.IsNullOrEmpty(time)||time.Length>352||
                !Double.TryParse(time,NumberStyles.Float,Invariant,out t)||!Finite(t)||t<0)
                throw Invalid("invalid committed boundary");
        }
        var raw=Field(map,"channels") as IList;
        if(raw==null||raw.Count>CanvasWaveReader.MaxChannels||((raw.Count==0)!=(committed==0)))
            throw Invalid("missing or oversized Scope metadata");
        var output=new List<CanvasWaveChannel>();
        var names=new HashSet<string>(StringComparer.Ordinal);
        foreach(var cell in raw)
        {
            var c=Map(cell);
            var item=new CanvasWaveChannel(Field(c,"name") as string,Field(c,"unit") as string);
            if(!names.Add(item.Name))throw Invalid("duplicate Scope identity");
            if(!(Field(c,"valueText") is string))throw Invalid("missing observed value");
            output.Add(item);
        }
        var ticks=new Dictionary<string,int>(StringComparer.Ordinal);
        var tickMap=Map(Field(map,"ticks"));
        if(tickMap.Count>512)throw Invalid("tick count metadata");
        foreach(var pair in tickMap)
        {
            if(!CanvasWaveReader.ValidName(pair.Key))throw Invalid("tick channel identity");
            ticks.Add(pair.Key,(int)Whole(pair.Value,Int32.MaxValue));
        }
        object reason=Field(map,"error");
        string error=reason as string;
        if(status==CanvasWaveStatus.Failed?String.IsNullOrWhiteSpace(error):reason!=null)
            throw Invalid("failure reason does not match its status");
        if(status==CanvasWaveStatus.Finished&&committed==0)throw Invalid("finished without a committed sample");
        return new CanvasLiveMark(status,committed,accepted,rejected,events,boundaryEvents,work,solver,kind,time,error,output,ticks);
    }

    private static IDictionary<string,object> Map(object raw)
    {var map=raw as IDictionary<string,object>;if(map==null)throw Invalid("expected metadata object");return map;}
    private static object Field(IDictionary<string,object> map,string name)
    {object obj;if(!map.TryGetValue(name,out obj))throw Invalid("missing "+name);return obj;}
    private static long Whole(object raw,long maximum)
    {
        if(!(raw is Int32)&&!(raw is Int64)&&!(raw is Decimal))throw Invalid("expected integer metadata");
        decimal v=Convert.ToDecimal(raw,Invariant);
        if(v<0||v>maximum||Decimal.Truncate(v)!=v)throw Invalid("integer metadata outside its bounds");
        return (long)v;
    }
    private static bool Finite(double x){return !Double.IsNaN(x)&&!Double.IsInfinity(x);}
    private static InvalidDataException Invalid(string reason){return new InvalidDataException("Invalid live canvas acknowledgement: "+reason+".");}
}

internal sealed class CanvasLiveController
{
    internal const int LiveRows=128,PageRows=512,DriveBatch=32,RefreshBudgetMs=60;
    private const int DemandNone=0,DemandPause=1,DemandStop=2;
    private readonly CanvasWaveOwner owner;
    private readonly Func<string,CancellationToken,Task<CanvasWorkerReply>> transport;
    private readonly Func<CanvasWaveOwner> current;
    private readonly Dictionary<string,CanvasWaveChannel> declared;
    private readonly Dictionary<int,double> anchors=new Dictionary<int,double>();
    private readonly CancellationToken lifetime;
    private int urgent,occupied;
    private bool attempted,stopped;
    private CanvasLiveMark mark;
    private CanvasWaveSeal seal;

    internal CanvasLiveController(CanvasWaveOwner owner,IList<CanvasWaveChannel> scopes,
        Func<string,CancellationToken,Task<CanvasWorkerReply>> transport,Func<CanvasWaveOwner> current,CancellationToken lifetime)
    {
        if(!owner.Matches(owner)||transport==null||current==null)throw new ArgumentException("A bound live canvas worker is required.");
        if(scopes==null||scopes.Count<1||scopes.Count>CanvasWaveReader.MaxChannels)
            throw new ArgumentException("Live viewing requires one to twelve confirmed Scope channels.");
        this.owner=owner;this.transport=transport;this.current=current;this.lifetime=lifetime;
        declared=new Dictionary<string,CanvasWaveChannel>(StringComparer.Ordinal);
        foreach(var item in scopes)
        {
            if(item==null||declared.ContainsKey(item.Name))throw new ArgumentException("Expected distinct confirmed Scope identities.");
            declared.Add(item.Name,item);
        }
    }
    internal CanvasWaveOwner Owner {get{return owner;}}
    internal CanvasLiveMark Mark {get{return mark;}}
    internal CanvasWaveSeal Seal {get{return seal;}}
    internal bool HasDemand {get{return Volatile.Read(ref urgent)!=DemandNone;}}
    internal bool StopRequested {get{return Volatile.Read(ref urgent)==DemandStop;}}
    internal bool Stopped {get{return stopped;}}
    internal void RequestPause(){Interlocked.CompareExchange(ref urgent,DemandPause,DemandNone);}
    internal void RequestStop(){Interlocked.Exchange(ref urgent,DemandStop);}

    internal Task InitializeAsync(){return Exclusive(async ()=>{
        if(attempted)throw new InvalidOperationException("A live controller can initialize a worker run only once.");
        attempted=true;
        CanvasLiveMark result=CanvasLiveMark.Read(await Send("live-new").ConfigureAwait(false));
        if(result.Status!=CanvasWaveStatus.Paused||result.Committed!=0)
            throw new InvalidDataException("New live run did not start paused before the first boundary.");
        mark=result;
        await Drain().ConfigureAwait(false);
    });}
    internal Task StepAsync(){return Exclusive(async ()=>{
        await Drain().ConfigureAwait(false);
        if(stopped||mark==null||mark.Status!=CanvasWaveStatus.Paused)return;
        await Change("live-step",true,CanvasWaveStatus.Paused).ConfigureAwait(false);
        await Drain().ConfigureAwait(false);
    });}
    internal Task ResumeAsync(){return Exclusive(async ()=>{
        if(HasDemand){await Drain().ConfigureAwait(false);return;}
        if(stopped||mark==null||mark.Status!=CanvasWaveStatus.Paused)return;
        await Change("live-resume",false,CanvasWaveStatus.Running).ConfigureAwait(false);
        await Drain().ConfigureAwait(false);
    });}
    internal Task DriveAsync(){return Exclusive(async ()=>{
        await Drain().ConfigureAwait(false);
        if(stopped||mark==null||mark.Status!=CanvasWaveStatus.Running)return;
        var clock=Stopwatch.StartNew();
        for(int i=0;i<DriveBatch&&mark.Status==CanvasWaveStatus.Running;i++)
        {
            if(HasDemand)break; // Once one request is issued, it may commit one boundary before the demand.
            await Change("live-advance",true,CanvasWaveStatus.Running).ConfigureAwait(false);
            if(clock.ElapsedMilliseconds>=RefreshBudgetMs)break;
        }
        await Drain().ConfigureAwait(false);
    });}
    internal Task ApplyDemandAsync(){return Exclusive(Drain);}
    internal Task<CanvasWaveSeal> SealAsync(){return Exclusive(async ()=>{
        await Drain().ConfigureAwait(false);
        if(stopped||mark==null||mark.Status!=CanvasWaveStatus.Finished)
            throw new InvalidOperationException("An incomplete or stopped run cannot be sealed.");
        if(seal!=null)return seal;
        var result=CanvasWaveReader.ReadSeal(await Send("native-live-seal").ConfigureAwait(false),owner,current(),
            mark.Headers[0],mark.Headers,mark.Committed);
        if(result==null||result.Committed!=mark.Committed||result.Accepted!=mark.Accepted||
            result.Rejected!=mark.Rejected||result.EventCount!=mark.Events||result.Solver!=mark.Solver||
            !SameHeaders(result.Channels,mark.Headers))
            throw new InvalidDataException("The terminal receipt does not describe the frozen live run.");
        seal=result;
        await Drain().ConfigureAwait(false);
        return seal;
    });}
    internal Task<CanvasWavePage> FetchLiveAsync(int scope){return Exclusive(async ()=>{
        await Drain().ConfigureAwait(false);
        if(stopped||seal!=null||mark==null||mark.Committed==0)return null;
        if(scope<0||scope>=mark.Headers.Count)throw new ArgumentOutOfRangeException("scope");
        int start=Math.Max(0,mark.Committed-LiveRows);
        var request=new CanvasWaveRequest(owner,CanvasWavePhase.Live,mark.Headers[scope],start,LiveRows,mark.Committed,mark.Headers);
        var page=CanvasWaveReader.ReadPage(await Send(request.Command).ConfigureAwait(false),request,current(),lifetime);
        if(page==null||page.Committed!=mark.Committed||page.Next!=mark.Committed||page.Status!=mark.Status)
            throw new InvalidDataException("Live Scope page does not end at the acknowledged committed boundary.");
        await Drain().ConfigureAwait(false);
        return stopped?null:page;
    });}
    internal Task<CanvasWavePage> FetchResultAsync(int first,int scope,CancellationToken cancel){return Exclusive(async ()=>{
        await Drain().ConfigureAwait(false);
        RequireSealed();
        if(first<0||first>=seal.Committed||first%PageRows!=0||scope<0||scope>=seal.Channels.Count)
            throw new ArgumentOutOfRangeException("first");
        int from=first;
        while(from>0&&!anchors.ContainsKey(from))from-=PageRows;
        CanvasWavePage page=null;
        while(from<=first)
        {
            CheckConsumer(cancel);
            page=await ResultPage(from,scope).ConfigureAwait(false);
            if(from==first)break;
            if(page.Next<=from)throw new InvalidDataException("Result page cursor did not advance.");
            from=page.Next;
        }
        CheckConsumer(cancel);
        return page;
    });}
    // The adapter holds and atomically publishes the staging file; this method never
    // accepts a filename and cannot rename a target. The Stream remains caller-owned.
    internal Task WriteCsvAsync(Stream stage,CancellationToken cancel){return Exclusive(async ()=>{
        if(stage==null||!stage.CanWrite)throw new ArgumentException("A new writable staging stream is required.");
        await Drain().ConfigureAwait(false);
        RequireSealed();
        using(var writer=new StreamWriter(stage,new UTF8Encoding(false,true),65536,true))
        {
            writer.NewLine="\n";
            var header=new StringBuilder("time_s");
            foreach(var c in seal.Channels)header.Append(',').Append(c.Name).Append('_').Append(c.Unit);
            await writer.WriteLineAsync(header.ToString()).ConfigureAwait(false);
            for(int from=0;from<seal.Committed;)
            {
                CheckConsumer(cancel);
                var page=await ResultPage(from,0).ConfigureAwait(false);
                CheckConsumer(cancel);
                if(page.Next<=from)throw new InvalidDataException("Result export did not advance.");
                var lines=new StringBuilder();
                for(int i=0;i<page.RowCount;i++)
                {
                    for(int j=0;j<page.ColumnCount;j++)
                    {
                        if(j!=0)lines.Append(',');
                        lines.Append(page.Text(i,j));
                    }
                    lines.Append('\n');
                }
                await writer.WriteAsync(lines.ToString()).ConfigureAwait(false);
                from=page.Next;
            }
            await writer.FlushAsync().ConfigureAwait(false);
        }
        CheckConsumer(cancel);
    });}

    private void RequireSealed()
    {if(stopped||seal==null)throw new InvalidOperationException("Only an acknowledged sealed result may be used.");}
    private void CheckConsumer(CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        CheckOwner();
        if(StopRequested)throw new OperationCanceledException("The run was stopped before result publication.");
    }
    private async Task<CanvasWavePage> ResultPage(int first,int scope)
    {
        RequireSealed();
        double previous;
        double? anchor=null;
        if(first>0)
        {
            if(!anchors.TryGetValue(first,out previous))throw new InvalidDataException("No preceding committed time for this page.");
            anchor=previous;
        }
        var q=new CanvasWaveRequest(owner,CanvasWavePhase.Result,seal.Channels[scope],first,PageRows,seal.Committed,seal.Channels,seal.Committed,anchor);
        var p=CanvasWaveReader.ReadPage(await Send(q.Command).ConfigureAwait(false),q,current(),lifetime);
        if(p==null||p.Next!=Math.Min(first+PageRows,seal.Committed)||p.RowCount==0)
            throw new InvalidDataException("The sealed result page has the wrong extent.");
        int next=p.Next;
        if(next<seal.Committed)
        {
            double last=p.Value(p.RowCount-1,0),expected;
            if(anchors.TryGetValue(next,out expected)&&BitConverter.DoubleToInt64Bits(expected)!=BitConverter.DoubleToInt64Bits(last))
                throw new InvalidDataException("A sealed page boundary changed.");
            anchors[next]=last; // <= ceil(engine sample limit / page size), not cached waveforms.
        }
        return p;
    }
    private async Task Change(string command,bool advances,CanvasWaveStatus expect)
    {
        var before=mark;
        var next=CanvasLiveMark.Read(await Send(command).ConfigureAwait(false));
        if(next.Solver!=before.Solver||next.Committed<before.Committed||next.Accepted<before.Accepted||
            next.Rejected<before.Rejected||next.Events<before.Events||next.Work>before.Work)
            throw new InvalidDataException("A live reply moved its committed state backwards.");
        if(!advances)
        {
            if(next.Status!=expect||next.Committed!=before.Committed||next.Accepted!=before.Accepted||
                next.Rejected!=before.Rejected||next.Events!=before.Events||next.BoundaryEvents!=before.BoundaryEvents||next.Work!=before.Work||
                next.TimeText!=before.TimeText||!SameTicks(before,next))
                throw new InvalidDataException("Pause or resume advanced the solver unexpectedly.");
        }
        else if(next.Status==CanvasWaveStatus.Failed)
        {
            if(next.Committed!=before.Committed)throw new InvalidDataException("Failed solver published a partial boundary.");
        }
        else if(next.Committed!=before.Committed+1||
            next.BoundaryEvents!=next.Events-before.Events||
            (next.Status!=expect&&next.Status!=CanvasWaveStatus.Finished))
            throw new InvalidDataException("A live request did not acknowledge one accepted observable boundary.");
        if(next.Committed>0)
        {
            if(next.Headers.Count!=declared.Count)throw new InvalidDataException("The live Scope set changed after compilation.");
            foreach(var c in next.Headers)
            {
                CanvasWaveChannel expected;
                if(!declared.TryGetValue(c.Name,out expected)||!c.Matches(expected))
                    throw new InvalidDataException("The worker returned an undeclared Scope or changed its units.");
            }
            if(before.Headers.Count>0&&!SameHeaders(next.Headers,before.Headers))
                throw new InvalidDataException("Scope order changed during the run.");
        }
        mark=next;
    }
    private static bool SameHeaders(IList<CanvasWaveChannel> a,IList<CanvasWaveChannel> b)
    {
        if(a.Count!=b.Count)return false;
        for(int i=0;i<a.Count;i++)if(!a[i].Matches(b[i]))return false;
        return true;
    }
    private static bool SameTicks(CanvasLiveMark a,CanvasLiveMark b)
    {
        if(a.Ticks.Count!=b.Ticks.Count)return false;
        int n;
        foreach(var tick in a.Ticks)if(!b.Ticks.TryGetValue(tick.Key,out n)||n!=tick.Value)return false;
        return true;
    }

    private async Task Drain()
    {
        for(;;)
        {
            if(StopRequested)
            {
                if(!stopped&&!CanvasWaveReader.ReadStop(await Send("native-live-stop").ConfigureAwait(false),owner,current()))
                    throw new InvalidDataException("Stop was not acknowledged by the owning worker.");
                stopped=true;mark=null;seal=null;anchors.Clear();
                Interlocked.Exchange(ref urgent,DemandNone);
                return;
            }
            if(Interlocked.CompareExchange(ref urgent,DemandNone,DemandPause)!=DemandPause)return;
            if(mark!=null&&mark.Status==CanvasWaveStatus.Running)
                await Change("live-pause",false,CanvasWaveStatus.Paused).ConfigureAwait(false);
        }
    }
    private void CheckOwner(){lifetime.ThrowIfCancellationRequested();if(!owner.Matches(current()))throw new OperationCanceledException("The live canvas owner changed.");}
    private async Task<CanvasWorkerReply> Send(string command)
    {
        CheckOwner();
        // Lifetime cancellation can break a doomed transport. Pause/Stop/scope
        // selection/export cancellation do not pass cancellation into the pipe.
        var reply=await transport(command,lifetime).ConfigureAwait(false);
        CheckOwner();
        return reply;
    }
    private async Task Exclusive(Func<Task> action)
    {
        if(Interlocked.Exchange(ref occupied,1)!=0)throw new InvalidOperationException("A live canvas command is already pending.");
        try{CheckOwner();await action().ConfigureAwait(false);}finally{Volatile.Write(ref occupied,0);}
    }
    private async Task<T> Exclusive<T>(Func<Task<T>> action)
    {
        if(Interlocked.Exchange(ref occupied,1)!=0)throw new InvalidOperationException("A live canvas command is already pending.");
        try{CheckOwner();return await action().ConfigureAwait(false);}finally{Volatile.Write(ref occupied,0);}
    }
}
