using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading.Tasks;

// One private child process and one in-flight pipe exchange. No shell, files,
// project paths, clipboard, or detached process are involved.
internal sealed class DebugGraphWorker : IDisposable
{
    internal const int SourceLimit=256*1024;
    private readonly Process child;
    private readonly Stream input;
    private readonly StreamReader output;
    private readonly UTF8Encoding utf8=new UTF8Encoding(false,true);
    private bool disposed;

    internal DebugGraphWorker()
    {
        var start=new ProcessStartInfo(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"ruat.exe")){
            Arguments="workbench live-graph",UseShellExecute=false,CreateNoWindow=true,
            RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true,
            StandardOutputEncoding=utf8,StandardErrorEncoding=utf8
        };
        child=Process.Start(start);
        input=child.StandardInput.BaseStream;
        output=child.StandardOutput;
        child.ErrorDataReceived+=(s,e)=>{}; // drain; stdout is the only wire protocol
        child.BeginErrorReadLine();
    }

    internal int ProcessId {get{return child.Id;}}

    internal Task<string> Load(string source)
    {
        int size=utf8.GetByteCount(source);
        if(size==0||size>SourceLimit)throw new InvalidDataException("Debug source must fit the 256 KiB graph limit.");
        return BoundedExchange(utf8.GetBytes(size.ToString(CultureInfo.InvariantCulture)+"\n"+source));
    }

    internal Task<string> Send(string command)
    {
        return BoundedExchange(utf8.GetBytes(command+"\n"));
    }

    private async Task<string> BoundedExchange(byte[] frame)
    {
        var exchange=Exchange(frame);
        using (var deadline=new System.Threading.CancellationTokenSource())
        {
            var timeout=Task.Delay(45000,deadline.Token);
            if(await Task.WhenAny(exchange,timeout)!=exchange)
            {
                Stop();
                GC.KeepAlive(exchange.ContinueWith(t=>GC.KeepAlive(t.Exception),TaskContinuationOptions.OnlyOnFaulted));
                throw new TimeoutException("A debug worker reply exceeded 45 seconds. Run discarded.");
            }
            deadline.Cancel();
            return await exchange;
        }
    }

    private async Task<string> Exchange(byte[] request)
    {
        await input.WriteAsync(request,0,request.Length);
        await input.FlushAsync();
        var response=await output.ReadLineAsync();
        if(response==null)throw new EndOfStreamException("The offline debug worker ended before replying.");
        if(response.Length>32768)throw new InvalidDataException("Debug worker reply exceeds its protocol limit.");
        return response;
    }

    private void Stop()
    {
        try {if(!child.HasExited)child.Kill();}
        catch(InvalidOperationException) {}
        catch(System.ComponentModel.Win32Exception) {}
    }

    public void Dispose()
    {
        if(disposed)return;
        disposed=true;
        Stop();
        try {input.Dispose();} catch(IOException) {}
        try {output.Dispose();} catch(IOException) {}
        child.Dispose();
    }
}

