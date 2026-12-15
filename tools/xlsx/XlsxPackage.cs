// Bounded, read-only SpreadsheetML numeric reader shared by the optional
// PowerShell exporter and the .NET Framework Workbench. No Office runtime.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Xml;

namespace RuAT.Xlsx
{
    internal struct CellAddress
    {
        internal readonly int Row,Column;
        internal CellAddress(int row,int column){Row=row;Column=column;}
        internal static int Col(string text)
        {
            if(String.IsNullOrEmpty(text)||text.Length>3)throw Package.Bad("Use an uppercase worksheet column such as A or AC.");
            int n=0;
            foreach(char c in text)
            {
                if(c<'A'||c>'Z')throw Package.Bad("Use an uppercase worksheet column such as A or AC.");
                n=n*26+c-'A'+1;
            }
            if(n>16384)throw Package.Bad("Worksheet column is beyond XFD.");
            return n;
        }
        internal static CellAddress Parse(string text)
        {
            if(String.IsNullOrEmpty(text)||text.Length>10)throw Package.Bad("An explicit uppercase A1 cell address is required.");
            int i=0;while(i<text.Length&&text[i]>='A'&&text[i]<='Z')i++;
            if(i==0||i>=text.Length||text[i]=='0')throw Package.Bad("An explicit uppercase A1 cell address is required.");
            int r=0;
            for(int k=i;k<text.Length;k++)
            {
                char digit=text[k];if(digit<'0'||digit>'9'||r>1048576)throw Package.Bad("Invalid worksheet row address.");
                r=r*10+digit-'0';
            }
            if(r<1||r>1048576)throw Package.Bad("Worksheet row must be in 1..1048576.");
            return new CellAddress(r,Col(text.Substring(0,i)));
        }
    }

    internal sealed class CellRange
    {
        internal const int MaxRows=4096,MaxColumns=33;
        internal readonly CellAddress First,Last;
        internal readonly string Text;
        internal int Rows {get{return Last.Row-First.Row+1;}}
        internal int Columns {get{return Last.Column-First.Column+1;}}
        private CellRange(string text,CellAddress a,CellAddress b){Text=text;First=a;Last=b;}
        internal static CellRange Parse(string text,bool selection=true)
        {
            if(text==null||text.Length>21)throw Package.Bad("Specify an inclusive A1 rectangle such as C5:F8.");
            string[] split=text.Split(':');
            if(split.Length!=2)throw Package.Bad("Specify an inclusive A1 rectangle such as C5:F8.");
            var r=new CellRange(text,CellAddress.Parse(split[0]),CellAddress.Parse(split[1]));
            if(r.Rows<1||r.Columns<1)throw Package.Bad("Range endpoints must be in increasing row and column order.");
            if(selection&&(r.Rows>MaxRows||r.Columns<2||r.Columns>MaxColumns))
                throw Package.Bad("Select 1..4096 rows and 2..33 physical columns.");
            return r;
        }
        internal bool HasColumn(int col){return col>=First.Column&&col<=Last.Column;}
        internal bool IntersectsRows(CellRange other){return First.Row<=other.Last.Row&&other.First.Row<=Last.Row;}
    }

    internal sealed class Package:IDisposable
    {
        internal const long ArchiveMax=32L*1024*1024;
        private const int DirectoryMax=1024*1024,EntriesMax=1024,SheetNamesMax=256,ScanRowsMax=65536,ScanCellsMax=1048576;
        private const int MetadataMax=1024*1024,SheetMax=32*1024*1024;
        private const string Main="http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        private const string OfficeRel="http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        private const string RelNs="http://schemas.openxmlformats.org/package/2006/relationships";
        private const string TypesNs="http://schemas.openxmlformats.org/package/2006/content-types";
        private const string BookType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
        private const string SheetType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
        private static readonly CultureInfo Inv=CultureInfo.InvariantCulture;
        private static readonly Regex SheetTarget=new Regex(@"\Axl/worksheets/[A-Za-z0-9_-]{1,96}\.xml\z",RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(100));
        private static readonly Regex Numeric=new Regex(@"\A[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[Ee][+-]?[0-9]+)?\z",RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(100));

        internal readonly string Digest;
        internal readonly bool Date1904;
        internal readonly string[] Sheets;
        private readonly Dictionary<string,string> sheetParts=new Dictionary<string,string>(StringComparer.Ordinal);
        private readonly CancellationToken stop;
        private readonly FileStream input;
        private readonly ZipArchive zip;

