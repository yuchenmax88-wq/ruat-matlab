using System;
using System.Globalization;
using System.IO;
using System.Text;

internal sealed class LayoutPreference
{
    internal const int LeftMin=150, LeftMax=720, TopMin=200, TopMax=800;
    internal static readonly LayoutPreference Default=new LayoutPreference(true,true,230,520);
    internal readonly bool Tree, Results;
    internal readonly int Left, Top;
    internal LayoutPreference(bool tree,bool results,int left,int top)
    {
        Tree=tree;Results=results;Left=left;Top=top;
    }

    internal string Encode()
    {
        return "ruat-layout 1\n"+"tree "+(Tree?"1":"0")+"\nresults "+(Results?"1":"0")+
            "\nleft "+Left.ToString(CultureInfo.InvariantCulture)+"\ntop "+Top.ToString(CultureInfo.InvariantCulture)+"\nend\n";
    }

    private static bool Choice(string field,string key,out bool show)
    {
        show=field==key+" 1";
        return show||field==key+" 0";
    }
    private static bool Ratio(string field,string key,int min,int max,out int n)
    {
        n=0;
        if(!field.StartsWith(key+" ",StringComparison.Ordinal))return false;
        string v=field.Substring(key.Length+1);
        return Int32.TryParse(v,NumberStyles.None,CultureInfo.InvariantCulture,out n)&&
            n>=min&&n<=max&&v==n.ToString(CultureInfo.InvariantCulture);
    }
    internal static LayoutPreference Decode(string text)
    {
        var lines=text.Replace("\r\n","\n").Split('\n');
        bool tree,results;int left,top;
        if(lines.Length!=7||lines[0]!="ruat-layout 1"||lines[5]!="end"||lines[6]!=""||
            !Choice(lines[1],"tree",out tree)||!Choice(lines[2],"results",out results)||
            !Ratio(lines[3],"left",LeftMin,LeftMax,out left)||!Ratio(lines[4],"top",TopMin,TopMax,out top))
            throw new InvalidDataException("Invalid, unsupported, or incomplete layout preferences.");
        return new LayoutPreference(tree,results,left,top);
    }
}

internal sealed class LayoutStore
{
    internal const string FileName="layout.v1";
    private const int ByteLimit=256;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private readonly string root,disabledReason;

    private LayoutStore(string root,string note){this.root=root;disabledReason=note;}
    internal bool Enabled {get{return root!=null;}}
    internal string Location {get{return root==null?null:Path.Combine(root,FileName);}}

    internal static LayoutStore ForProcess(bool hidden,bool layoutTest)
    {
        if(hidden&&!layoutTest)return new LayoutStore(null,null);
        string chosen=Environment.GetEnvironmentVariable("RUAT_LAYOUT_DIR");
        try
        {
            if(string.IsNullOrWhiteSpace(chosen))
            {
                if(hidden)return new LayoutStore(null,"Layout test requires its own RUAT_LAYOUT_DIR.");
                var app=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
                if(string.IsNullOrEmpty(app))return new LayoutStore(null,"No local preferences directory.");
                chosen=Path.Combine(app,"RUAT","Workbench","Layout");
            }
            if(chosen.Length<3||!Char.IsLetter(chosen[0])||chosen[1]!=':'||
                (chosen[2]!='\\'&&chosen[2]!='/'))
                return new LayoutStore(null,"Choose an absolute local layout directory.");
            chosen=Path.GetFullPath(chosen);
            if(new DriveInfo(Path.GetPathRoot(chosen)).DriveType==DriveType.Network)
                return new LayoutStore(null,"Layout preferences require a local drive.");
            return new LayoutStore(chosen,null);
        }
        catch(Exception ex)
        {
            if(!(ex is IOException||ex is InvalidDataException||ex is ArgumentException||ex is UnauthorizedAccessException||
            ex is NotSupportedException||ex is System.Security.SecurityException))throw;
            return new LayoutStore(null,"Layout directory unavailable: "+ex.Message);
        }
    }

    private static void RequireDirectPath(string path)
    {
        if((Directory.Exists(path)||File.Exists(path))&&(File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)
            throw new IOException("Redirected layout storage is not supported.");
    }

    internal LayoutPreference Load(out string note)
    {
        note=disabledReason;
        if(!Enabled||!Directory.Exists(root))return LayoutPreference.Default;
        const int attempts=8;
        for(int attempt=0;attempt<attempts;attempt++)
        {
            try
            {
                RequireDirectPath(root);RequireDirectPath(Location);
                // Open directly. File.Exists may report false during a
                // concurrent Windows replacement and is not an absence test.
                using(var stream=new FileStream(Location,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete))
                {
                    byte[] bytes=new byte[ByteLimit+1];int size=0;
                    while(size<bytes.Length)
                    {
                        int n=stream.Read(bytes,size,bytes.Length-size);
                        if(n==0)break;
                        size+=n;
                    }
                    if(size>ByteLimit)throw new InvalidDataException("Layout file exceeds 256 bytes.");
                    return LayoutPreference.Decode(Utf8.GetString(bytes,0,size));
                }
            }
            catch(Exception ex)
            {
                if(!(ex is IOException||ex is InvalidDataException||ex is ArgumentException||
                    ex is UnauthorizedAccessException||ex is System.Security.SecurityException))throw;
                int windowsCode=ex.HResult&0xffff;
                bool absent=ex is FileNotFoundException||ex is DirectoryNotFoundException;
                bool transient=absent||windowsCode==5||windowsCode==32||windowsCode==33||windowsCode==303;
                if(transient&&attempt+1<attempts)
                {
                    System.Threading.Thread.Sleep(12);
                    continue;
                }
                if(!absent)note="Defaults used; existing layout was not changed. "+ex.Message;
                return LayoutPreference.Default;
            }
        }
        return LayoutPreference.Default;
    }

    internal string Save(LayoutPreference state)
    {
        if(!Enabled)return disabledReason??"Layout persistence is disabled for this session.";
        string stage=null;
        bool ownsStage=false;
        try
        {
            byte[] bytes=Utf8.GetBytes(state.Encode());
            LayoutPreference.Decode(state.Encode());
            RequireDirectPath(root);
            Directory.CreateDirectory(root);
            RequireDirectPath(root);RequireDirectPath(Location);
            stage=Path.Combine(root,".layout-"+Guid.NewGuid().ToString("N")+".tmp");
            using(var stream=new FileStream(stage,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            {
                ownsStage=true;
                stream.Write(bytes,0,bytes.Length);
                stream.Flush(true);
            }
            if(File.Exists(Location))File.Replace(stage,Location,null,false);
            else File.Move(stage,Location);
            stage=null;
            return null;
        }
        catch(Exception ex)
        {
            if(!(ex is IOException||ex is InvalidDataException||ex is ArgumentException||
            ex is UnauthorizedAccessException||ex is System.Security.SecurityException))throw;
            return "Layout applied, not saved: "+ex.Message;
        }
        finally
        {
            if(stage!=null&&ownsStage)
            {
                try {File.Delete(stage);}
                catch(IOException) {}
                catch(UnauthorizedAccessException) {}
            }
        }
    }
}

