// Isolated C#5 ScienceProject transport candidate. No Tab/LegacyFiber/Engine dependency.
// The caller owns explicit consent and the live owner/revision gate. Never log a stage reply.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

internal sealed class ScienceProjectClient
{
    internal const int ArchiveLimit = 16 * 1024 * 1024;
    internal const int PreviewLimit = 8 * 1024 * 1024;
    private const int CaptureLimit = 2 * 1024 * 1024 + 512;
    private const int DiagnosticLimit = 64 * 1024;
    private const int SourceLimit = 8 * 1024 * 1024;
    private const int DeadlineMs = 45000;
    private const int DrainMs = 5000;
    private const string StageHeader = "ruat-science-stage 1";
    private const string ProjectHeader = "ruat-science-project 1";
    private const string ModelFrame = "ruat-source 1\n";
    private const string SaveAck = "{\"schema\":1,\"status\":\"saved\",\"format\":\"ruat-science-project 1\"}";
    private const string LegacyPrefix = "{\"schema\":1,\"operation\":\"science-legacy\",\"status\":\"computed\",";
    private const string ErrorStart = "{\"schema\":1,\"status\":\"error\",\"message\":";
    private static readonly UTF8Encoding Utf = new UTF8Encoding(false, true);
    private readonly string cli;