        internal static InvalidDataException Bad(string s){return new InvalidDataException(s);}

        internal static string LocalPath(string value)
        {
            if(value==null||value.Length<8||value.Length>=248||!Char.IsLetter(value[0])||value[1]!=':'||value[2]!='\\')
                throw Bad("Choose an absolute local .xlsx path.");
            string path=Path.GetFullPath(value);
            if(!String.Equals(Path.GetExtension(path),".xlsx",StringComparison.OrdinalIgnoreCase)||path.IndexOf(':',2)>=0)
                throw Bad("Only ordinary .xlsx files are supported (not .xls, .xlsm or .xlsb).");
            string stem=Path.GetFileNameWithoutExtension(path).Split('.')[0].TrimEnd(' ').ToUpperInvariant();
            if(stem=="CON"||stem=="PRN"||stem=="AUX"||stem=="NUL"||stem=="CONIN$"||stem=="CONOUT$"||
                (stem.Length==4&&(stem.StartsWith("COM",StringComparison.Ordinal)||stem.StartsWith("LPT",StringComparison.Ordinal))&&
                    "0123456789¹²³".Contains(stem.Substring(3))))
                throw Bad("A Windows device is not an XLSX source.");
            var drive=new DriveInfo(Path.GetPathRoot(path));
            if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
                throw Bad("Choose an XLSX stored on a local drive.");
            var file=new FileInfo(path);
            if(!file.Exists||(file.Attributes&(FileAttributes.ReparsePoint|FileAttributes.Device|FileAttributes.Directory|FileAttributes.Offline))!=0)
                throw Bad("Choose an existing plain local workbook, not a redirected or offline file.");
            for(var folder=file.Directory;folder!=null;folder=folder.Parent)
                if(!folder.Exists||(folder.Attributes&(FileAttributes.ReparsePoint|FileAttributes.Offline))!=0)
                    throw Bad("Redirected workbook folders are not supported.");
            return path;
        }

        internal Package(string path,CancellationToken token)
        {
            stop=token;stop.ThrowIfCancellationRequested();
            input=new FileStream(LocalPath(path),FileMode.Open,FileAccess.Read,FileShare.Read);
            try
            {
                int expected=CheckZip(input);
                using(var sha=SHA256.Create())
                {
                    var buffer=new byte[32768];int n;
                    while((n=input.Read(buffer,0,buffer.Length))!=0)
                    {
                        stop.ThrowIfCancellationRequested();
                        sha.TransformBlock(buffer,0,n,buffer,0);
                    }
                    sha.TransformFinalBlock(new byte[0],0,0);
                    Digest=BitConverter.ToString(sha.Hash).Replace("-","").ToLowerInvariant();
                }
                input.Position=0;
                zip=new ZipArchive(input,ZipArchiveMode.Read,true);
                if(zip.Entries.Count!=expected)throw Bad("XLSX directory entry count differs.");
                var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach(var entry in zip.Entries)
                {
                    string n=entry.FullName;
                    if(n.Length>512||!names.Add(n))throw Bad("Duplicate or oversized XLSX package member name.");
                    if(n.EndsWith(".bin",StringComparison.OrdinalIgnoreCase)&&
                        n.IndexOf("vba",StringComparison.OrdinalIgnoreCase)>=0)
                        throw Bad("Macro-enabled workbook packages are unsupported.");
                    if(n.StartsWith("xl/externalLinks/",StringComparison.OrdinalIgnoreCase))
                        throw Bad("External workbook links are unsupported.");
                }
                var rel=Relationships("_rels/.rels").Values.Where(r=>r.Type==OfficeRel+"/officeDocument").ToArray();
                if(rel.Length!=1||(rel[0].Target!="xl/workbook.xml"&&rel[0].Target!="/xl/workbook.xml"))
                    throw Bad("Expected one conventional local XLSX workbook.xml.");
                bool d;Sheets=Catalog(out d);Date1904=d;
            }
            catch{Dispose();throw;}
        }

        public void Dispose(){if(zip!=null)zip.Dispose();input.Dispose();}

        private static int Le16(byte[] a,int i){return a[i]|a[i+1]<<8;}
        private static uint Le32(byte[] a,int i){return (uint)(a[i]|a[i+1]<<8|a[i+2]<<16|a[i+3]<<24);}
        private static void Exactly(Stream s,byte[] data)
        {
            int i=0;while(i<data.Length)
            {int n=s.Read(data,i,data.Length-i);if(n<=0)throw Bad("Truncated XLSX ZIP directory.");i+=n;}
        }

