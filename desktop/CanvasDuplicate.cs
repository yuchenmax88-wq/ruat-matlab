using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.Text;

// Pure intent and evidence bridge. The host alone owns the tab, worker,
// generation, ApplyAndConfirm edit ticket, safe fallback and UI publication.
// Call only with the same verified snapshot + native shapes and canonical
// worker "save" on each side of that host's transaction.
internal sealed class CanvasDuplicatePlan
{
    internal const string Verb="native-duplicate";
    private const int MaxCommand=6*1024,MaxReceipt=256*1024,MaxEvents=64;
    private static readonly CultureInfo Inv=CultureInfo.InvariantCulture;
    internal readonly ReadOnlyCollection<uint> Selected;
    internal readonly string Command;
    private readonly CanvasScene before;
    private readonly DraftProof proof;
    private readonly ReadOnlyCollection<uint> inner,incoming,outgoing;
    private readonly ReadOnlyCollection<string> ownedEvents;
    private readonly int dx,dy;
    private readonly object receiptAuthority=new object();

    private CanvasDuplicatePlan(CanvasScene scene,string confirmed,IEnumerable<uint> ids,int x,int y)
    {
        if(scene==null)throw new ArgumentNullException("scene");
        if(ids==null)throw new ArgumentNullException("ids");
        before=scene;dx=x;dy=y;
        var nodes=NodeIndex(before);
        var chosen=new SortedSet<uint>();
        foreach(uint id in ids)
        {
            CanvasNode item;
            if(chosen.Count>=CanvasScene.MaxNodes||id==0||
                !nodes.TryGetValue(id,out item)||!chosen.Add(id))
                throw Invalid("unknown, repeated or excessive selected node");
            Project(item.X,dx);Project(item.Y,dy);
        }
        if(chosen.Count==0||nodes.Count+chosen.Count>CanvasScene.MaxNodes)
            throw Invalid("empty selection or node limit");
        Selected=new List<uint>(chosen).AsReadOnly();

        var internalWires=new List<uint>();var inputs=new List<uint>();var outputs=new List<uint>();
        foreach(CanvasWire wire in before.Wires)
        {
            bool from=chosen.Contains(wire.From),to=chosen.Contains(wire.To);
            if(from&&to)internalWires.Add(wire.Id);
            else if(to)inputs.Add(wire.Id);
            else if(from)outputs.Add(wire.Id);
        }
        if(before.Wires.Count+internalWires.Count>CanvasScene.MaxWires)throw Invalid("connection limit");
        internalWires.Sort();inputs.Sort();outputs.Sort();
        inner=internalWires.AsReadOnly();incoming=inputs.AsReadOnly();outgoing=outputs.AsReadOnly();
        proof=DraftProof.Read(confirmed,before);
        var events=new List<string>();
        foreach(var rule in proof.Events)
            if(chosen.Contains(rule.Value.Target))events.Add(rule.Key);
        if(proof.Events.Count+events.Count>MaxEvents)throw Invalid("event limit");
        ownedEvents=events.AsReadOnly();
        AddCounter(proof.NextNode,Selected.Count);AddCounter(proof.NextWire,inner.Count);

        var command=new StringBuilder(Verb);
        command.Append('\0').Append(dx.ToString(Inv)).Append('\0').Append(dy.ToString(Inv));
        foreach(uint id in Selected)command.Append('\0').Append(id.ToString(Inv));
        if(command.Length>MaxCommand)throw Invalid("intent exceeds 6 KiB");
        Command=command.ToString();
    }

    internal static CanvasDuplicatePlan Create(CanvasScene scene,string confirmed,
        IEnumerable<uint> selected,int dx,int dy)
    {return new CanvasDuplicatePlan(scene,confirmed,selected,dx,dy);}

