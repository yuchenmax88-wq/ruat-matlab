using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;

// Native-only wire reader. The caller binds a document + revision +
// worker generation + run generation. This module owns no worker, UI,
// cursor, model or destination file and retains no pages between calls.
internal enum CanvasWavePhase { Live, Result }
internal enum CanvasWaveStatus { Paused, Running, Finished, Failed }

internal struct CanvasWaveOwner
{
    internal readonly object Document;
    internal readonly long Revision,WorkerGeneration,RunEpoch;
    internal CanvasWaveOwner(object document,long revision,long workerGeneration,long runEpoch)
    {
        if(document==null)throw new ArgumentNullException("document");
        if(revision<0||workerGeneration<0||runEpoch<0)throw new ArgumentOutOfRangeException("generation");
        Document=document;Revision=revision;WorkerGeneration=workerGeneration;RunEpoch=runEpoch;
    }
    internal bool Matches(CanvasWaveOwner other)
    {
        return Document!=null&&Object.ReferenceEquals(Document,other.Document)&&Revision==other.Revision&&
            WorkerGeneration==other.WorkerGeneration&&RunEpoch==other.RunEpoch;
    }
}

internal sealed class CanvasWaveChannel
{
    internal readonly string Name,Unit;
    internal CanvasWaveChannel(string name,string unit)
    {
        if(!CanvasWaveReader.ValidName(name)||!CanvasWaveReader.ValidUnit(unit))
            throw CanvasWaveReader.Invalid("invalid channel name or unit");
        Name=name;Unit=unit;
    }
    internal bool Matches(CanvasWaveChannel other)
    {return other!=null&&Name==other.Name&&Unit==other.Unit;}
}

internal sealed class CanvasWaveRequest
{
    internal readonly CanvasWaveOwner Owner;
    internal readonly CanvasWavePhase Phase;
    internal readonly CanvasWaveChannel Scope;
    internal readonly ReadOnlyCollection<CanvasWaveChannel> Headers;
    internal readonly int Start,Limit,CommittedFloor;
    internal readonly int? SealedTotal;
    internal readonly double? PreviousTime;

    // Supply the scope from the same confirmed graph, not a just-received
    // asynchronous page. Pin all ordered headers after the first page/splice;
    // a result page always uses the terminal acknowledgement's headers.
    internal CanvasWaveRequest(CanvasWaveOwner owner,CanvasWavePhase phase,CanvasWaveChannel scope,
        int start,int limit,int committedFloor,IList<CanvasWaveChannel> headers=null,
        int? sealedTotal=null,double? previousTime=null)
    {
        if(!owner.Matches(owner))throw new ArgumentException("A current canvas owner is required.","owner");
        if(phase!=CanvasWavePhase.Live&&phase!=CanvasWavePhase.Result)throw new ArgumentOutOfRangeException("phase");
        if(scope==null)throw new ArgumentNullException("scope");
        if(start<0||start>CanvasWaveReader.MaxSamples||limit<1||limit>CanvasWaveReader.MaxRows||
            committedFloor<0||committedFloor>CanvasWaveReader.MaxSamples)
            throw new ArgumentOutOfRangeException("start");
        if(sealedTotal.HasValue!= (phase==CanvasWavePhase.Result)||
            sealedTotal.HasValue&&(sealedTotal.Value<1||sealedTotal.Value>CanvasWaveReader.MaxSamples||
                start>sealedTotal.Value||committedFloor>sealedTotal.Value||headers==null))
            throw new ArgumentException("A result page requires its confirmed row count and headers.","sealedTotal");
        if(previousTime.HasValue&&(start==0||Double.IsNaN(previousTime.Value)||Double.IsInfinity(previousTime.Value)||
            previousTime.Value<0))
            throw new ArgumentException("Invalid preceding committed time.","previousTime");
        if(headers!=null&&phase==CanvasWavePhase.Result&&start>0&&!previousTime.HasValue)
            throw new ArgumentException("A continued result page requires the preceding committed time.","previousTime");
        Owner=owner;Phase=phase;Scope=scope;
        Headers=headers==null?null:CanvasWaveReader.SnapshotHeaders(headers,scope);
        Start=start;Limit=limit;CommittedFloor=committedFloor;SealedTotal=sealedTotal;PreviousTime=previousTime;
    }

    internal string Command
    {
        get
        {
            var culture=CultureInfo.InvariantCulture;
            return "native-wave-page\0"+Start.ToString(culture)+"\0"+Limit.ToString(culture);
        }
    }
}

