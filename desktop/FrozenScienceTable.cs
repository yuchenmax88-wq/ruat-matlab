using System;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

internal sealed class FrozenScienceTable
{
    internal const int MaxTable=16*1024*1024;
    internal const int RetentionLimit=2*1024*1024;
#if RUAT_REFRESH_PROBE
    internal static Action<string> TestHandleOpened;
#endif
    internal readonly string Path,Digest;
    private readonly byte[] bytes;
    internal int Length {get{return bytes.Length;}}

    private FrozenScienceTable(string path,byte[] body)
    {
        Path=path;bytes=body;
        using(var hash=SHA256.Create())Digest=BitConverter.ToString(hash.ComputeHash(body)).Replace("-","").ToLowerInvariant();
    }

    // No path-dependent reread: one plain local handle feeds the plotted
    // snapshot and all later explicitly requested calculations.
    internal static FrozenScienceTable Acquire(string path,CancellationToken stop)
    {
        var copy=new FileInfo(path);
        var allowed=FileAttributes.ReparsePoint|FileAttributes.Directory|FileAttributes.Device|FileAttributes.Offline;
        if(!copy.Exists||(copy.Attributes&allowed)!=0)
            throw new InvalidDataException("Choose an existing ordinary local table, not a redirect or offline placeholder.");
        for(var p=copy.Directory;p!=null;p=p.Parent)
            if(!p.Exists||(p.Attributes&(FileAttributes.ReparsePoint|FileAttributes.Offline))!=0)
                throw new InvalidDataException("Redirected table directories are not supported.");
        stop.ThrowIfCancellationRequested();
        try{
            using(var stream=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read))
            {
#if RUAT_REFRESH_PROBE
                var observer=TestHandleOpened;
                if(observer!=null)observer(path);
#endif
                TestOpened(stream.SafeFileHandle,path);
                long size=stream.Length;
                if(size<1||size>MaxTable)throw new InvalidDataException("Choose a nonempty local table of at most 16 MiB.");
                var b=new byte[(int)size];int total=0;
                while(total<b.Length){
                    stop.ThrowIfCancellationRequested();
                    int n=stream.Read(b,total,Math.Min(65536,b.Length-total));
                    if(n==0)throw new InvalidDataException("The open table shortened before capture completed.");
                    total+=n;
                }
                if(stream.Length!=size||stream.ReadByte()!=-1)
                    throw new InvalidDataException("The open table size changed before capture completed.");
                stop.ThrowIfCancellationRequested();
                return new FrozenScienceTable(path,b);
            }
        }
        catch(IOException error){
            throw new InvalidDataException("The table could not be held read-only for one consistent capture.",error);
        }
    }

    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    private static extern uint GetFinalPathNameByHandle(SafeFileHandle handle,StringBuilder path,uint capacity,uint flags);
    private static void TestOpened(SafeFileHandle handle,string expected)
    {
        var text=new StringBuilder(32768);
        uint n=GetFinalPathNameByHandle(handle,text,(uint)text.Capacity,0);
        if(n==0||n>=text.Capacity)throw new InvalidDataException("Could not verify the opened table's local identity.");
        string actual=text.ToString();
        if(!actual.StartsWith(@"\\?\",StringComparison.Ordinal)||actual.Length<7||actual[5]!=':'||actual[6]!='\\'||
            !String.Equals(actual.Substring(4),expected,StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("The opened table resolves to a different or non-local path.");
    }

    internal void SendTo(Stream output){output.Write(bytes,0,bytes.Length);}
}

internal sealed class SeriesInputSnapshot
{
    internal readonly FrozenScienceTable File;
    internal readonly FrozenWorkbookSamples Workbook;
    internal readonly MappedTableOptions Mapping;
    internal readonly SciencePreview View;
    internal string Digest {get{return File==null?Workbook.Options.Catalog.Digest:File.Digest;}}
    internal string Kind {get{return Workbook!=null?"workbook_projection":Mapping!=null?"mapped_text":"canonical_csv";}}

    internal SeriesInputSnapshot(SciencePreview view,FrozenScienceTable source,MappedTableOptions map,FrozenWorkbookSamples book)
    {
        if(view==null||view.Legacy!=null||(source==null)==(book==null)||book!=null&&map!=null)
            throw new ArgumentException("One exact original input must match the accepted science view.");
        View=view;File=source;Workbook=book;Mapping=map;
    }

    internal string[] SourceArguments(int selected)
    {
        if(Workbook!=null)return Workbook.CommandSource();
        if(Mapping==null)return new[]{"csv",(selected+2).ToString(CultureInfo.InvariantCulture)};
        return MappingArguments(Mapping,"mapped");
    }

    internal static string[] MappingArguments(MappedTableOptions map,string verb)
    {
        var ci=CultureInfo.InvariantCulture;
        return new[]{verb,map.Delimiter,map.Header?"header":"no-header",
            map.Time.ToString(ci),map.Value.ToString(ci),map.Unit,map.Axis,map.Zone,map.Layout.Witness};
    }

    internal void SendTo(Stream output)
    {
        if(File!=null)File.SendTo(output);
        else Workbook.SendTo(output);
    }
}