        // Bounds and verifies the actual number of central directory records
        // before ZipArchive loads them. Entry data is never extracted to disk.
        private int CheckZip(FileStream stream)
        {
            if(stream.Length<22||stream.Length>ArchiveMax)throw Bad("XLSX package must be no larger than 32 MiB.");
            var tail=new byte[(int)Math.Min(stream.Length,65557)];
            stream.Position=stream.Length-tail.Length;Exactly(stream,tail);
            int mark=-1;
            for(int i=tail.Length-22;i>=0;i--)
                if(Le32(tail,i)==0x06054b50u&&Le16(tail,i+20)==tail.Length-i-22){mark=i;break;}
            if(mark<0)throw Bad("Standard XLSX ZIP directory not found.");
            int count=Le16(tail,mark+10);long size=Le32(tail,mark+12),offset=Le32(tail,mark+16);
            long end=stream.Length-tail.Length+mark;
            if(Le16(tail,mark+4)!=0||Le16(tail,mark+6)!=0||Le16(tail,mark+8)!=count||
                count<1||count>EntriesMax||size<46L*count||size>DirectoryMax||offset+size!=end)
                throw Bad("ZIP64, split, nonstandard, or oversized XLSX directory.");
            stream.Position=offset;var record=new byte[46];
            for(int i=0;i<count;i++)
            {
                stop.ThrowIfCancellationRequested();
                if(end-stream.Position<record.Length)throw Bad("Truncated XLSX directory entry.");
                Exactly(stream,record);
                int flags=Le16(record,8),method=Le16(record,10),name=Le16(record,28);
                if(Le32(record,0)!=0x02014b50u||Le16(record,34)!=0||name==0||name>512||(flags&0x2041)!=0||
                    method!=0&&method!=8||Le32(record,20)==UInt32.MaxValue||Le32(record,24)==UInt32.MaxValue||
                    Le32(record,42)>=offset)
                    throw Bad("Encrypted, ZIP64, malformed, or unsupported XLSX ZIP entry.");
                int variable=name+Le16(record,30)+Le16(record,32);
                if(variable>end-stream.Position)throw Bad("Truncated XLSX entry name or attributes.");
                stream.Seek(variable,SeekOrigin.Current);
            }
            if(stream.Position!=end)throw Bad("XLSX ZIP directory count differs.");
            stream.Position=0;return count;
        }

        private sealed class Bounded:Stream
        {
            private readonly Stream src;private readonly CancellationToken token;private long remaining;
            internal Bounded(Stream s,long max,CancellationToken stop){src=s;remaining=max;token=stop;}
            public override bool CanRead {get{return true;}} public override bool CanSeek {get{return false;}}
            public override bool CanWrite {get{return false;}} public override long Length {get{throw new NotSupportedException();}}
            public override long Position {get{throw new NotSupportedException();}set{throw new NotSupportedException();}}
            public override int Read(byte[] arr,int offset,int count)
            {
                token.ThrowIfCancellationRequested();
                int n=src.Read(arr,offset,(int)Math.Min(count,remaining+1));
                if(n>remaining)throw Bad("Decoded XLSX XML exceeds byte budget.");
                remaining-=n;return n;
            }
            public override void Flush(){throw new NotSupportedException();}
            public override long Seek(long offset,SeekOrigin origin){throw new NotSupportedException();}
            public override void SetLength(long n){throw new NotSupportedException();}
            public override void Write(byte[] bytes,int offset,int count){throw new NotSupportedException();}
            protected override void Dispose(bool disposing){if(disposing)src.Dispose();base.Dispose(disposing);}
        }

        private XmlReader Part(string path,int max)
        {
            var entry=zip.GetEntry(path);
            if(entry==null||entry.Length<1||entry.Length>max)throw Bad("Missing or oversized XLSX part: "+path);
            var src=new Bounded(entry.Open(),max,stop);
            try{return XmlReader.Create(src,new XmlReaderSettings{CloseInput=true,CheckCharacters=true,IgnoreComments=true,
                IgnoreProcessingInstructions=true,XmlResolver=null,DtdProcessing=DtdProcessing.Prohibit,
                ValidationType=ValidationType.None,MaxCharactersInDocument=max,MaxCharactersFromEntities=1024});}
            catch{src.Dispose();throw;}
        }