    // Only a checked receipt, not yet a committed UI selection or a file.
    // Recoverable worker failures should be handled by the host before
    // calling here, so they need not retire the document or its live run.
    internal CanvasDuplicateReceipt ReadReceipt(CanvasWorkerReply reply)
    {
        if(reply==null||reply.Id==0||!reply.IsOk)throw Invalid("no successful copy response");
        BoundedUtf8(reply.Json,MaxReceipt);
        var wire=new ReceiptWire(reply.Json);
        wire.Need("{\"schema\":1,\"nodes\":");
        var nodes=ReadMap(wire,Selected,proof.NextNode);
        wire.Need(",\"connections\":");
        var edges=ReadMap(wire,inner,proof.NextWire);
        wire.Need(",\"events\":[");
        var names=new HashSet<string>(proof.Events.Keys,StringComparer.Ordinal);
        var events=new List<CanvasDuplicateEvent>();
        for(int i=0;i<ownedEvents.Count;i++)
        {
            if(i>0)wire.Need(",");
            wire.Need("{\"source\":");
            string source=wire.Name();
            wire.Need(",\"copy\":");
            string copy=wire.Name();
            wire.Need("}");
            if(source!=ownedEvents[i]||!names.Add(copy))throw Invalid("unknown or duplicate event mapping");
            events.Add(new CanvasDuplicateEvent(source,copy));
        }
        wire.Need("]");
        wire.Need(",\"omittedIncoming\":");
        ReadList(wire,incoming);
        wire.Need(",\"omittedOutgoing\":");
        ReadList(wire,outgoing);
        wire.Need("}");
        wire.Finish();
        return new CanvasDuplicateReceipt(this,receiptAuthority,reply.Id,nodes,edges,events.AsReadOnly(),incoming,outgoing);
    }

    // Returns the verified clone IDs only. A valid proof is still subject
    // to the caller's same-worker / same-document / same-ticket check
    // before publishing; this class has no access to that owner.
    internal ReadOnlyCollection<uint> Confirm(CanvasDuplicateReceipt receipt,CanvasScene after,string confirmed)
    {
        if(receipt==null||!receipt.BelongsTo(this,receiptAuthority)||after==null)
            throw Invalid("receipt does not belong to this intention");
        if(after.Nodes.Count!=before.Nodes.Count+Selected.Count||
            after.Wires.Count!=before.Wires.Count+inner.Count)
            throw Invalid("unexpected new or missing graph items");
        var oldNodes=NodeIndex(before);var newNodes=NodeIndex(after);
        var oldWires=WireIndex(before);var newWires=WireIndex(after);
        var updated=DraftProof.Read(confirmed,after);
        if(updated.NextNode!=AddCounter(proof.NextNode,Selected.Count)||
            updated.NextWire!=AddCounter(proof.NextWire,inner.Count)||
            updated.Time!=proof.Time||updated.Solver!=proof.Solver||
            updated.Events.Count!=proof.Events.Count+ownedEvents.Count)
            throw Invalid("unexpected confirmed draft counters, time/solver or rule count");
        foreach(CanvasNode original in before.Nodes)
        {
            CanvasNode found;
            if(!newNodes.TryGetValue(original.Id,out found)||!SameShape(original,found)||
                original.X!=found.X||original.Y!=found.Y||original.Name!=found.Name)
                throw Invalid("an original block changed");
        }
        foreach(CanvasWire original in before.Wires)
        {
            CanvasWire found;
            if(!newWires.TryGetValue(original.Id,out found)||!SameWire(original,found,original.From,original.To))
                throw Invalid("an original connection changed");
        }
        var cloneIds=new List<uint>(Selected.Count);
        var map=new Dictionary<uint,uint>();
        foreach(var pair in receipt.Nodes)
        {
            CanvasNode clone,source=oldNodes[pair.Source];
            if(!newNodes.TryGetValue(pair.Copy,out clone)||oldNodes.ContainsKey(clone.Id)||!Identifier(clone.Name)||
                !SameShape(source,clone)||clone.X!=Project(source.X,dx)||clone.Y!=Project(source.Y,dy))
                throw Invalid("clone absent or moved, retyped, or missing authoritative port shape");
            cloneIds.Add(pair.Copy);
            map.Add(pair.Source,pair.Copy);
        }
        foreach(var pair in receipt.Connections)
        {
            CanvasWire clone,source=oldWires[pair.Source];
            if(!newWires.TryGetValue(pair.Copy,out clone)||oldWires.ContainsKey(clone.Id)||
                !SameWire(source,clone,map[source.From],map[source.To]))
                throw Invalid("cloned connection missing or wrongly remapped");
        }
        foreach(var item in proof.Events)
        {
            EventProof afterRule;
            if(!updated.Events.TryGetValue(item.Key,out afterRule)||
                !item.Value.Matches(afterRule,item.Value.Target))
                throw Invalid("an original event changed");
        }
        foreach(var pair in receipt.Events)
        {
            EventProof afterRule,source=proof.Events[pair.Source];
            if(!updated.Events.TryGetValue(pair.Copy,out afterRule)||
                !source.Matches(afterRule,map[source.Target]))
                throw Invalid("cloned event missing or wrongly remapped");
        }
        return cloneIds.AsReadOnly();
    }

