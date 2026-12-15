using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

internal sealed class CanvasWorkerReply
{
    internal readonly ulong Id;
    internal readonly string Json,RequestError;
    internal bool IsOk {get{return RequestError==null;}}

    internal CanvasWorkerReply(ulong id,string json,string error)
    {Id=id;Json=json;RequestError=error;}
}

// Assign one worker to each editor/document. There is no process or draft
// shared across documents and no automatic restart or request replay.
internal sealed class CanvasWorker : IDisposable
{
    internal const int RequestLimit=409600,ResponseLimit=8*1024*1024,HeaderLimit=64,DeadlineMs=45000;
    internal const int GraphDocumentLimit=384*1024; // GraphDocument::parse, narrower than a transport frame
    private const string Protocol="ruat-canvas/1",DraftHeader="ruat-graph-document 1\n",HierarchyHeader="ruat-graph-document 2\n";
    private volatile bool typed;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private static readonly HashSet<string> ReadCommands=new HashSet<string>(StringComparer.Ordinal)
    {
        "snapshot","save","native-port-shapes","export","run","sample","seek","csv","h-group-preview","h-group-cancel",
        "live-new","live-status","live-step","live-advance","live-resume","live-pause","live-result","native-wave-page","native-live-seal","native-live-stop"
    };
    private static readonly HashSet<string> EditCommands=new HashSet<string>(StringComparer.Ordinal)
    {
        "load","new","add","move","rename","configure","remove","wire","disconnect","time","solver","undo","redo","native-duplicate"
    };
    private static readonly HashSet<string> HierarchyReads=new HashSet<string>(StringComparer.Ordinal)
    {
        "save","h-view","h-place-options","live-new","live-status","live-step","live-advance","live-resume","live-pause",
        "native-wave-page","native-live-seal","native-live-stop"
    };
    private static readonly HashSet<string> HierarchyEdits=new HashSet<string>(StringComparer.Ordinal)
    {"h-load","h-move","h-undo","h-redo","h-place","h-undo-place","h-redo-place"};
    private static readonly HashSet<string> PromotionCommands=new HashSet<string>(StringComparer.Ordinal){"h-promote"};
    private readonly object stopGate=new object();
    private readonly Process child;
    private readonly Stream input,output,stderr;
    private readonly int deadlineMs;
    private readonly int pid;
    private int occupied,stopped;
    private ulong nextId=1;
    private string confirmedDraft;

