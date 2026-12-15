using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Windows.Forms;

// Explicit, opt-in measurement mode. No project path, general command, pipe
// name or arbitrary output path is accepted. The ordinary launch is unchanged.
internal sealed class WorkbenchStartWire
{
    private const string Magic="ruat-app-start/1";
    private const int LineLimit=96;
    private readonly Stream input,output;
    private readonly string identity;

    internal static bool Nonce(string value)
    {
        if(value==null||value.Length!=32)return false;
        foreach(char c in value)if(!(c>='0'&&c<='9')&&!(c>='a'&&c<='f'))return false;
        return true;
    }

    internal WorkbenchStartWire(Stream input,Stream output,string nonce,int pid)
    {
        if(!Nonce(nonce)||pid<=0||input==null||output==null||input==Stream.Null||output==Stream.Null||
            !input.CanRead||!output.CanWrite)
            throw new InvalidDataException("Bounded redirected standard streams required.");
        this.input=input;this.output=output;
        identity=nonce+" "+pid.ToString(CultureInfo.InvariantCulture);
    }

    internal void Emit(string phase)
    {
        if(phase!="hello"&&phase!="shown"&&phase!="ready"&&phase!="bye"&&phase!="error")
            throw new InvalidDataException("Unexpected startup measurement phase.");
        byte[] body=Encoding.ASCII.GetBytes(Magic+" "+phase+" "+identity+"\n");
        output.Write(body,0,body.Length);output.Flush();
    }

    internal void Accept(string phase)
    {
        if(phase!="ping"&&phase!="close")throw new InvalidDataException("Invalid startup measurement request.");
        var line=new StringBuilder();
        while(true)
        {
            int b=input.ReadByte();
            if(b=='\n')break;
            if(b<32||b>126||line.Length>=LineLimit)
                throw new InvalidDataException("Truncated or malformed startup measurement request.");
            line.Append((char)b);
        }
        if(!String.Equals(line.ToString(),Magic+" "+phase+" "+identity,StringComparison.Ordinal))
            throw new InvalidDataException("Invalid startup measurement challenge.");
    }
}

internal sealed partial class Workbench
{
    private bool startMeasureHidden;

    protected override bool ShowWithoutActivation
    {get{return startMeasureHidden||base.ShowWithoutActivation;}}

    protected override CreateParams CreateParams
    {
        get
        {
            var value=base.CreateParams;
            if(startMeasureHidden)value.ExStyle|=0x08000000; // only this opt-in session
            return value;
        }
    }