    private static ReadOnlyCollection<CanvasDuplicateId> ReadMap(ReceiptWire scan,
        ReadOnlyCollection<uint> expected,uint next)
    {
        scan.Need("[");
        var result=new List<CanvasDuplicateId>(expected.Count);
        for(int i=0;i<expected.Count;i++)
        {
            if(i>0)scan.Need(",");
            scan.Need("{\"source\":");
            uint source=scan.Id();
            scan.Need(",\"copy\":");
            uint copy=scan.Id();
            scan.Need("}");
            if(source!=expected[i]||copy!=AddCounter(next,i))throw Invalid("unexpected source or newly assigned ID");
            result.Add(new CanvasDuplicateId(source,copy));
        }
        scan.Need("]");
        return result.AsReadOnly();
    }
    private static void ReadList(ReceiptWire scan,ReadOnlyCollection<uint> expected)
    {
        scan.Need("[");
        for(int i=0;i<expected.Count;i++)
        {
            if(i>0)scan.Need(",");
            if(scan.Id()!=expected[i])throw Invalid("missing, unknown or misclassified cut edge");
        }
        scan.Need("]");
    }
    private static Dictionary<uint,CanvasNode> NodeIndex(CanvasScene scene)
    {
        var map=new Dictionary<uint,CanvasNode>(scene.Nodes.Count);
        foreach(CanvasNode item in scene.Nodes)map.Add(item.Id,item);
        return map;
    }
    private static Dictionary<uint,CanvasWire> WireIndex(CanvasScene scene)
    {
        var map=new Dictionary<uint,CanvasWire>(scene.Wires.Count);
        foreach(CanvasWire item in scene.Wires)map.Add(item.Id,item);
        return map;
    }
    private static int Project(int initial,int delta)
    {
        long result=(long)initial+delta;
        if(result<-CanvasScene.CoordinateLimit||result>CanvasScene.CoordinateLimit)
            throw Invalid("copy offset exceeds the world-coordinate bound");
        return (int)result;
    }
    private static uint AddCounter(uint next,int count)
    {
        ulong result=(ulong)next+(uint)count;
        if(result>UInt32.MaxValue)throw Invalid("stable ID counter would overflow");
        return (uint)result;
    }
    private static bool SameShape(CanvasNode old,CanvasNode next)
    {
        return old.Kind==next.Kind&&old.Unit==next.Unit&&old.Args==next.Args&&
            old.Inputs==next.Inputs&&old.Outputs==next.Outputs;
    }
    private static bool SameWire(CanvasWire old,CanvasWire next,uint from,uint to)
    {return next.From==from&&next.To==to&&next.Output==old.Output&&next.Input==old.Input;}
    private static bool Alpha(char c){return c>='a'&&c<='z'||c>='A'&&c<='Z';}
    private static bool Identifier(string value)
    {
        if(String.IsNullOrEmpty(value)||value.Length>48||!Alpha(value[0]))return false;
        foreach(char c in value)if(!Alpha(c)&&(c<'0'||c>'9')&&c!='_')return false;
        return true;
    }
    private static InvalidDataException Invalid(string detail)
    {return new InvalidDataException("Invalid canvas duplicate: "+detail+".");}



    private sealed class EventProof
    {
        internal readonly uint Target;
        private readonly string direction,threshold,reset;
        internal EventProof(uint target,string direction,string threshold,string reset)
        {Target=target;this.direction=direction;this.threshold=threshold;this.reset=reset;}
        internal bool Matches(EventProof other,uint target)
        {return other!=null&&other.Target==target&&other.direction==direction&&other.threshold==threshold&&other.reset==reset;}
    }