        private static bool Is(XmlReader r,string tag,string ns){return r.NodeType==XmlNodeType.Element&&r.NamespaceURI==ns&&r.LocalName==tag;}
        private void Scan(string file,string name,string ns,Action<XmlReader> visit)
        {
            using(var r=Part(file,MetadataMax))
            {
                r.MoveToContent();if(!Is(r,name,ns))throw Bad("Unexpected XLSX XML root: "+file);
                while(r.Read())
                {
                    stop.ThrowIfCancellationRequested();
                    if(r.Depth>64)throw Bad("XLSX XML nesting exceeds limit.");
                    visit(r);
                }
            }
        }

        private sealed class Relationship
        {
            internal readonly string Type,Target;
            internal Relationship(string type,string target){Type=type;Target=target;}
        }

        private Dictionary<string,Relationship> Relationships(string file)
        {
            var entries=new Dictionary<string,Relationship>(StringComparer.Ordinal);
            Scan(file,"Relationships",RelNs,r=>{
                if(r.Depth!=1||!Is(r,"Relationship",RelNs))return;
                var id=r.GetAttribute("Id");var type=r.GetAttribute("Type");var target=r.GetAttribute("Target");
                if(String.IsNullOrEmpty(id)||id.Length>96||entries.Count>=EntriesMax||entries.ContainsKey(id)||
                    String.IsNullOrEmpty(type)||type.Length>256||String.IsNullOrEmpty(target)||target.Length>512)
                    throw Bad("Invalid or duplicate XLSX relationship.");
                if((r.GetAttribute("TargetMode")??"Internal")!="Internal")
                    throw Bad("External workbook/package relationships are unsupported.");
                entries.Add(id,new Relationship(type,target));
            });
            return entries;
        }

        private string[] Catalog(out bool date1904)
        {
            var content=new Dictionary<string,string>(StringComparer.Ordinal);
            Scan("[Content_Types].xml","Types",TypesNs,r=>{
                if(r.Depth!=1)return;
                string kind=r.GetAttribute("ContentType");
                if(kind!=null&&(kind.IndexOf("macroEnabled",StringComparison.OrdinalIgnoreCase)>=0||
                    kind.IndexOf("vbaProject",StringComparison.OrdinalIgnoreCase)>=0))
                    throw Bad("Macro-enabled workbook packages are unsupported.");
                if(!Is(r,"Override",TypesNs))return;
                string part=r.GetAttribute("PartName");
                if(String.IsNullOrEmpty(part)||part.Length>512||content.Count>=EntriesMax||content.ContainsKey(part))
                    throw Bad("Invalid or repeated XLSX content type.");
                content.Add(part,kind);
            });
            string book;
            if(!content.TryGetValue("/xl/workbook.xml",out book)||book!=BookType)throw Bad("Expected non-macro transitional XLSX.");
            var rel=Relationships("xl/_rels/workbook.xml.rels");
            var titles=new List<string>();var seen=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var ids=new HashSet<string>(StringComparer.Ordinal);
            bool properties=false,use1904=false,inside=false,sheetList=false;
            Scan("xl/workbook.xml","workbook",Main,r=>{
                if(r.Depth==1&&r.NodeType==XmlNodeType.Element)
                {
                    if(Is(r,"workbookPr",Main))
                    {
                        if(properties)throw Bad("Duplicate XLSX workbook properties.");
                        properties=true;string flag=r.GetAttribute("date1904")??"false";
                        if(flag!="0"&&flag!="1"&&flag!="false"&&flag!="true")throw Bad("Invalid XLSX workbook date system.");
                        use1904=flag=="1"||flag=="true";
                    }
                    if(Is(r,"sheets",Main))
                    {
                        if(sheetList)throw Bad("Repeated XLSX sheet list.");
                        sheetList=true;inside=!r.IsEmptyElement;
                    }
                }
                if(r.Depth==1&&r.NodeType==XmlNodeType.EndElement)inside=false;
                if(r.Depth!=2||!inside||!Is(r,"sheet",Main))return;
                var name=r.GetAttribute("name");var id=r.GetAttribute("id",OfficeRel);
                Relationship local;
                if(String.IsNullOrWhiteSpace(name)||name.Length>31||name.Any(Char.IsControl)||seen.Count>=SheetNamesMax||
                    !seen.Add(name)||String.IsNullOrWhiteSpace(id)||!ids.Add(id)||!rel.TryGetValue(id,out local))
                    throw Bad("Invalid or ambiguous XLSX worksheet name or relationship.");
                if(local.Type!=OfficeRel+"/worksheet")return; // chartsheets are not offered
                string part=local.Target;
                if(part.StartsWith("/xl/",StringComparison.Ordinal))part=part.Substring(1);
                else if(part.StartsWith("worksheets/",StringComparison.Ordinal))part="xl/"+part;
                string type;
                if(!SheetTarget.IsMatch(part)||!content.TryGetValue("/"+part,out type)||type!=SheetType||
                    zip.GetEntry(part)==null||sheetParts.ContainsValue(part))throw Bad("Unsupported or repeated local XLSX worksheet path.");
                titles.Add(name);sheetParts.Add(name,part);
            });
            if(titles.Count==0)throw Bad("No supported worksheet found.");
            date1904=use1904;return titles.ToArray();
        }