internal sealed class CanvasWavePage
{
    internal readonly CanvasWaveOwner Owner;
    internal readonly CanvasWavePhase Phase;
    internal readonly CanvasWaveStatus Status;
    internal readonly int Committed,Start,Next,ScopeColumn;
    internal readonly ReadOnlyCollection<CanvasWaveChannel> Channels;
    private readonly string[] text;
    private readonly ulong[] rawBits;

    internal CanvasWavePage(CanvasWaveRequest request,CanvasWaveStatus status,int committed,int next,
        ReadOnlyCollection<CanvasWaveChannel> channels,int scopeColumn,string[] text,ulong[] rawBits)
    {
        Owner=request.Owner;Phase=request.Phase;Status=status;Committed=committed;Start=request.Start;
        Next=next;Channels=channels;ScopeColumn=scopeColumn;this.text=text;this.rawBits=rawBits;
    }
    internal int RowCount {get{return Next-Start;}}
    internal int ColumnCount {get{return 1+Channels.Count;}}
    private int Slot(int row,int column)
    {
        if(row<0||row>=RowCount||column<0||column>=ColumnCount)throw new ArgumentOutOfRangeException();
        return row*ColumnCount+column;
    }
    // Column zero is time. Preserve this exact string for CSV; do not print
    // the Double again, particularly signed zero on the Windows CLR.
    internal string Text(int row,int column){return text[Slot(row,column)];}
    internal ulong Bits(int row,int column){return rawBits[Slot(row,column)];}
    internal double Value(int row,int column)
    {return BitConverter.Int64BitsToDouble(unchecked((long)Bits(row,column)));}
}

internal sealed class CanvasWaveSeal
{
    internal readonly CanvasWaveOwner Owner;
    internal readonly int Committed,Accepted,Rejected,EventCount;
    internal readonly string Solver;
    internal readonly ReadOnlyCollection<CanvasWaveChannel> Channels;
    internal CanvasWaveSeal(CanvasWaveOwner owner,int committed,string solver,int accepted,int rejected,
        int eventCount,ReadOnlyCollection<CanvasWaveChannel> channels)
    {
        Owner=owner;Committed=committed;Solver=solver;Accepted=accepted;Rejected=rejected;
        EventCount=eventCount;Channels=channels;
    }
}

internal static class CanvasWaveReader
{
    internal const int MaxRows=512,MaxSamples=100001,MaxChannels=12,MaxPageBytes=384*1024;
    private const int MaxMetaBytes=12*1024;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private static readonly CultureInfo Invariant=CultureInfo.InvariantCulture;
    private static readonly string[] Solvers={"euler","rk2","rk4","rk45","backward","bdf2","discrete"};

    internal static InvalidDataException Invalid(string detail)
    {return new InvalidDataException("Invalid canvas waveform reply: "+detail+".");}

    internal static bool ValidName(string name)
    {
        if(String.IsNullOrEmpty(name)||name.Length>48||!Alpha(name[0]))return false;
        foreach(char c in name)if(!Alpha(c)&&(c<'0'||c>'9')&&c!='_')return false;
        return true;
    }
    private static bool Alpha(char c){return c>='a'&&c<='z'||c>='A'&&c<='Z';}
    internal static bool ValidUnit(string unit)
    {
        if(String.IsNullOrEmpty(unit)||unit.Length>96)return false;
        foreach(char c in unit)
            if(Char.IsControl(c)||Char.IsWhiteSpace(c)||c==','||c=='"'||c=='\\'||c=='#')return false;
        try{return Utf8.GetByteCount(unit)<=96;}
        catch(EncoderFallbackException){return false;}
    }

    internal static ReadOnlyCollection<CanvasWaveChannel> SnapshotHeaders(
        IList<CanvasWaveChannel> headers,CanvasWaveChannel scope)
    {
        if(headers==null||headers.Count<1||headers.Count>MaxChannels)throw Invalid("invalid channel count");
        var copy=new List<CanvasWaveChannel>(headers.Count);
        var names=new HashSet<string>(StringComparer.Ordinal);
        bool found=false;
        foreach(var channel in headers)
        {
            if(channel==null||!names.Add(channel.Name))throw Invalid("duplicate or missing channel metadata");
            copy.Add(channel);
            found|=channel.Matches(scope);
        }
        if(!found)throw Invalid("confirmed scope is absent or changed");
        return copy.AsReadOnly();
    }