    // Projection of a trusted worker.save, not a .canvas file parser.
    // Node/wire data still comes only from the same Rust snapshot/shapes;
    // the three parts not available in CanvasScene are observed exactly.
    private sealed class DraftProof
    {
        internal readonly uint NextNode,NextWire;
        internal string Time,Solver;
        internal readonly SortedDictionary<string,EventProof> Events=
            new SortedDictionary<string,EventProof>(StringComparer.Ordinal);
        private DraftProof(uint nextNode,uint nextWire){NextNode=nextNode;NextWire=nextWire;}

        internal static DraftProof Read(string text,CanvasScene scene)
        {
            BoundedUtf8(text,CanvasWorker.GraphDocumentLimit);
            if(!text.StartsWith("ruat-graph-document 1\n",StringComparison.Ordinal)||
                !text.EndsWith("\n",StringComparison.Ordinal)||text.IndexOf('\r')>=0||text.IndexOf('\0')>=0)
                throw Invalid("expected canonical worker-save v1 text");
            var nodes=NodeIndex(scene);
            using(var input=new StringReader(text))
            {
                input.ReadLine();
                var counters=(input.ReadLine()??"").Split(' ');
                if(counters.Length!=3||counters[0]!="next")throw Invalid("expected canonical next counters");
                var evidence=new DraftProof(CanonicalId(counters[1]),CanonicalId(counters[2]));
                foreach(uint id in nodes.Keys)if(id>=evidence.NextNode)throw Invalid("invalid prior node counter");
                foreach(CanvasWire wire in scene.Wires)if(wire.Id>=evidence.NextWire)throw Invalid("invalid prior connection counter");
                string line,lastEvent=null;
                int actualNodes=0,actualWires=0,rank=0;
                while((line=input.ReadLine())!=null)
                {
                    BoundedUtf8(line,8192);
                    int nextRank;
                    if(line.StartsWith("time ",StringComparison.Ordinal))
                    {
                        var fields=line.Split(' ');
                        if(evidence.Time!=null||fields.Length!=3||!Token(fields[1])||!Token(fields[2]))
                            throw Invalid("invalid repeated time identity");
                        nextRank=1;evidence.Time=line;
                    }
                    else if(line.StartsWith("solver ",StringComparison.Ordinal))
                    {
                        if(evidence.Solver!=null)throw Invalid("invalid repeated solver identity");
                        nextRank=2;evidence.Solver=line;
                    }
                    else if(line.StartsWith("node ",StringComparison.Ordinal))
                    {
                        nextRank=3;
                        if(++actualNodes>scene.Nodes.Count)throw Invalid("worker-save node count disagrees with snapshot");
                    }
                    else if(line.StartsWith("connection ",StringComparison.Ordinal))
                    {
                        nextRank=4;
                        if(++actualWires>scene.Wires.Count)throw Invalid("worker-save connection count disagrees with snapshot");
                    }
                    else if(line.StartsWith("event ",StringComparison.Ordinal))
                    {
                        nextRank=5;
                        var items=line.Split(' ');
                        if(evidence.Events.Count>=MaxEvents||items.Length!=6||!Identifier(items[2])||
                            !Token(items[3])||!Token(items[4])||!Token(items[5])||evidence.Events.ContainsKey(items[2])||
                            lastEvent!=null&&StringComparer.Ordinal.Compare(lastEvent,items[2])>=0)
                            throw Invalid("invalid or duplicate event record");
                        uint target=CanonicalId(items[1]);
                        if(!nodes.ContainsKey(target))throw Invalid("event target does not exist in snapshot");
                        evidence.Events.Add(items[2],new EventProof(target,items[3],items[4],items[5]));
                        lastEvent=items[2];
                    }
                    else throw Invalid("unrecognized saved draft record");
                    if(nextRank<rank)throw Invalid("saved draft record order is not canonical");
                    rank=nextRank;
                }
                if(actualNodes!=scene.Nodes.Count||actualWires!=scene.Wires.Count)
                    throw Invalid("worker-save graph shape disagrees with snapshot");
                return evidence;
            }
        }

