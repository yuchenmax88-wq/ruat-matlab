using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Threading;

// Recovery files are not projects. They contain only unvalidated source text
// and the digest of the immutable, validated envelope it was edited against.
internal sealed class DraftEntry
{
    public readonly Guid Id, Revision;
    public readonly string BaseDigest;
    public readonly DateTime Updated;
    public readonly int Bytes;

    public DraftEntry(Guid id, Guid revision, string digest, DateTime updated, int bytes)
    {
        Id=id; Revision=revision; BaseDigest=digest; Updated=updated; Bytes=bytes;
    }

    public string Caption(string currentDigest)
    {
        return Updated.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss.fff", CultureInfo.CurrentCulture) +
            (BaseDigest==currentDigest ? "  ·  current source" : "  ·  earlier source or assets") +
            "  ·  " + Bytes.ToString("N0", CultureInfo.CurrentCulture) + " B";
    }
}

internal sealed class DraftListing
{
    public readonly List<DraftEntry> Entries = new List<DraftEntry>();
    public int Unreadable;
}

internal sealed class DraftStore
{
    private const int Version=1;
    internal const int MaxEntries=24;
    private static readonly byte[] Magic=Encoding.ASCII.GetBytes("RUAT-DRAFT");
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private readonly string root;

    internal DraftStore(string root) { this.root=root; }
    internal bool Enabled { get { return root!=null; } }

    internal static DraftStore ForProcess(bool isTest)
    {
        string chosen=Environment.GetEnvironmentVariable("RUAT_DRAFT_DIR");
        if (!String.IsNullOrWhiteSpace(chosen))
        {
            if (!(chosen.StartsWith(@"\\", StringComparison.Ordinal) ||
                (chosen.Length>=3 && chosen[1]==':' && (chosen[2]=='\\' || chosen[2]=='/'))))
                throw new ArgumentException("RUAT_DRAFT_DIR must be an absolute folder path.");
            return new DraftStore(Path.Combine(Path.GetFullPath(chosen),"v1"));
        }
        if (isTest) return new DraftStore(null);
        string local=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        return new DraftStore(String.IsNullOrEmpty(local)?null:Path.Combine(local,"RUAT","Workbench","Drafts","v1"));
    }

    internal static string Key(string sourcePath,string catalogPath)
    {
        string source=Path.GetFullPath(sourcePath).ToUpperInvariant();
        string catalog=catalogPath==null?"":Path.GetFullPath(catalogPath).ToUpperInvariant();
        return Digest(source+"\0"+catalog);
    }

    internal static string Digest(string text) { return Hex(Hash(Utf8.GetBytes(text))); }

    private static byte[] Hash(byte[] value) { using(var sha=SHA256.Create()) return sha.ComputeHash(value); }

    private static string Hex(byte[] bytes) { return BitConverter.ToString(bytes).Replace("-", ""); }

    private static byte[] Unhex(string value)
    {
        if (value==null || value.Length!=64) throw new InvalidDataException("Invalid recovery digest.");
        byte[] b=new byte[32];
        for (int i=0;i<b.Length;++i) b[i]=Byte.Parse(value.Substring(i*2,2),NumberStyles.AllowHexSpecifier,CultureInfo.InvariantCulture);
        return b;
    }

    private string Folder(string key)
    {
        if (!Enabled) throw new InvalidOperationException("Draft recovery storage is disabled.");
        // Never use an external path or file name read from a draft.
        Unhex(key);
        return Path.Combine(root,key);
    }

    private static string FileFor(string folder,Guid id) { return Path.Combine(folder,id.ToString("N")+".draft"); }

    private static FileStream Lock(string folder,bool waitForLock=true)
    {
        string lockPath=Path.Combine(folder,"lock");
        for (int i=0;i<6;++i)
        {
            try { return new FileStream(lockPath,FileMode.OpenOrCreate,FileAccess.ReadWrite,FileShare.None); }
            catch (IOException) { if(!waitForLock||i==5) throw; Thread.Sleep(25); }
        }
        throw new IOException("Recovery storage is busy.");
    }

    private static bool Owned(string path,out Guid id)
    {
        return Guid.TryParseExact(Path.GetFileNameWithoutExtension(path),"N",out id);
    }

    internal DraftListing List(string key,Guid except)
    {
        var list=new DraftListing();
        if (!Enabled) return list;
        string folder=Folder(key);
        if (!Directory.Exists(folder)) return list;
        // Only header reads; loading source requires an intentional selection.
        foreach(string file in Directory.EnumerateFiles(folder,"*.draft").Take(MaxEntries+1))
        {
            Guid id;
            if (!Owned(file,out id) || id==except) continue;
            try { list.Entries.Add(Load(file,id,null,false).Item1); }
            catch (InvalidDataException) { ++list.Unreadable; }
            catch (IOException) { ++list.Unreadable; }
            catch (UnauthorizedAccessException) { ++list.Unreadable; }
        }
        list.Entries.Sort((a,b)=>b.Updated.CompareTo(a.Updated));
        return list;
    }