    // A stale reply produces no page/state change. The caller must also
    // check its current owner at actual publication/paint time.
    internal static CanvasWavePage ReadPage(CanvasWorkerReply reply,CanvasWaveRequest request,CanvasWaveOwner current,
        CancellationToken cancellation=default(CancellationToken))
    {
        if(request==null)throw new ArgumentNullException("request");
        if(!request.Owner.Matches(current))return null;
        cancellation.ThrowIfCancellationRequested();
        var scan=Open(reply,MaxPageBytes);
        scan.Need("{\"schema\":1,\"phase\":");
        if(scan.Word(6)!=(request.Phase==CanvasWavePhase.Live?"live":"result"))
            throw Invalid("wrong waveform phase");
        scan.Need(",\"status\":");
        CanvasWaveStatus status=ParseStatus(scan.Word(8));
        if(request.Phase==CanvasWavePhase.Result&&status!=CanvasWaveStatus.Finished)
            throw Invalid("unsealed or nonterminal result");
        scan.Need(",\"committed\":");
        int total=scan.Number(MaxSamples);
        if(total<request.CommittedFloor||total<request.Start||
            request.SealedTotal.HasValue&&total!=request.SealedTotal.Value||
            status==CanvasWaveStatus.Finished&&total==0)
            throw Invalid("inconsistent committed row count");
        scan.Need(",\"start\":");
        if(scan.Number(MaxSamples)!=request.Start)throw Invalid("unexpected page offset");
        scan.Need(",\"next\":");
        int next=scan.Number(MaxSamples);
        if(next!=request.Start+Math.Min(request.Limit,total-request.Start))throw Invalid("unexpected page end");
        scan.Need(",\"channels\":");
        int scopeColumn;
        var channels=ReadHeaders(scan,request.Scope,request.Headers,out scopeColumn);
        int rows=next-request.Start,columns=channels.Count+1;
        var texts=new string[rows*columns];
        var bits=new ulong[texts.Length];
        scan.Need(",\"rows\":");
        ReadRows(scan,rows,columns,(i,s)=>texts[i]=s.Word(25),cancellation);
        scan.Need(",\"bits\":");
        ReadRows(scan,rows,columns,(i,s)=>bits[i]=s.Hex(),cancellation);
        scan.Need("}");
        scan.Finish();

        var canonical=new Dictionary<ulong,string>();
        var digits=new uint[88];
        double? time=request.PreviousTime;
        for(int i=0;i<bits.Length;i++)
        {
            if(i%columns==0)cancellation.ThrowIfCancellationRequested();
            ulong raw=bits[i];
            string expected;
            if(!canonical.TryGetValue(raw,out expected))
            {
                expected=ExactScientific(raw,digits);
                canonical.Add(raw,expected);
            }
            if(!String.Equals(texts[i],expected,StringComparison.Ordinal))throw Invalid("numeric text and exact bits disagree");
            if(i%columns==0)
            {
                double nextTime=BitConverter.Int64BitsToDouble(unchecked((long)raw));
                if(nextTime<0||time.HasValue&&nextTime<=time.Value)throw Invalid("committed times are not increasing");
                time=nextTime;
            }
        }
        return new CanvasWavePage(request,status,total,next,channels,scopeColumn,texts,bits);
    }


    internal static CanvasWaveSeal ReadSeal(CanvasWorkerReply reply,CanvasWaveOwner expected,CanvasWaveOwner current,
        CanvasWaveChannel scope,ReadOnlyCollection<CanvasWaveChannel> headers=null,int? expectedCommitted=null)
    {
        if(!expected.Matches(current))return null;
        if(scope==null)throw new ArgumentNullException("scope");
        var scan=Open(reply,MaxMetaBytes);
        scan.Need("{\"schema\":1,\"status\":\"finished\",\"committed\":");
        int committed=scan.Number(MaxSamples);
        if(committed==0||expectedCommitted.HasValue&&committed!=expectedCommitted.Value)
            throw Invalid("unexpected terminal row count");
        scan.Need(",\"solver\":");
        string solver=scan.Word(16);
        if(Array.IndexOf(Solvers,solver)<0)throw Invalid("unknown solver");
        scan.Need(",\"accepted\":");
        int accepted=scan.Number(Int32.MaxValue);
        scan.Need(",\"rejected\":");
        int rejected=scan.Number(Int32.MaxValue);
        scan.Need(",\"eventCount\":");
        int events=scan.Number(Int32.MaxValue);
        scan.Need(",\"channels\":");
        int selected;
        var channels=ReadHeaders(scan,scope,headers,out selected);
        scan.Need("}");
        scan.Finish();
        return new CanvasWaveSeal(expected,committed,solver,accepted,rejected,events,channels);
    }