    internal CanvasWorker(int timeoutMilliseconds=DeadlineMs,bool hierarchy=false)
    {
        typed=hierarchy;
        if(timeoutMilliseconds<1||timeoutMilliseconds>DeadlineMs)throw new ArgumentOutOfRangeException("timeoutMilliseconds");
        deadlineMs=timeoutMilliseconds;
        string folder=AppDomain.CurrentDomain.BaseDirectory;
        string exe=Path.Combine(folder,"ruat.exe");
        if(!File.Exists(exe)||(File.GetAttributes(exe)&FileAttributes.ReparsePoint)!=0)
            throw new FileNotFoundException("Keep the regular, trusted companion ruat.exe beside the Workbench.",exe);
        var start=new ProcessStartInfo(exe){
            Arguments=typed?"workbench live-canvas --hierarchy":"workbench live-canvas",WorkingDirectory=folder,
            UseShellExecute=false,CreateNoWindow=true,WindowStyle=ProcessWindowStyle.Hidden,
            RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true,
            StandardOutputEncoding=Utf8,StandardErrorEncoding=Utf8
        };
        child=Process.Start(start);
        if(child==null)throw new IOException("The offline canvas worker did not start.");
        try
        {
            pid=child.Id;
            input=child.StandardInput.BaseStream;
            output=child.StandardOutput.BaseStream;
            stderr=child.StandardError.BaseStream;
            Observe(DrainErrors());
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    internal int ProcessId {get{return pid;}}
    internal string ConfirmedDraft {get{return Volatile.Read(ref confirmedDraft);}}
    internal bool IsUsable
    {
        get
        {
            if(Volatile.Read(ref stopped)!=0)return false;
            try{return !child.HasExited;}
            catch(InvalidOperationException){return false;}
            catch(Win32Exception){return false;}
        }
    }

    // This entry point cannot change the edit draft. Execution and its live
    // run state still belong only to this worker and are not draft recovery.
    internal Task<CanvasWorkerReply> RequestAsync(string command,CancellationToken cancellation=default(CancellationToken))
    {
        return Send(Prepare(command,typed?HierarchyReads:ReadCommands),false,cancellation);
    }

    // Hold the same serial slot through the successful edit AND its private
    // save query; a caller cannot accidentally make an unconfirmed edit.
    internal Task<CanvasWorkerReply> ApplyAndConfirmAsync(string command,CancellationToken cancellation=default(CancellationToken))
    {
        return Send(Prepare(command,typed?HierarchyEdits:EditCommands),true,cancellation);
    }

    // Promotion is the only command that can switch a live pipe to v2.
    // A rejected offer does not change the expected private-save format.
    // A mismatched successful reply retires this pipe before any host accepts it.
    internal Task<CanvasWorkerReply> PromoteAndConfirmAsync(string command)
    {
        if(typed)throw new InvalidOperationException("The worker already owns typed hierarchy authority.");
        return Send(Prepare(command,PromotionCommands),true,default(CancellationToken),true);
    }

    private static byte[] Prepare(string command,HashSet<string> allowed)
    {
        if(command==null)throw new ArgumentNullException("command");
        if(command.Length>RequestLimit)throw new InvalidDataException("Canvas command exceeds the 409600 byte frame limit.");
        int split=command.IndexOf('\0');
        string verb=split<0?command:command.Substring(0,Math.Min(split,32));
        if(!allowed.Contains(verb))throw new ArgumentException("Use the canvas operation entry point for this command.","command");
        if(Utf8.GetByteCount(command)>RequestLimit)
            throw new InvalidDataException("Canvas command exceeds the 409600 byte frame limit.");
        return Utf8.GetBytes(command);
    }

    private async Task<CanvasWorkerReply> Send(byte[] command,bool confirm,CancellationToken cancellation,bool promote=false)
    {
        cancellation.ThrowIfCancellationRequested();
        if(Interlocked.CompareExchange(ref occupied,1,0)!=0)
            throw new InvalidOperationException("The canvas worker already has an in-flight request.");
        try
        {
            if(!IsUsable)throw new IOException("The canvas session has ended. No operation was retried.");
            // One deadline for an entire edit+save, not a fresh deadline per frame.
            using(var stopDeadline=CancellationTokenSource.CreateLinkedTokenSource(cancellation))
            {
                var elapsed=Stopwatch.StartNew();
                var deadline=Task.Delay(deadlineMs,stopDeadline.Token);
                var exchange=Task.Run(()=>ExchangeAndMaybeSave(command,confirm,promote));
                try
                {
                    var first=await Task.WhenAny(exchange,deadline).ConfigureAwait(false);
                    cancellation.ThrowIfCancellationRequested();
                    if(first!=exchange||elapsed.ElapsedMilliseconds>=deadlineMs)throw new TimeoutException("The offline canvas worker did not reply before the deadline.");
                    var result=await exchange.ConfigureAwait(false);
                    lock(stopGate)
                    {
                        cancellation.ThrowIfCancellationRequested();
                        if(stopped!=0)throw new ObjectDisposedException("CanvasWorker");
                        if(result.Draft!=null)
                        {
                            if(promote)typed=true;
                            Volatile.Write(ref confirmedDraft,result.Draft);
                        }
                    }
                    return result.Reply;
                }
                finally
                {
                    stopDeadline.Cancel();
                    Observe(exchange);
                }
            }
        }
        catch
        {
            Dispose();
            throw;
        }
        finally{Volatile.Write(ref occupied,0);}
    }

    private sealed class Completed
    {
        internal readonly CanvasWorkerReply Reply;
        internal readonly string Draft;
        internal Completed(CanvasWorkerReply reply,string draft){Reply=reply;Draft=draft;}
    }

    private Completed ExchangeAndMaybeSave(byte[] command,bool confirm,bool promote)
    {
        IDictionary<string,object> ignored;
        var reply=Exchange(command,out ignored);
        if(!confirm||!reply.IsOk)return new Completed(reply,null);
        IDictionary<string,object> payload;
        var saved=Exchange(Encoding.ASCII.GetBytes("save"),out payload);
        object value;
        string draft;
        if(!saved.IsOk||payload.Count!=1||!payload.TryGetValue("text",out value)||(draft=value as string)==null||
            !draft.StartsWith(typed||promote?HierarchyHeader:DraftHeader,StringComparison.Ordinal)||draft.IndexOf('\0')>=0||
            Utf8.GetByteCount(draft)>GraphDocumentLimit)
            throw new InvalidDataException("The edit did not return a bounded graph document; unconfirmed changes were discarded.");
        return new Completed(reply,draft);
    }

    private CanvasWorkerReply Exchange(byte[] bytes,out IDictionary<string,object> payload)
    {
        if(Volatile.Read(ref stopped)!=0)throw new ObjectDisposedException("CanvasWorker");
        ulong id=nextId;
        if(id==0)throw new InvalidDataException("Canvas request id space has been exhausted.");
        nextId=unchecked(id+1);
        var number=CultureInfo.InvariantCulture;
        byte[] head=Encoding.ASCII.GetBytes(Protocol+" "+id.ToString(number)+" "+bytes.Length.ToString(number)+"\n");
        if(head.Length>HeaderLimit)throw new InvalidDataException("Canvas request header exceeds its limit.");
        input.Write(head,0,head.Length);
        input.Write(bytes,0,bytes.Length);
        input.Flush();

        var tokens=ResponseHeader().Split(' ');
        ulong actual,size;
        if(tokens.Length!=4||tokens[0]!=Protocol||!CanonicalNumber(tokens[1],out actual)||actual!=id||
            (tokens[2]!="ok"&&tokens[2]!="error")||!CanonicalNumber(tokens[3],out size)||size==0||size>ResponseLimit)
            throw new InvalidDataException("Wrong canvas reply version, id, status or byte size. Session discarded.");
        var body=new byte[(int)size];
        for(int read=0;read<body.Length;)
        {
            int n=output.Read(body,read,body.Length-read);
            if(n==0)throw new EndOfStreamException("The offline canvas reply ended inside its payload.");
            read+=n;
        }

        string response;
        try{response=Utf8.GetString(body);}
        catch(DecoderFallbackException){throw new InvalidDataException("The offline canvas reply is not strict UTF-8.");}
        payload=ObjectBody(response);
        object error;
        bool hasError=payload.TryGetValue("requestError",out error);
        string message=error as string;
        if(tokens[2]=="error"?(!hasError||payload.Count!=1||String.IsNullOrEmpty(message)):hasError)
            throw new InvalidDataException("The offline canvas reply has inconsistent command status.");
        return new CanvasWorkerReply(id,response,tokens[2]=="error"?message:null);
    }

    private static IDictionary<string,object> ObjectBody(string response)
    {
        if(response.Length<2||response[0]!='{'||response[response.Length-1]!='}')
            throw new InvalidDataException("The offline canvas reply does not contain a Session JSON object.");
        try
        {
            new JsonSyntax(response).Check();
            var parser=new JavaScriptSerializer{MaxJsonLength=ResponseLimit,RecursionLimit=64};
            var body=parser.DeserializeObject(response) as IDictionary<string,object>;
            if(body==null)throw new InvalidDataException("The offline canvas reply is not a Session object.");
            return body;
        }
        catch(ArgumentException){throw new InvalidDataException("Malformed JSON returned by the offline canvas worker.");}
        catch(InvalidOperationException){throw new InvalidDataException("Malformed or oversized Session JSON returned by the offline canvas worker.");}
    }


    // JavaScriptSerializer is used for Framework compatibility, but also
    // accepts JavaScript literals (e.g. unquoted keys). Check wire JSON first.
    private sealed class JsonSyntax
    {
        private readonly string text;
        private int i;
        internal JsonSyntax(string text){this.text=text;}
        internal void Check()
        {
            Value(0);
            Space();
            if(i!=text.Length)Bad();
        }
        private void Space(){while(i<text.Length&&(text[i]==' '||text[i]=='\r'||text[i]=='\n'||text[i]=='\t'))i++;}
        private bool Take(char c){if(i==text.Length||text[i]!=c)return false;i++;return true;}
        private void Need(char c){if(!Take(c))Bad();}
        private static void Bad(){throw new InvalidDataException("Malformed Session JSON returned by the offline canvas worker.");}
        private void Value(int depth)
        {
            if(depth>=64)Bad();
            Space();if(i==text.Length)Bad();
            char c=text[i];
            if(c=='{'||c=='[')
            {
                bool obj=c=='{';char close=obj?'}':']';i++;Space();
                if(Take(close))return;
                do
                {
                    Space();
                    if(obj){Quoted();Space();Need(':');}
                    Value(depth+1);Space();
                    if(Take(close))return;
                }while(Take(','));
                Bad();
            }
            else if(c=='"')Quoted();
            else if(c=='t'||c=='f'||c=='n')
            {
                string token=c=='t'?"true":c=='f'?"false":"null";
                foreach(char k in token)Need(k);
            }
            else
            {
                Take('-');
                if(!Take('0'))Digits();
                if(Take('.'))Digits();
                if(Take('e')||Take('E')){if(!Take('+'))Take('-');Digits();}
            }
        }
        private void Digits()
        {
            int start=i;
            while(i<text.Length&&text[i]>='0'&&text[i]<='9')i++;
            if(i==start)Bad();
        }
        private void Quoted()
        {
            Need('"');
            while(i<text.Length)
            {
                char c=text[i++];
                if(c=='"')return;
                if(c<32)Bad();
                if(c!='\\')continue;
                if(i==text.Length)Bad();
                c=text[i++];
                if(c=='u')
                {
                    for(int n=0;n<4;n++)
                    {
                        if(i==text.Length)Bad();
                        char h=text[i++];
                        if(!(h>='0'&&h<='9'||h>='a'&&h<='f'||h>='A'&&h<='F'))Bad();
                    }
                }
                else if("\"\\/bfnrt".IndexOf(c)<0)Bad();
            }
            Bad();
        }
    }
    private static bool CanonicalNumber(string token,out ulong result)
    {
        result=0;
        if(token.Length==0||token.Length>20||(token.Length>1&&token[0]=='0'))return false;
        for(int i=0;i<token.Length;i++)if(token[i]<'0'||token[i]>'9')return false;
        return UInt64.TryParse(token,NumberStyles.None,CultureInfo.InvariantCulture,out result);
    }

    private string ResponseHeader()
    {
        var head=new byte[HeaderLimit];
        for(int read=0;read<head.Length;read++)
        {
            int b=output.ReadByte();
            if(b<0)throw new EndOfStreamException("The offline canvas reply ended before a complete header.");
            if(b==10)return Encoding.ASCII.GetString(head,0,read);
            if(b<32||b>126)throw new InvalidDataException("Expected a printable ASCII canvas header terminated by LF.");
            head[read]=(byte)b;
        }
        throw new InvalidDataException("The offline canvas reply header exceeds 64 bytes.");
    }

    private async Task DrainErrors()
    {
        // stderr is deliberately never accumulated or parsed as a reply.
        byte[] discard=new byte[4096];
        try{while(await stderr.ReadAsync(discard,0,discard.Length).ConfigureAwait(false)!=0){}}
        catch(IOException){}
        catch(ObjectDisposedException){}
    }

    private static void Observe(Task task)
    {
        task.ContinueWith(t=>GC.KeepAlive(t.Exception),CancellationToken.None,
            TaskContinuationOptions.ExecuteSynchronously|TaskContinuationOptions.OnlyOnFaulted,TaskScheduler.Default);
    }

    private static void Close(Stream stream)
    {
        if(stream==null)return;
        try{stream.Dispose();}catch(IOException){}
    }

    public void Dispose()
    {
        lock(stopGate)
        {
            if(stopped!=0)return;
            Volatile.Write(ref stopped,1);
            // Workbench launches one direct Rust child, so stopping the child
            // closes the peer of any blocked pipe read or write first.
            try{if(!child.HasExited)child.Kill();}
            catch(InvalidOperationException){}
            catch(Win32Exception){}
            Close(input);
            Close(output);
            Close(stderr);
            try{child.WaitForExit(2500);}
            catch(InvalidOperationException){}
            catch(Win32Exception){}
            child.Dispose();
        }
    }
}