        private static bool Token(string text)
        {
            if(String.IsNullOrEmpty(text))return false;
            foreach(char c in text)if(Char.IsWhiteSpace(c)||Char.IsControl(c)||c=='#')return false;
            return true;
        }
    }

    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private static void BoundedUtf8(string value,int max)
    {
        if(String.IsNullOrEmpty(value)||value.Length>max)throw Invalid("missing or oversized text");
        try
        {
            if(Utf8.GetByteCount(value)>max)throw Invalid("UTF-8 byte bound exceeded");
        }
        catch(EncoderFallbackException){throw Invalid("malformed Unicode");}
    }
    private static bool Digit(char ch){return ch>='0'&&ch<='9';}
    private static uint CanonicalId(string text)
    {
        uint value;
        if(String.IsNullOrEmpty(text)||text.Length>10||text[0]=='0')throw Invalid("noncanonical stable ID");
        foreach(char ch in text)if(!Digit(ch))throw Invalid("noncanonical stable ID");
        if(!UInt32.TryParse(text,NumberStyles.None,Inv,out value))throw Invalid("stable ID overflow");
        return value;
    }

    // Canonical small receipt only, in Rust wire field order. This rejects
    // extra/repeated fields, escapes, alternate numbers and trailing data.
    private sealed class ReceiptWire
    {
        private readonly string text;
        private int position;
        internal ReceiptWire(string text){this.text=text;}
        internal void Need(string literal)
        {
            if(literal.Length>text.Length-position||
                String.CompareOrdinal(text,position,literal,0,literal.Length)!=0)
                throw Invalid("unexpected receipt schema or shape");
            position+=literal.Length;
        }
        internal uint Id()
        {
            int start=position;
            while(position<text.Length&&Digit(text[position]))
            {
                if(position-start==10)throw Invalid("stable ID overflow");
                position++;
            }
            return CanonicalId(text.Substring(start,position-start));
        }
        internal string Name()
        {
            Need("\"");
            int start=position;
            while(position<text.Length&&text[position]!='"')
            {
                if(position-start==48)throw Invalid("event name exceeds limit");
                position++;
            }
            string name=text.Substring(start,position-start);
            Need("\"");
            if(!Identifier(name))throw Invalid("invalid event name");
            return name;
        }
        internal void Finish(){if(position!=text.Length)throw Invalid("trailing data in receipt");}
    }
}

internal sealed class CanvasDuplicateId
{
    internal readonly uint Source,Copy;
    internal CanvasDuplicateId(uint source,uint copy){Source=source;Copy=copy;}
}

internal sealed class CanvasDuplicateEvent
{
    internal readonly string Source,Copy;
    internal CanvasDuplicateEvent(string source,string copy){Source=source;Copy=copy;}
}

internal sealed class CanvasDuplicateReceipt
{
    private readonly CanvasDuplicatePlan plan;
    private readonly object authority;
    internal readonly ulong ReplyId;
    internal readonly ReadOnlyCollection<CanvasDuplicateId> Nodes,Connections;
    internal readonly ReadOnlyCollection<CanvasDuplicateEvent> Events;
    internal readonly ReadOnlyCollection<uint> OmittedIncoming,OmittedOutgoing;
    internal CanvasDuplicateReceipt(CanvasDuplicatePlan plan,object authority,ulong replyId,
        ReadOnlyCollection<CanvasDuplicateId> nodes,ReadOnlyCollection<CanvasDuplicateId> connections,
        ReadOnlyCollection<CanvasDuplicateEvent> events,ReadOnlyCollection<uint> incoming,ReadOnlyCollection<uint> outgoing)
    {
        this.plan=plan;this.authority=authority;ReplyId=replyId;Nodes=nodes;Connections=connections;Events=events;
        OmittedIncoming=incoming;OmittedOutgoing=outgoing;
    }
    internal bool BelongsTo(CanvasDuplicatePlan owner,object stamp)
    {return Object.ReferenceEquals(plan,owner)&&Object.ReferenceEquals(authority,stamp);}
}