        private string Cell(XmlReader r,string address,bool cached,List<string> cacheAddresses)
        {
            string type=r.GetAttribute("t")??"n";
            if(type!="n")throw Bad(address+": selected cell is not numeric (text, booleans and errors are unsupported).");
            var b=new char[129];int length=0;bool inValue=false,seenValue=false,formula=false;
            using(var c=r.ReadSubtree())
            {
                c.Read();
                while(c.Read())
                {
                    stop.ThrowIfCancellationRequested();
                    if(c.Depth>64)throw Bad("XLSX cell nesting exceeds limit.");
                    if(c.Depth==1&&Is(c,"f",Main))
                    {
                        if(!cached)throw Bad(address+": formula cell is not accepted (including cached formula values).");
                        if(formula)throw Bad(address+": duplicate formula.");
                        formula=true;continue;
                    }
                    if(c.Depth==1&&Is(c,"v",Main))
                    {
                        if(seenValue)throw Bad(address+": duplicate numeric value.");
                        seenValue=true;inValue=!c.IsEmptyElement;continue;
                    }
                    if(inValue&&c.Depth==1&&c.NodeType==XmlNodeType.EndElement){inValue=false;continue;}
                    if(!inValue&&c.Depth==1&&c.NodeType==XmlNodeType.Element)
                        throw Bad(address+": unsupported structure in a selected numeric cell.");
                    if(!inValue)continue;
                    if(c.Depth!=2||c.NodeType==XmlNodeType.Element)throw Bad(address+": invalid numeric cell contents.");
                    if(c.NodeType!=XmlNodeType.Text&&c.NodeType!=XmlNodeType.Whitespace&&
                        c.NodeType!=XmlNodeType.SignificantWhitespace&&c.NodeType!=XmlNodeType.CDATA)continue;
                    int n;while((n=c.ReadValueChunk(b,length,b.Length-length))!=0)
                    {length+=n;if(length==b.Length)throw Bad(address+": numeric cell text exceeds 128 characters.");}
                }
            }
            if(length==0&&!formula)return null;
            string token=new string(b,0,length).Trim();
            if(!Numeric.IsMatch(token))throw Bad(address+": missing or invalid finite numeric value/cache");
            if(formula)cacheAddresses.Add(address);
            // Keep original decimal text so Rust performs final binary64
            // parsing for stored samples without a legacy CLR round trip.
            return token;
        }