    // No caller-supplied tool/argv launch path, late binding, or alternate
    // executable search. The installed app/companion pair is chosen by host.
    internal ScienceProjectClient()
    {
        cli = ExplicitFile(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "ruat.exe"), ".exe", false, 0);
    }

    internal sealed class Snapshot
    {
        private readonly byte[] archive;
        private readonly int innerStart, innerLength;
        internal readonly string PreviewJson;
        internal readonly string ArchiveDigest;
        internal readonly string CaptureDigest;

        private Snapshot(byte[] transportOwned, int captureStart, int captureLength,
            int engineeringStart, int engineeringLength, string json)
        {
            archive = transportOwned;
            PreviewJson = json;
            innerStart = engineeringStart;innerLength = engineeringLength;
            using (var sha=SHA256.Create())
            {
                ArchiveDigest=Hex(sha.ComputeHash(archive));
                CaptureDigest=Hex(sha.ComputeHash(archive,captureStart,captureLength));
            }
        }

        internal static Snapshot Parse(Stream input,int initial)
        {
            if(AsciiLine(input,initial)!=StageHeader)throw new InvalidDataException("Unsupported science staging response.");
            int project=Count(AsciiLine(input,input.ReadByte()),"project ",ArchiveLimit,false);
            int preview=Count(AsciiLine(input,input.ReadByte()),"preview ",PreviewLimit,false);
            if(AsciiLine(input,input.ReadByte())!="")throw new InvalidDataException("Missing science staging separator.");
            // Both declared lengths are checked before reading or allocating any body.
            var raw=Exact(input,project);
            var json=Exact(input,preview);
            if(input.ReadByte()!=-1)throw new InvalidDataException("Trailing science staging bytes.");
            int content,cap,old;
            using(var stream=new MemoryStream(raw,false))
            {
                if(AsciiLine(stream,stream.ReadByte())!=ProjectHeader)
                    throw new InvalidDataException("Unsupported science project envelope.");
                cap=Count(AsciiLine(stream,stream.ReadByte()),"science ",CaptureLimit,false);
                old=Count(AsciiLine(stream,stream.ReadByte()),"engineering ",ArchiveLimit,true);
                if(AsciiLine(stream,stream.ReadByte())!="")throw new InvalidDataException("Missing science project separator.");
                content=(int)stream.Position;
                if((long)content+cap+old!=raw.LongLength)
                    throw new InvalidDataException("Mismatched science project segment lengths.");
            }
            if(!Magic(raw,content,cap,"ruat-science-capture 1\n")||
                old!=0&&!Magic(raw,content+cap,old,"ruat-workbench 1\n"))
                throw new InvalidDataException("Unexpected project segment type.");
            // The same Rust CLI checked the immutable payload. Only the view is
            // text-decoded here; the scientific validator lives in ScienceLegacy.
            string view=Decode(json);
            if(!view.StartsWith(LegacyPrefix,StringComparison.Ordinal))
                throw new InvalidDataException("Invalid legacy preview response.");
            return new Snapshot(raw,content,cap,content+cap,old,view);
        }

        internal int ArchiveBytes { get { return archive.Length; } }
        internal int EngineeringBytes { get { return innerLength; } }
        internal bool HasEngineering { get { return innerLength!=0; } }
        // These are transport writes using the owned buffer, not mutable
        // properties exposed to the controller. No paths travel with them.
        internal void SendArchive(Stream output){CopyTo(output,0,archive.Length);}
        internal void SendModel(Stream output)
        {
            if(!HasEngineering)throw new InvalidOperationException("This science project has no embedded model.");
            CopyTo(output,innerStart,innerLength);
        }
        private void CopyTo(Stream output,int start,int length)
        {
            var b=new byte[Math.Min(65536,length)];
            for(int off=0;off<length;)
            {
                int n=Math.Min(length-off,b.Length);
                Buffer.BlockCopy(archive,start+off,b,0,n);
                output.Write(b,0,n);
                off+=n;
            }
        }
    }

    private const string ProcessingPrefix="{\"schema\":1,\"operation\":\"science-project-process\",\"status\":\"computed\",";
    private const int ProcessingLimit=512*1024;
    private const string FrozenPlotPrefix="{\"schema\":1,\"operation\":\"science-data\",\"status\":\"computed\",";
    private const string OriginalSeriesPrefix="{\"schema\":1,\"operation\":\"science-series-process\",\"status\":\"computed\",";
    private enum ReplyKind { Stage, Save, Preview, ModelSource, Processing, FrozenPlot, OriginalSeries }

    internal Task<string> ReadFrozenSeries(string[] args,Action<Stream> send,bool compute,CancellationToken cancel)
    {
        if(send==null||args==null||args.Length==0)throw new ArgumentException("A complete frozen science request is required.");
        var action=args[0];
        if(compute?action!="science-series-process":action!="science-frozen-csv"&&action!="science-frozen-mapped"&&action!="science-xlsx-projection")
            throw new ArgumentException("Only the read-only science pipe may receive frozen samples.");
        return Task.Run(()=>Run(args,send,compute?ReplyKind.OriginalSeries:ReplyKind.FrozenPlot,cancel).Text,cancel);
    }

    internal Task<string> ProcessOriginalRow(Snapshot snapshot,bool smooth,int row,double start,double end,double? gap,int width,
        string nonce,CancellationToken cancel)
    {
        if(snapshot==null||row<4||row>16384||String.IsNullOrEmpty(nonce))
            throw new ArgumentException("A frozen capture, physical row and nonce are required.");
        var ci=System.Globalization.CultureInfo.InvariantCulture;
        var args=new System.Collections.Generic.List<string>{"science-project-process",smooth?"smooth":"fit",
            row.ToString(ci),start.ToString("R",ci),end.ToString("R",ci),gap.HasValue?gap.Value.ToString("R",ci):"none",nonce};
        if(smooth)args.Add(width.ToString(ci));
        return Task.Run(()=>Run(args.ToArray(),snapshot.SendArchive,ReplyKind.Processing,cancel).Text,cancel);
    }
    private sealed class Reply
    {
        internal Snapshot Archive;
        internal string Text;
    }

    internal Task<Snapshot> Stage(string csv,string first,string last,string offset,string unit,
        string gap,string low,string high,string optionalEngineering,bool includeOriginalSelection,CancellationToken cancel)
    {
        if(!includeOriginalSelection)
            throw new InvalidOperationException("Confirm retention of the original three header lines (including A1–A3) and selected source rows.");
        cancel.ThrowIfCancellationRequested();
        var file=ExplicitFile(csv,".csv",false,ArchiveLimit);
        var args=new System.Collections.Generic.List<string>{
            "science-project-stage",file,Option(first),Option(last),Option(offset),Option(unit),"--include-original-selection"
        };
        if(!String.IsNullOrEmpty(gap)){args.Add("--gap");args.Add(Option(gap));}
        if(!String.IsNullOrEmpty(low)||!String.IsNullOrEmpty(high))
        {args.Add("--range");args.Add(Option(low));args.Add(Option(high));}
        // This path is included only on a separate explicit host decision.
        // The whole old archive is retained unredacted, not just the Model.
        if(optionalEngineering!=null)
        {
            args.Add("--engineering");
            args.Add(ExplicitFile(optionalEngineering,".ruaw",false,ArchiveLimit));
        }
        return Task.Run(()=>Run(args.ToArray(),null,ReplyKind.Stage,cancel).Archive,cancel);
    }

    internal Task<Snapshot> Open(string path,CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        var file=ExplicitFile(path,".rusp",false,ArchiveLimit);
        return Task.Run(()=>Run(new[]{"science-project-open",file},null,ReplyKind.Stage,cancel).Archive,cancel);
    }

    internal Task<string> Preview(Snapshot snapshot,CancellationToken cancel)
    {
        if(snapshot==null)throw new ArgumentNullException("snapshot");
        return Task.Run(()=>Run(new[]{"science-project-preview"},snapshot.SendArchive,ReplyKind.Preview,cancel).Text,cancel);
    }

    internal Task<string> InspectModelSource(Snapshot snapshot,bool explicitReadOnly,CancellationToken cancel)
    {
        if(snapshot==null)throw new ArgumentNullException("snapshot");
        if(!explicitReadOnly||!snapshot.HasEngineering)
            throw new InvalidOperationException("Explicitly select a stored engineering model to inspect; this cannot run it.");
        return Task.Run(()=>Run(new[]{"session-source-framed"},snapshot.SendModel,ReplyKind.ModelSource,cancel).Text,cancel);
    }

    internal Task SaveNew(Snapshot snapshot,string destination,bool confirmOriginalSelection,CancellationToken beforeCommit)
    {
        if(snapshot==null)throw new ArgumentNullException("snapshot");
        if(!confirmOriginalSelection)
            throw new InvalidOperationException("Confirm Save As of the frozen original selection and any explicitly attached unredacted archive.");
        beforeCommit.ThrowIfCancellationRequested();
        var file=ExplicitFile(destination,".rusp",true,0);
        return Task.Run(()=>{
            beforeCommit.ThrowIfCancellationRequested();
            // Beyond this point the short child publication may have already
            // committed. No user cancellation is forwarded or called undo.
            Run(new[]{"science-project-save",file,"--confirm-original-selection"},snapshot.SendArchive,
                ReplyKind.Save,CancellationToken.None);
        },beforeCommit);
    }

    private static string Option(string value)
    {
        if(String.IsNullOrWhiteSpace(value)||value.Length>96||value.IndexOf('\0')>=0)
            throw new InvalidDataException("A short explicit capture option is required.");
        return value;
    }

    private static string ExplicitFile(string path,string ext,bool fresh,int max)
    {
        if(String.IsNullOrEmpty(path)||path.Length<4||
            !((path[0]>='A'&&path[0]<='Z')||(path[0]>='a'&&path[0]<='z'))||
            path[1]!=':'||path[2]!='\\'||path.IndexOf(':',2)>=0||
            path.IndexOf('/')>=0||Array.IndexOf(path.Split('\\'),"..")>=0||
            !String.Equals(Path.GetExtension(path),ext,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("An explicit absolute local "+ext+" path is required.");
        var full=Path.GetFullPath(path);
        var drive=new DriveInfo(Path.GetPathRoot(full));
        if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
            throw new InvalidDataException("This command does not read a network or device path.");
        for(var parent=new DirectoryInfo(Path.GetDirectoryName(full));parent!=null;parent=parent.Parent)
            if(!parent.Exists||(parent.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new InvalidDataException("A plain existing parent directory is required.");
        if(fresh)
        {
            if(File.Exists(full)||Directory.Exists(full))throw new IOException("The destination already exists.");
            return full; // the CLI atomically enforces it too, including races
        }
        var file=new FileInfo(full);
        if(!file.Exists||(file.Attributes&(FileAttributes.ReparsePoint|FileAttributes.Directory))!=0||
            max!=0&&file.Length>max)
            throw new InvalidDataException("A regular file under the input byte limit is required.");
        return full;
    }

    private static string Hex(byte[] bytes)
    {return BitConverter.ToString(bytes).Replace("-","").ToLowerInvariant();}

    // Internal test entry: feed an in-memory or segmented stream, no process.
    internal static Snapshot ReadStage(Stream input)
    {return ReadStage(input,input.ReadByte());}

    private static Snapshot ReadStage(Stream input,int initial)
    {
        return Snapshot.Parse(input,initial);
    }

    private static bool Magic(byte[] buffer,int offset,int length,string token)
    {
        if(length<token.Length)return false;
        for(int i=0;i<token.Length;i++)if(buffer[offset+i]!=(byte)token[i])return false;
        return true;
    }

    private static int Count(string text,string key,int limit,bool zero)
    {
        if(!text.StartsWith(key,StringComparison.Ordinal))
            throw new InvalidDataException("Unexpected packet control field.");
        int p=key.Length;
        if(p==text.Length||text.Length-p>8||text[p]=='0'&&text.Length-p>1)
            throw new InvalidDataException("Noncanonical packet byte count.");
        int n=0;
        for(;p<text.Length;p++)
        {
            char c=text[p];
            if(c<'0'||c>'9')throw new InvalidDataException("Nondecimal packet byte count.");
            // Eight digits fit Int32; independent archive/preview caps apply.
            n=n*10+(c-'0');
        }
        if(n>limit||n==0&&!zero)throw new InvalidDataException("Packet byte count exceeds this desktop scope.");
        return n;
    }

    private static string AsciiLine(Stream stream,int first)
    {
        var line=new StringBuilder(32);
        int c=first;
        while(c!='\n')
        {
            if(c<32||c>126||line.Length>=63)throw new InvalidDataException("Invalid ASCII packet control line.");
            line.Append((char)c);
            c=stream.ReadByte();
        }
        return line.ToString();
    }

    private static byte[] Exact(Stream stream,int count)
    {
        var bytes=new byte[count];
        for(int offset=0;offset<count;)
        {
            int n=stream.Read(bytes,offset,count-offset);
            if(n<=0)throw new EndOfStreamException("Truncated science packet.");
            offset+=n;
        }
        return bytes;
    }

    private static string Decode(byte[] bytes)
    {
        try{return Utf.GetString(bytes);}
        catch(DecoderFallbackException e){throw new InvalidDataException("Expected exact UTF-8 from the companion.",e);}
    }

    private static string LimitText(Stream stream,int limit,int first)
    {return LimitText(stream,limit,first<0?null:new[]{(byte)first});}

    private static string LimitText(Stream stream,int limit,byte[] prefix)
    {
        using(var data=new MemoryStream())
        {
            if(prefix!=null)data.Write(prefix,0,prefix.Length);
            var b=new byte[4096];
            while(true)
            {
                int room=limit-(int)data.Length;
                int n=stream.Read(b,0,Math.Min(room+1,b.Length));
                if(n==0)break;
                if(n>room)throw new InvalidDataException("Companion text exceeded byte limit.");
                data.Write(b,0,n);
            }
            return Decode(data.ToArray());
        }
    }

    private static Reply ObserveOutput(Stream input,ReplyKind mode)
    {
        int first=input.ReadByte();
        if(first<0)return new Reply{Text=""};
        if(mode==ReplyKind.Stage&&first=='r')return new Reply{Archive=ReadStage(input,first)};
        // Distinguish stage/save diagnostics without ever text-decoding a
        // whole successful archive+preview staging packet.
        if(mode==ReplyKind.Preview||mode==ReplyKind.Processing||mode==ReplyKind.FrozenPlot||mode==ReplyKind.OriginalSeries)
        {
            string prefix=mode==ReplyKind.Preview?LegacyPrefix:mode==ReplyKind.Processing?ProcessingPrefix:
                mode==ReplyKind.FrozenPlot?FrozenPlotPrefix:OriginalSeriesPrefix;
            var head=new byte[prefix.Length];
            int n=0,next=first;
            while(next>=0&&n<head.Length)
            {
                head[n]=(byte)next;
                bool matches=next==prefix[n++];
                if(!matches||n==head.Length)break;
                next=input.ReadByte();
            }
            bool preview=Magic(head,0,n,prefix);
            if(n!=head.Length)Array.Resize(ref head,n);
            int frameCap=mode==ReplyKind.Preview||mode==ReplyKind.FrozenPlot?PreviewLimit:mode==ReplyKind.Processing?ProcessingLimit:4*1024*1024;
            return new Reply{Text=LimitText(input,preview?frameCap:DiagnosticLimit,head)};
        }
        int cap=mode==ReplyKind.ModelSource&&first=='r'?SourceLimit+ModelFrame.Length:DiagnosticLimit;
        return new Reply{Text=LimitText(input,cap,first)};
    }

    private Reply Run(string[] args,Action<Stream> input,ReplyKind mode,CancellationToken cancel)
    {
        cancel.ThrowIfCancellationRequested();
        var start=new ProcessStartInfo(cli);
        start.UseShellExecute=false;
        start.CreateNoWindow=true;
        start.WindowStyle=ProcessWindowStyle.Hidden;
        start.RedirectStandardOutput=true;
        start.RedirectStandardError=true;
        start.RedirectStandardInput=input!=null;
        start.Arguments="workbench";
        foreach(string arg in args)start.Arguments+=" "+Quote(arg);
        using(var process=Process.Start(start))
        using(cancel.Register(()=>Terminate(process)))
        {
            if(process==null)throw new IOException("The adjacent RUAT companion did not start.");
            var output=Drain(process,()=>ObserveOutput(process.StandardOutput.BaseStream,mode));
            var error=Drain(process,()=>LimitText(process.StandardError.BaseStream,DiagnosticLimit,-1));
            Task<IOException> result=input==null?Task.FromResult<IOException>(null):Task.Run<IOException>(()=>{
                // Follow the existing legacy Engine's raw standard-input
                // stream pattern; don't use WriteLine or re-encode the bytes.
                using(var pipe=process.StandardInput.BaseStream)
                {
                    try{input(pipe);pipe.Flush();return null;}
                    catch(IOException e){return e;} // prioritize the child's exit diagnostic
                }
            });
            try
            {
                if(!process.WaitForExit(DeadlineMs))
                {
                    Terminate(process);
                    throw new TimeoutException(mode==ReplyKind.Save?
                        "Save did not confirm in time. Check the requested destination before retrying.":
                        "The offline science request timed out.");
                }
                if(!Task.WaitAll(new Task[]{output,error,result},DrainMs))
                {
                    Terminate(process);
                    throw new IOException("Companion closed without completing its science stream.");
                }
            }
            catch(AggregateException e)
            {
                Terminate(process);
                cancel.ThrowIfCancellationRequested();
                throw new InvalidDataException("The companion did not return a valid bounded science reply.",e.GetBaseException());
            }
            cancel.ThrowIfCancellationRequested();
            Reply reply=output.Result;
            if(process.ExitCode!=0)
            {
                string reason=SingleLine(reply.Text);
                if(process.ExitCode==2&&reason.StartsWith(ErrorStart,StringComparison.Ordinal)&&
                    reason.EndsWith("}",StringComparison.Ordinal))
                    throw new InvalidDataException(reason);
                throw new IOException(mode==ReplyKind.Save?
                    "Save did not confirm. Check whether the destination now exists before retrying.":
                    "The companion failed without a complete science diagnosis.");
            }
            if(result.Result!=null)
                throw new IOException("The companion did not consume the frozen input.",result.Result);
            switch(mode)
            {
                case ReplyKind.Stage:
                    if(reply.Archive==null)throw new InvalidDataException("Missing science stage packet.");
                    break;
                case ReplyKind.Save:
                    if(SingleLine(reply.Text)!=SaveAck)
                        throw new InvalidDataException("Unexpected save acknowledgement. Check the destination before retrying.");
                    break;
                case ReplyKind.Preview:
                    if(reply.Text==null||!reply.Text.StartsWith(LegacyPrefix,StringComparison.Ordinal))
                        throw new InvalidDataException("Missing legacy science preview.");
                    break;
                case ReplyKind.Processing:
                    if(reply.Text==null||!reply.Text.StartsWith(ProcessingPrefix,StringComparison.Ordinal)||SingleLine(reply.Text).Length==0)
                        throw new InvalidDataException("Missing complete bounded science processing response.");
                    break;
                case ReplyKind.FrozenPlot:
            case ReplyKind.OriginalSeries:
                if(reply.Text==null||!reply.Text.StartsWith(mode==ReplyKind.FrozenPlot?FrozenPlotPrefix:OriginalSeriesPrefix,StringComparison.Ordinal)||SingleLine(reply.Text).Length==0)
                    throw new InvalidDataException("Incomplete frozen scientific series response.");
                break;
            case ReplyKind.ModelSource:
                    if(reply.Text==null||!reply.Text.StartsWith(ModelFrame,StringComparison.Ordinal))
                        throw new InvalidDataException("Invalid read-only model response.");
                    reply.Text=reply.Text.Substring(ModelFrame.Length);
                    break;
            }
            return reply;
        }
    }

    private static string SingleLine(string text)
    {
        if(String.IsNullOrEmpty(text)||!text.EndsWith("\n",StringComparison.Ordinal))return "";
        int length=text.Length-1;
        if(length>0&&text[length-1]=='\r')length--;
        string part=text.Substring(0,length);
        return part.IndexOfAny(new[]{'\r','\n'})<0?part:"";
    }

    private static Task<T> Drain<T>(Process process,Func<T> operation)
    {
        return Task.Run(()=>{
            try{return operation();}
            catch{Terminate(process);throw;}
        });
    }

    private static void Terminate(Process process)
    {
        if(process==null)return;
        try{if(!process.HasExited)process.Kill();}
        catch(InvalidOperationException){}
        catch(Win32Exception){}
    }

    private static string Quote(string value)
    {
        if(value==null||value.IndexOf('\0')>=0)throw new InvalidDataException("Invalid companion argument.");
        var result=new StringBuilder();
        result.Append('"');
        int slashes=0;
        foreach(char c in value)
        {
            if(c=='\\'){slashes++;continue;}
            if(c=='"')result.Append('\\',slashes*2+1);
            else result.Append('\\',slashes);
            slashes=0;
            result.Append(c);
        }
        return result.Append('\\',slashes*2).Append('"').ToString();
    }
}