    private static string StartMeasureLocalDirectory(string value)
    {
        if(String.IsNullOrEmpty(value)||value.Length>=180||value.IndexOf('/')>=0||value.IndexOf(':',2)>=0||
            value.IndexOfAny(new[]{'\0','\r','\n'})>=0||value.Length<4||
            !(value[0]>='A'&&value[0]<='Z'||value[0]>='a'&&value[0]<='z')||value[1]!=':'||value[2]!='\\')
            throw new InvalidDataException("An explicit short local measurement directory is required.");
        var full=Path.GetFullPath(value);
        if(!String.Equals(full,value,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Noncanonical measurement directory.");
        var drive=new DriveInfo(Path.GetPathRoot(full));
        if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
            throw new InvalidDataException("No network or device path.");
        for(var part=new DirectoryInfo(full);part!=null;part=part.Parent)
        {
            if(!part.Exists||(part.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new InvalidDataException("Use plain existing measurement directories.");
        }
        return full;
    }

    private static void RequireEmptyStartProfile()
    {
        const string prefix="r05m-";
        string root=StartMeasureLocalDirectory(Environment.GetEnvironmentVariable("RUAT_APP_START_ROOT"));
        var dir=new DirectoryInfo(root);
        if(!dir.Name.StartsWith(prefix,StringComparison.Ordinal)||
            !WorkbenchStartWire.Nonce(dir.Name.Substring(prefix.Length))||
            !String.Equals(dir.Parent.FullName,Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\'),StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Measurement root is not a reserved child of local Temp.");
        string slot=Environment.GetEnvironmentVariable("RUAT_APP_START_SLOT");
        if(slot==null||slot.Length<8||slot[0]!='p'||slot[1]<'0'||slot[1]>'9'||slot[2]<'0'||slot[2]>'9'||
            slot.Substring(3)!="-first"&&slot.Substring(3)!="-repeat")
            throw new InvalidDataException("Invalid measurement profile slot.");
        var profile=Path.Combine(root,"profiles",slot);
        NeedEmptyStartDirectory("RUAT_DRAFT_DIR",Path.Combine(profile,"drafts"));
        NeedEmptyStartDirectory("RUAT_LAYOUT_DIR",Path.Combine(profile,"layout"));
        NeedEmptyStartDirectory("RUAT_APPEARANCE_DIR",Path.Combine(profile,"appearance"));
    }

    private static void NeedEmptyStartDirectory(string variable,string expected)
    {
        var path=StartMeasureLocalDirectory(Environment.GetEnvironmentVariable(variable));
        if(!String.Equals(path,expected,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("The profile directory must be the exact reserved measurement path.");
        using(var entries=Directory.EnumerateFileSystemEntries(path).GetEnumerator())
            if(entries.MoveNext())throw new InvalidDataException("Measurement profiles must begin empty.");
    }

    internal static int RunAppStartMeasure(string[] args)
    {
        if(args==null||args.Length!=2||args[0]!="--measure-app-start"||!WorkbenchStartWire.Nonce(args[1]))
            return 2;
        try
        {
            if(!Console.IsInputRedirected||!Console.IsOutputRedirected||!Console.IsErrorRedirected)
                return 2; // Never display a normal window or fall back to actual storage.
            RequireEmptyStartProfile(); // reject all paths before constructing any ordinary Store
            int pid;
            using(var self=Process.GetCurrentProcess())pid=self.Id;
            var wire=new WorkbenchStartWire(Console.OpenStandardInput(),Console.OpenStandardOutput(),args[1],pid);
            wire.Emit("hello");
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            using(var window=new Workbench(new Engine(),DraftStore.ForProcess(false),
                LayoutStore.ForProcess(false,false),AppearanceStore.ForProcess(false,false)))
            {
                // Construct the same real Workbench with normal empty stores.
                // Only the explicitly measured window is not shown or activated.
                window.startMeasureHidden=true;
                window.ShowInTaskbar=false;window.Opacity=0;
                var probe=new StartMeasureSession(window,wire);
                Application.Run(window);
                return probe.ExitCode;
            }
        }
        catch(Exception){return 2;}
    }

    private bool StartMeasureCanRespond()
    {
        return !IsDisposed&&!Disposing&&IsHandleCreated&&Visible&&!busy&&Active==emptyDocument&&
            documents.Count==0&&documentTabs.Enabled&&open.Enabled;
    }

    private sealed class StartMeasureSession
    {
        private readonly Workbench host;
        private readonly WorkbenchStartWire wire;
        private readonly System.Windows.Forms.Timer watchdog=new System.Windows.Forms.Timer {Interval=15000};
        private readonly ManualResetEventSlim acknowledged=new ManualResetEventSlim(false);
        private volatile bool ready;
        private bool complete,failed;
        internal int ExitCode {get;private set;}

        internal StartMeasureSession(Workbench host,WorkbenchStartWire wire)
        {
            ExitCode=2;this.host=host;this.wire=wire;
            watchdog.Tick+=(s,e)=>Fail();
            host.Shown+=Shown;
            host.FormClosed+=Ended;
        }

        private void Shown(object sender,EventArgs args)
        {
            try
            {
                watchdog.Start();
                wire.Emit("shown");
                ThreadPool.QueueUserWorkItem(unused=>ReadParent());
            }
            catch(Exception){Fail();}
        }

        private void Post(Action work)
        {
            // No synchronous cross-thread dispatch and no foreground reader.
            if(!host.IsDisposed&&!host.Disposing)host.BeginInvoke(new MethodInvoker(()=>work()));
        }

        private void ReadParent()
        {
            try
            {
                wire.Accept("ping");
                Post(Respond);
                if(!acknowledged.Wait(6000)||!ready){Post(Fail);return;}
                wire.Accept("close");
                Post(Close);
            }
            catch(Exception)
            {
                try{Post(Fail);}catch(InvalidOperationException){}
            }
        }

        private void Respond()
        {
            try
            {
                if(failed||!host.StartMeasureCanRespond()){Fail();return;}
                // This is an actual UI-thread message-pump callback, not
                // process creation, an IsAlive or a bare HWND observation.
                wire.Emit("ready");
                ready=true;
            }
            catch(Exception){Fail();}
            finally{acknowledged.Set();}
        }

        private void Close()
        {
            if(failed||!ready)return;
            complete=true;
            host.Close(); // only this intentionally blank measurement window
        }

        private void Fail()
        {
            if(failed||host.IsDisposed)return;
            failed=true;
            try{wire.Emit("error");}catch(Exception){}
            host.Close();
        }

        private void Ended(object sender,FormClosedEventArgs args)
        {
            watchdog.Stop();watchdog.Dispose();acknowledged.Set();
            if(complete&&!failed)
            {
                try{wire.Emit("bye");ExitCode=0;}catch(Exception){ExitCode=2;}
            }
            // The reader is a background ThreadPool task; stdout stays small
            // and the child process owns these anonymous standard handles.
        }
    }
}
