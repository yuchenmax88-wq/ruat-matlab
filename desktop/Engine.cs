using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

internal sealed class DriverResult
{
    public readonly int Code;
    public readonly string Text;
    public DriverResult(int code, string text) { Code = code; Text = text; }
}

internal sealed class Engine
{
    private readonly string exe;
    internal const int MaxSource = 8 * 1024 * 1024;
    internal readonly UTF8Encoding Utf8 = new UTF8Encoding(false, true);

    public Engine()
    {
        exe = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "ruat.exe");
        if (!File.Exists(exe))
            throw new FileNotFoundException("Missing companion ruat.exe. Build and keep both executables together.", exe);
    }

    // Windows command-line quoting, including a directory ending in a slash.
    private static string Argument(string value)
    {
        StringBuilder b = new StringBuilder();
        b.Append('"');
        int slashes = 0;
        foreach (char c in value)
        {
            if (c == '\\') { slashes++; continue; }
            if (c == '"') b.Append('\\', slashes * 2 + 1);
            else b.Append('\\', slashes);
            slashes = 0;
            b.Append(c);
        }
        b.Append('\\', slashes * 2).Append('"');
        return b.ToString();
    }

    private static void TryStop(Process proc)
    {
        try { if(!proc.HasExited)proc.Kill(); }
        catch(InvalidOperationException) {}
        catch(System.ComponentModel.Win32Exception) {}
    }

    public Task<DriverResult> Request(string[] args, string input, CancellationToken cancellation=default(CancellationToken))
    {
        return Task.Run(() =>
        {
            cancellation.ThrowIfCancellationRequested();
            var start = new ProcessStartInfo(exe);
            start.UseShellExecute = false;
            start.CreateNoWindow = true;
            start.RedirectStandardOutput = true;
            start.RedirectStandardError = true;
            start.RedirectStandardInput = input != null;
            start.StandardOutputEncoding = Utf8;
            start.StandardErrorEncoding = Utf8;
            start.Arguments = "workbench " + String.Join(" ", args.Select(Argument));
            using (var proc = Process.Start(start))
            using (cancellation.Register(() => TryStop(proc)))
            {
                var output = proc.StandardOutput.ReadToEndAsync();
                var error = proc.StandardError.ReadToEndAsync();
                var write = Task.Run(() =>
                {
                    if (input == null) return;
                    var pipe = proc.StandardInput.BaseStream;
                    try
                    {
                        byte[] bytes = Utf8.GetBytes(input);
                        if (bytes.Length > 104 * 1024 * 1024 + 16) throw new InvalidDataException("Desktop request exceeds its byte limit.");
                        pipe.Write(bytes, 0, bytes.Length);
                        pipe.Flush();
                    }
                    finally { pipe.Close(); }
                });
                if (!proc.WaitForExit(45000))
                {
                    TryStop(proc);
                    cancellation.ThrowIfCancellationRequested();
                    throw new TimeoutException("The offline Rust process exceeded 45 seconds.");
                }
                try { Task.WaitAll(output, error, write); }
                catch(AggregateException) { cancellation.ThrowIfCancellationRequested(); throw; }
                cancellation.ThrowIfCancellationRequested();
                return new DriverResult(proc.ExitCode, output.Result.Length == 0 ? error.Result : output.Result);
            }
        },cancellation);
    }
}
