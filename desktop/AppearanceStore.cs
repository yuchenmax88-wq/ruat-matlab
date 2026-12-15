using System;
using System.IO;
using System.Text;
using System.Threading;

// Deliberately separate from layout and draft storage. This file contains
// only two enumerations and never identifies or opens an engineering file.
internal sealed class AppearancePreference
{
    internal static readonly AppearancePreference Default=new AppearancePreference(false,false);
    internal readonly bool Chinese,Dark;
    internal AppearancePreference(bool chinese,bool dark){Chinese=chinese;Dark=dark;}

    internal string Encode()
    {
        return "ruat-appearance 1\nlanguage "+(Chinese?"zh-Hans":"en")+"\ntheme "+(Dark?"dark":"light")+"\nend\n";
    }

    internal static AppearancePreference Decode(string text)
    {
        string[] lines=text.Replace("\r\n","\n").Split('\n');
        if(lines.Length!=5||lines[0]!="ruat-appearance 1"||
            (lines[1]!="language en"&&lines[1]!="language zh-Hans")||
            (lines[2]!="theme light"&&lines[2]!="theme dark")||lines[3]!="end"||lines[4]!="")
            throw new InvalidDataException("Invalid, unsupported, or incomplete appearance preferences.");
        return new AppearancePreference(lines[1]=="language zh-Hans",lines[2]=="theme dark");
    }
}

internal sealed class AppearanceStore
{
    internal const string FileName="appearance.v1";
    private const int ByteLimit=128,Attempts=8;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private readonly string root,disabledReason;
    private AppearanceStore(string root,string problem){this.root=root;disabledReason=problem;}
    internal bool Enabled {get{return root!=null;}}
    internal string Location {get{return !Enabled?null:Path.Combine(root,FileName);}}

    internal static AppearanceStore ForProcess(bool hidden,bool appearanceTest)
    {
        if(hidden&&!appearanceTest)return new AppearanceStore(null,null);
        string chosen=Environment.GetEnvironmentVariable("RUAT_APPEARANCE_DIR");
        try
        {
            if(String.IsNullOrWhiteSpace(chosen))
            {
                if(hidden)return new AppearanceStore(null,"Appearance test requires an isolated RUAT_APPEARANCE_DIR.");
                var app=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
                if(String.IsNullOrEmpty(app))return new AppearanceStore(null,"No local preferences directory.");
                chosen=Path.Combine(app,"RUAT","Workbench","Appearance");
            }
            if(chosen.Length<3||!Char.IsLetter(chosen[0])||chosen[1]!=':'||(chosen[2]!='\\'&&chosen[2]!='/'))
                throw new ArgumentException("Choose an absolute local appearance directory.");
            chosen=Path.GetFullPath(chosen);
            var drive=new DriveInfo(Path.GetPathRoot(chosen));
            if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
                throw new IOException("Appearance preferences require a local drive.");
            return new AppearanceStore(chosen,null);
        }
        catch(Exception ex)
        {
            if(!IsStorageError(ex))throw;
            return new AppearanceStore(null,ex.Message);
        }
    }

    private static bool IsStorageError(Exception ex)
    {
        return ex is IOException||ex is InvalidDataException||ex is ArgumentException||ex is UnauthorizedAccessException||
            ex is NotSupportedException||ex is System.Security.SecurityException;
    }

    private static bool RequireDirectPath(string path,bool directory)
    {
        try
        {
            var attributes=File.GetAttributes(path);
            if((attributes&FileAttributes.ReparsePoint)!=0)
                throw new IOException("Redirected appearance storage is not supported.");
            if(((attributes&FileAttributes.Directory)!=0)!=directory)
                throw new IOException("Unexpected appearance storage type.");
            return true;
        }
        catch(FileNotFoundException){return false;}
        catch(DirectoryNotFoundException){return false;}
    }

    private void CheckAncestors()
    {
        for(var directory=new DirectoryInfo(root);directory!=null;directory=directory.Parent)
            RequireDirectPath(directory.FullName,true);
    }

    internal AppearancePreference Load(out string note)
    {
        note=disabledReason;
        if(!Enabled)return AppearancePreference.Default;
        for(int attempt=0;attempt<Attempts;attempt++)
        {
            try
            {
                CheckAncestors();
                if(!Directory.Exists(root))return AppearancePreference.Default;
                RequireDirectPath(Location,false);
                // Open directly: another Windows process may be replacing
                // the file when an existence probe sees a transient absence.
                using(var stream=new FileStream(Location,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete))
                {
                    byte[] bytes=new byte[ByteLimit+1];int size=0;
                    while(size<bytes.Length)
                    {
                        int n=stream.Read(bytes,size,bytes.Length-size);
                        if(n==0)break;
                        size+=n;
                    }
                    if(size>ByteLimit)throw new InvalidDataException("Appearance preferences exceed 128 bytes.");
                    return AppearancePreference.Decode(Utf8.GetString(bytes,0,size));
                }
            }
            catch(Exception ex)
            {
                if(!IsStorageError(ex))throw;
                int code=ex.HResult&0xffff;
                bool absent=ex is FileNotFoundException||ex is DirectoryNotFoundException;
                if((absent||code==5||code==32||code==33||code==303)&&attempt+1<Attempts)
                {
                    Thread.Sleep(12);
                    continue;
                }
                if(!absent)note=ex.Message;
                return AppearancePreference.Default;
            }
        }
        return AppearancePreference.Default;
    }

    internal string Save(AppearancePreference preference)
    {
        if(!Enabled)return disabledReason??"Appearance persistence is disabled for this session.";
        string stage=null;
        bool ownsStage=false;
        try
        {
            byte[] bytes=Utf8.GetBytes(preference.Encode());
            CheckAncestors();
            Directory.CreateDirectory(root);
            CheckAncestors();
            stage=Path.Combine(root,".appearance-"+Guid.NewGuid().ToString("N")+".tmp");
            using(var output=new FileStream(stage,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            {
                ownsStage=true;
                output.Write(bytes,0,bytes.Length);
                output.Flush(true);
            }
            if(RequireDirectPath(Location,false))File.Replace(stage,Location,null,false);
            else File.Move(stage,Location);
            stage=null;
            return null;
        }
        catch(Exception ex)
        {
            if(!IsStorageError(ex))throw;
            return ex.Message;
        }
        finally
        {
            if(stage!=null&&ownsStage)
            {
                try{File.Delete(stage);}
                catch(IOException){}
                catch(UnauthorizedAccessException){}
            }
        }
    }
}