    internal static bool ReadStop(CanvasWorkerReply reply,CanvasWaveOwner expected,CanvasWaveOwner current)
    {
        if(!expected.Matches(current))return false;
        var scan=Open(reply,64);
        scan.Need("{\"schema\":1,\"status\":\"stopped\"}");
        scan.Finish();
        return true;
    }

    private static CanvasWaveStatus ParseStatus(string name)
    {
        switch(name)
        {
            case "paused":return CanvasWaveStatus.Paused;
            case "running":return CanvasWaveStatus.Running;
            case "finished":return CanvasWaveStatus.Finished;
            case "failed":return CanvasWaveStatus.Failed;
            default:throw Invalid("unknown run status");
        }
    }

    private static ReadOnlyCollection<CanvasWaveChannel> ReadHeaders(Wire scan,CanvasWaveChannel scope,
        ReadOnlyCollection<CanvasWaveChannel> pinned,out int scopeColumn)
    {
        scan.Need("[");
        var list=new List<CanvasWaveChannel>(MaxChannels);
        if(!scan.Take(']'))
        {
            do
            {
                if(list.Count==MaxChannels)throw Invalid("too many channels");
                scan.Need("{\"name\":");
                string name=scan.Word(48);
                scan.Need(",\"unit\":");
                var channel=new CanvasWaveChannel(name,scan.Word(96));
                if(pinned!=null&&(list.Count>=pinned.Count||!channel.Matches(pinned[list.Count])))
                    throw Invalid("ordered channel headers changed");
                list.Add(channel);
                scan.Need("}");
            }
            while(scan.Take(','));
            scan.Need("]");
        }
        if(pinned!=null&&pinned.Count!=list.Count)throw Invalid("ordered channel headers changed");
        scopeColumn=list.FindIndex(item=>item.Matches(scope))+1;
        return SnapshotHeaders(list,scope);
    }

    private static void ReadRows(Wire scan,int rows,int columns,Action<int,Wire> cell,CancellationToken cancellation)
    {
        scan.Need("[");
        for(int row=0;row<rows;row++)
        {
            cancellation.ThrowIfCancellationRequested();
            if(row>0)scan.Need(",");
            scan.Need("[");
            for(int col=0;col<columns;col++)
            {
                if(col>0)scan.Need(",");
                cell(row*columns+col,scan);
            }
            scan.Need("]");
        }
        scan.Need("]");
    }

    private static Wire Open(CanvasWorkerReply reply,int cap)
    {
        if(reply==null)throw new ArgumentNullException("reply");
        if(!reply.IsOk)
            throw new InvalidOperationException("Canvas waveform command failed: "+reply.RequestError);
        string raw=reply.Json;
        if(String.IsNullOrEmpty(raw)||raw.Length>cap)throw Invalid("payload violates byte limit");
        try{if(Utf8.GetByteCount(raw)>cap)throw Invalid("payload violates byte limit");}
        catch(EncoderFallbackException){throw Invalid("payload is not valid UTF-8");}
        return new Wire(raw);
    }

    // The dedicated schema is canonical, in Rust worker field order.
    // This narrow reader rejects duplicates, unknown properties, escapes,
    // alternate number spellings and extra/deeper objects by construction.
    private sealed class Wire
    {
        private readonly string text;
        private int position;
        internal Wire(string text){this.text=text;}
        internal bool Take(char c)
        {
            if(position==text.Length||text[position]!=c)return false;
            position++;return true;
        }
        internal void Need(string token)
        {
            if(token.Length>text.Length-position||
                String.CompareOrdinal(text,position,token,0,token.Length)!=0)
                throw Invalid("wrong schema, field or array shape");
            position+=token.Length;
        }
        internal string Word(int maximum)
        {
            Need("\"");
            int start=position;
            while(position<text.Length&&text[position]!='"')
            {
                char c=text[position];
                if(c<' '||c=='\\'||position-start>=maximum)throw Invalid("invalid or oversized string token");
                position++;
            }
            string word=text.Substring(start,position-start);
            Need("\"");
            return word;
        }
        internal ulong Hex()
        {
            Need("\"");
            if(text.Length-position<17)throw Invalid("truncated IEEE-754 bits");
            ulong result=0;
            for(int digit=0;digit<16;digit++)
            {
                char ch=text[position++];
                if(ch>='0'&&ch<='9')result=(result<<4)|(uint)(ch-'0');
                else if(ch>='a'&&ch<='f')result=(result<<4)|(uint)(ch-'a'+10);
                else throw Invalid("expected 16 lowercase hexadecimal digits");
            }
            Need("\"");
            return result;
        }
        internal int Number(int max)
        {
            int start=position;
            if(Take('0'))return 0;
            int n=0;
            while(position<text.Length&&text[position]>='0'&&text[position]<='9')
            {
                int d=text[position++]-'0';
                if(n>max/10||n==max/10&&d>max%10)throw Invalid("integer exceeds its bound");
                n=n*10+d;
            }
            if(position==start)throw Invalid("expected a canonical non-negative integer");
            return n;
        }
        internal void Finish()
        {if(position!=text.Length)throw Invalid("trailing data after reply");}
    }

