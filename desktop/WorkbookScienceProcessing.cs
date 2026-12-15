// Original-cell handoff for the C2 processing experiment. Unlike the existing
// plot projection, this stores the authored time and measurement, not just bins.
// Staging is opt-in. The normal WorkbookProjection/view path is unchanged.
using System;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using RuAT.Xlsx;

internal sealed class FrozenWorkbookSamples
{
    private static readonly CultureInfo Invariant=CultureInfo.InvariantCulture;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private const int MaxRows=4096,MaxToken=96,MaxPayload=1024*1024;
    private readonly byte[] payload;
    internal readonly WorkbookPlotOptions Options;
    internal readonly int Missing;
    internal int Bytes {get{return payload.Length;}}

    internal FrozenWorkbookSamples(WorkbookPlotOptions options,CancellationToken stop):this(options,ReadOriginalGrid(options,stop),stop) {}

    private static string[,] ReadOriginalGrid(WorkbookPlotOptions options,CancellationToken stop)
    {
        if(options==null)throw new ArgumentNullException("options");
        if(options.Range.Rows<1||options.Range.Rows>MaxRows)
            throw Package.Bad("Original-sample analysis requires 1 to 4096 physical rows.");

        using(var book=new Package(options.Catalog.File,stop))
        {
            if(!String.Equals(book.Digest,options.Catalog.Digest,StringComparison.Ordinal)||book.Date1904!=options.Catalog.Date1904)
                throw Package.Bad("Workbook changed after inspection. Inspect and select again.");
            // Existing real bounded Package parser; selected formulas (even
            // with a cache), merged cells, text, and errors are never substitutes.
            return book.ReadGrid(options.Sheet,options.Range,new[]{options.TimeIndex,options.ValueIndex},false,null);
        }
    }

    // Both plotting and original analysis can bind to the same verified grid.
    internal FrozenWorkbookSamples(WorkbookPlotOptions options,string[,] rows,CancellationToken stop)
    {
        if(options==null||rows==null||rows.GetLength(0)!=options.Range.Rows||rows.GetLength(1)!=2)
            throw new ArgumentException("Expected the original selected two-column worksheet grid.");
        if(rows.GetLength(0)<1||rows.GetLength(0)>MaxRows)throw Package.Bad("Expected 1 to 4096 original worksheet rows.");
        Options=options;
        var frozen=new StringBuilder();int missing=0;
        for(int i=0;i<rows.GetLength(0);i++){
            stop.ThrowIfCancellationRequested();
            int physical=options.Range.First.Row+i;
            string t=rows[i,0],v=rows[i,1];
            string timeAddress=options.TimeColumn+physical.ToString(Invariant);
            string readingAddress=options.ValueColumn+physical.ToString(Invariant);
            CheckToken(t,timeAddress,true);CheckToken(v,readingAddress,false);
            string projected=t;
            if(options.Serial){
                try{
                    decimal serial;
                    if(!Decimal.TryParse(t,NumberStyles.Float,Invariant,out serial)||(serial==0m&&NonzeroMantissa(t)))
                        throw Package.Bad("Nonzero Excel serial is below decimal calendar precision.");
                    var utc=Package.Date(t,options.Catalog.Date1904,options.Offset);
                    if(serial!=0m&&utc==Package.Date("0",options.Catalog.Date1904,options.Offset))
                        throw Package.Bad("Nonzero Excel serial rounds to the zero epoch at microsecond precision.");
                    projected=utc.ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'",Invariant);
                }catch(InvalidDataException e){throw Package.Bad(timeAddress+": "+e.Message);}
            }
            if(v==null)missing++;
            frozen.Append(t).Append('\t').Append(projected).Append('\t').Append(v).Append('\n');
        }
        stop.ThrowIfCancellationRequested();
        payload=Utf8.GetBytes(frozen.ToString());Missing=missing;
        if(payload.Length==0||payload.Length>MaxPayload)throw Package.Bad("Original sample packet exceeds one MiB.");
    }

    internal string[] CommandSource()
    {
        // String entries are arguments, never a shell command or path.
        var o=Options;var r=o.Range;
        return new[]{"xlsx-projection",o.Catalog.Digest.ToLowerInvariant(),o.Sheet,
            r.First.Row.ToString(Invariant),r.Last.Row.ToString(Invariant),
            r.First.Column.ToString(Invariant),r.Last.Column.ToString(Invariant),
            o.TimeIndex.ToString(Invariant),o.ValueIndex.ToString(Invariant),o.Unit,
            o.Catalog.Date1904?"1904":"1900",o.Serial?o.Zone:"none"};
    }

    internal void SendTo(Stream destination)
    {
        if(destination==null)throw new ArgumentNullException("destination");
        destination.Write(payload,0,payload.Length);
    }

    private static bool NonzeroMantissa(string s)
    {
        foreach(char c in s){if(c=='e'||c=='E')break;if(c>='1'&&c<='9')return true;}
        return false;
    }

    private static void CheckToken(string raw,string address,bool required)
    {
        if(raw==null){
            if(required)throw Package.Bad(address+": missing time cell; no row is silently skipped.");
            return;
        }
        if(raw.Length==0||raw.Length>MaxToken)throw Package.Bad(address+": original numeric token is too long or empty.");
        foreach(char c in raw)if(c<32||c>126)throw Package.Bad(address+": expected an ASCII numeric token.");
    }
}