    internal string Read(string key,DraftEntry entry)
    {
        return Load(FileFor(Folder(key),entry.Id),entry.Id,entry.Revision,true).Item2;
    }

    private static byte[] ReadExact(BinaryReader reader,int count)
    {
        byte[] bytes=reader.ReadBytes(count);
        if (bytes.Length!=count) throw new InvalidDataException("Incomplete recovery file.");
        return bytes;
    }

    private static Tuple<DraftEntry,string> Load(string path,Guid id,Guid? revision,bool includeText)
    {
        using(var f=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read|FileShare.Delete))
        using(var r=new BinaryReader(f,Utf8))
        {
            if(!ReadExact(r,Magic.Length).SequenceEqual(Magic) || r.ReadInt32()!=Version)
                throw new InvalidDataException("Unknown recovery format.");
            var savedRevision=new Guid(ReadExact(r,16));
            if(revision.HasValue && revision.Value!=savedRevision) throw new IOException("Draft changed in another window. Reopen Recovery to review it.");
            long ticks=r.ReadInt64();
            var digest=Hex(ReadExact(r,32));
            var contentHash=ReadExact(r,32);
            int size=r.ReadInt32();
            if(size<0 || size>Engine.MaxSource || size!=f.Length-f.Position || ticks<DateTime.MinValue.Ticks || ticks>DateTime.MaxValue.Ticks)
                throw new InvalidDataException("Invalid recovery file size or date.");
            var entry=new DraftEntry(id,savedRevision,digest,new DateTime(ticks,DateTimeKind.Utc),size);
            if(!includeText) return Tuple.Create(entry,(string)null);
            byte[] content=ReadExact(r,size);
            if(!Hash(content).SequenceEqual(contentHash)) throw new InvalidDataException("Draft checksum does not match.");
            try { return Tuple.Create(entry,Utf8.GetString(content)); }
            catch(DecoderFallbackException) { throw new InvalidDataException("Draft source is not valid UTF-8."); }
        }
    }

    internal DraftEntry Write(string key,Guid id,string fingerprint,string text,bool waitForLock=true)
    {
        if(!Enabled) throw new InvalidOperationException("Draft recovery storage is disabled.");
        if(Utf8.GetByteCount(text)>Engine.MaxSource) throw new InvalidDataException("Draft exceeds the 8 MiB limit.");
        var digest=Unhex(fingerprint);
        byte[] data=Utf8.GetBytes(text);
        var stamp=new DraftEntry(id,Guid.NewGuid(),fingerprint,DateTime.UtcNow,data.Length);
        string folder=Folder(key);
        Directory.CreateDirectory(folder);
        using(Lock(folder,waitForLock))
        {
            string dst=FileFor(folder,id);
            bool exists=File.Exists(dst);
            if(!exists && Directory.EnumerateFiles(folder,"*.draft").Take(MaxEntries).Count()>=MaxEntries)
                throw new IOException("This source has 24 stored drafts. Review and discard obsolete drafts first.");
            string stage=Path.Combine(folder,Guid.NewGuid().ToString("N")+".stage");
            bool created=false;
            try
            {
                using(var file=new FileStream(stage,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                using(var w=new BinaryWriter(file,Utf8,true))
                {
                    created=true;
                    w.Write(Magic); w.Write(Version); w.Write(stamp.Revision.ToByteArray());
                    w.Write(stamp.Updated.Ticks); w.Write(digest); w.Write(Hash(data)); w.Write(data.Length);
                    w.Write(data);w.Flush();file.Flush(true);
                }
                if(exists) File.Replace(stage,dst,null);
                else File.Move(stage,dst); // new name only; does not overwrite
            }
            finally
            {
                // Never turn a successful commit into a falsely reported failure.
                if(created) { try { File.Delete(stage); } catch(IOException) {} catch(UnauthorizedAccessException) {} }
            }
        }
        return stamp;
    }

    internal void Remove(string key,DraftEntry entry)
    {
        if(!Enabled || entry==null) return;
        string folder=Folder(key);
        if(!Directory.Exists(folder)) return;
        using(Lock(folder))
        {
            string path=FileFor(folder,entry.Id);
            if(!File.Exists(path)) return;
            Load(path,entry.Id,entry.Revision,false);
            File.Delete(path);
        }
    }
}