    private const ulong Radix=1000000000UL;
    private static readonly uint[] Power5=
        {1,5,25,125,625,3125,15625,78125,390625,1953125,9765625,48828125,244140625,1220703125};

    // A compact, bounded companion check for Rust's finite .17e exactly.
    // This does not parse a decimal into a Double. Bits provide the value.
    // Evaluate mantissa * 2^exponent as exact decimal limbs; round just
    // once to 18 significant digits, nearest-even with sticky tail.
    private static string ExactScientific(ulong raw,uint[] limbs)
    {
        bool negative=(raw&0x8000000000000000UL)!=0;
        int rawExp=(int)((raw>>52)&0x7ffUL);
        if(rawExp==0x7ff)throw Invalid("nonfinite IEEE-754 bits");
        ulong coefficient=raw&0x000fffffffffffffUL;
        if(rawExp!=0)coefficient|=0x0010000000000000UL;
        if(coefficient==0)return negative?"-0.00000000000000000e0":"0.00000000000000000e0";
        int binaryExponent=rawExp==0?-1074:rawExp-1075;
        int scale=0,length=1;
        limbs[0]=(uint)(coefficient%Radix);
        if(coefficient>=Radix)limbs[length++]=(uint)(coefficient/Radix);
        if(binaryExponent<0)
        {
            scale=-binaryExponent;
            for(int remaining=scale;remaining>0;)
            {
                int chunk=Math.Min(13,remaining);
                Multiply(limbs,ref length,Power5[chunk]);
                remaining-=chunk;
            }
        }
        else
        {
            for(int remaining=binaryExponent;remaining>0;)
            {
                int chunk=Math.Min(30,remaining);
                Multiply(limbs,ref length,1U<<chunk);
                remaining-=chunk;
            }
        }
        string head=limbs[length-1].ToString(Invariant);
        int exponent=head.Length+9*(length-1)-1-scale;
        int limb=length-2;
        while(head.Length<19&&limb>=0)head+=limbs[limb--].ToString("D9",Invariant);
        ulong rounded=0;
        for(int i=0;i<18;i++)rounded=10*rounded+(i<head.Length?(uint)(head[i]-'0'):0U);
        if(head.Length>18)
        {
            char after=head[18];
            bool sticky=false;
            if(after=='5')
            {
                for(int i=19;i<head.Length;i++)sticky|=head[i]!='0';
                for(int i=limb;i>=0&&!sticky;i--)sticky=limbs[i]!=0;
            }
            if(after>'5'||after=='5'&&(sticky||(rounded&1UL)!=0))rounded++;
        }
        if(rounded==1000000000000000000UL){rounded/=10;exponent++;}
        string digits=rounded.ToString(Invariant);
        return (negative?"-":"")+digits[0]+"."+digits.Substring(1)+"e"+exponent.ToString(Invariant);
    }

    private static void Multiply(uint[] limbs,ref int length,uint factor)
    {
        ulong carry=0;
        for(int i=0;i<length;i++)
        {
            ulong n=(ulong)limbs[i]*factor+carry;
            limbs[i]=(uint)(n%Radix);
            carry=n/Radix;
        }
        while(carry!=0)
        {
            if(length>=limbs.Length)throw Invalid("exact finite decimal conversion exceeds its bound");
            limbs[length++]=(uint)(carry%Radix);
            carry/=Radix;
        }
    }
}