        internal string[,] ReadGrid(string sheet,CellRange box,int[] columns,bool cached,List<string> cacheAddresses)
        {
            string path;
            if(sheet==null||!sheetParts.TryGetValue(sheet,out path))throw Bad("exact worksheet name not found");
            if(columns==null||columns.Length<2||columns.Length>CellRange.MaxColumns||
                columns.Any(c=>!box.HasColumn(c))||columns.Distinct().Count()!=columns.Length)
                throw Bad("Choose distinct columns inside the selected range.");
            if(cached&&cacheAddresses==null)throw new ArgumentException("Cache provenance is required.");
            var map=new string[box.Rows,columns.Length];var lookup=new Dictionary<int,int>();
            for(int i=0;i<columns.Length;i++)lookup.Add(columns[i],i);
            int row=0,col=0,rows=0,cells=0;
            bool inData=false,seenData=false,inRow=false,mergeList=false;
            using(var r=Part(path,SheetMax))
            {
                r.MoveToContent();if(!Is(r,"worksheet",Main))throw Bad("Expected standard SpreadsheetML worksheet.");
                while(r.Read())
                {
                    stop.ThrowIfCancellationRequested();
                    if(r.Depth>64)throw Bad("Worksheet XML nesting exceeds limit.");
                    if(r.Depth==1&&r.NodeType==XmlNodeType.Element)
                    {
                        inData=Is(r,"sheetData",Main)&&!r.IsEmptyElement;
                        mergeList=Is(r,"mergeCells",Main)&&!r.IsEmptyElement;
                        if(Is(r,"sheetData",Main))
                        {if(seenData)throw Bad("Duplicate worksheet sheetData.");seenData=true;}
                    }
                    if(r.Depth==1&&r.NodeType==XmlNodeType.EndElement){inData=false;mergeList=false;inRow=false;}
                    if(mergeList&&r.Depth==2&&Is(r,"mergeCell",Main))
                    {
                        var merged=CellRange.Parse(r.GetAttribute("ref"),false);
                        if(box.IntersectsRows(merged)&&columns.Any(merged.HasColumn))
                            throw Bad("Merged cells intersect the selected worksheet columns and rows.");
                    }
                    if(!inData)continue;
                    if(r.Depth==2&&r.NodeType==XmlNodeType.Element)
                    {
                        inRow=Is(r,"row",Main);
                        if(!inRow)continue;
                        int n;
                        if(++rows>ScanRowsMax)throw Bad("Worksheet exceeds the 65536 scanned row budget.");
                        if(!Int32.TryParse(r.GetAttribute("r"),NumberStyles.None,Inv,out n)||n<=row||n>1048576)
                            throw Bad("Worksheet row addresses must be explicit and increasing.");
                        row=n;col=0;
                    }
                    if(r.Depth==2&&r.NodeType==XmlNodeType.EndElement)inRow=false;
                    if(inRow&&r.Depth==3&&Is(r,"c",Main))
                    {
                        if(++cells>ScanCellsMax)throw Bad("Worksheet exceeds the scanned cell budget.");
                        string address=r.GetAttribute("r");var cell=CellAddress.Parse(address);
                        if(cell.Row!=row||cell.Column<=col)throw Bad("Worksheet cell addresses must match their row and increase.");
                        col=cell.Column;int n;
                        if(row>=box.First.Row&&row<=box.Last.Row&&lookup.TryGetValue(col,out n))
                            map[row-box.First.Row,n]=Cell(r,address,cached,cacheAddresses);
                    }
                }
            }
            if(!seenData)throw Bad("Worksheet does not contain sheetData.");
            return map;
        }

        internal static TimeSpan Timezone(string s)
        {
            if(s=="Z")return TimeSpan.Zero;
            if(s==null||s.Length!=6||(s[0]!='+'&&s[0]!='-')||s[3]!=':')
                throw Bad("Excel serial times require an explicit offset, such as +08:00 or Z.");
            foreach(int i in new[]{1,2,4,5})
                if(s[i]<'0'||s[i]>'9')throw Bad("A fixed offset must use ±HH:MM or Z.");
            int hour=(s[1]-'0')*10+s[2]-'0',minute=(s[4]-'0')*10+s[5]-'0';
            if(hour>14||minute>59||hour==14&&minute!=0)throw Bad("Timezone offset must not exceed 14:00.");
            return TimeSpan.FromMinutes((s[0]=='-'?-1:1)*(hour*60+minute));
        }

        internal static DateTimeOffset Date(string token,bool date1904,TimeSpan shift)
        {
            decimal serial;
            if(!Decimal.TryParse(token,NumberStyles.Float,Inv,out serial)||serial<0||serial>3000000m||
                !date1904&&serial>=60m&&serial<61m)
                throw Bad("Unsupported Excel date serial (including fictitious 1900-02-29).");
            var epoch=date1904?new DateTimeOffset(1904,1,1,0,0,0,shift):new DateTimeOffset(1899,12,31,0,0,0,shift);
            int whole=(int)Decimal.Floor(serial);long mic=(long)Decimal.Round((serial-whole)*86400000000m,0,MidpointRounding.ToEven);
            try{return epoch.AddDays(whole-(!date1904&&whole>=61?1:0)).AddTicks(mic*10).ToUniversalTime();}
            catch(ArgumentOutOfRangeException){throw Bad("Excel date is outside the supported civil calendar.");}
        }
    }
}
