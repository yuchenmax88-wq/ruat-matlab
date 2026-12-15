using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

internal sealed class BuiltInModel
{
    internal readonly string Id, File, English, Chinese, Category, CategoryZh, Evidence, Description, DescriptionZh, Digest;
    private readonly string searchable;
    private static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    private const string ResourcePrefix="RUAT.ModelLibrary.";

    internal BuiltInModel(string[] field)
    {
        Id=field[0];File=field[1];English=field[2];Chinese=field[3];
        Category=field[4];CategoryZh=field[5];Evidence=field[7];
        Description=field[8];DescriptionZh=field[9];Digest=field[10];
        searchable=String.Join(" ",new[]{Id,File,English,Chinese,Category,CategoryZh,field[6]}).Normalize(NormalizationForm.FormKC);
    }

    public override string ToString() { return Chinese+"  ·  "+English; }
    internal string SourcePath { get { return "projects/"+File; } }

    internal bool Matches(string[] terms)
    {
        return terms.All(t=>searchable.IndexOf(t,StringComparison.OrdinalIgnoreCase)>=0);
    }

    internal string DetailText()
    {
        string reference;
        switch(Evidence)
        {
            case "authored":
                reference="库中是带锁定器件和工作区的理想示例。副本保留其原有检查点；这些检查点不代表独立全曲线验收或实测。"
                    + Environment.NewLine + "The copy keeps the template's authored point checks. No independent waveform reference is attached.";
                break;
            case "formula":
                reference="此教程可手算得 6 V。副本不含参考；命令行和工作台单独运行显示未核验（unchecked）。"
                    + Environment.NewLine + "Hand calculation is a teaching aid. No reference is attached to the saved copy.";
                break;
            default:
                reference=(Evidence=="schedule"?"现有独立验收有理想手工时序表。":"现有独立验收有理想解析对照。")
                    +"证据在仓库 docs/ACCEPTANCE.md（ruat-0.4-ideal-v1），不附在副本内。单独运行显示未核验（unchecked），不是实测。"
                    +Environment.NewLine+"The repository's independent ideal-model suite covers this input. The copy includes no independent reference.";
                break;
        }
        string n=Environment.NewLine;
        return Chinese+" / "+English+n+CategoryZh+" / "+Category+n+n
            +DescriptionZh+n+Description+n+n
            +"来源 / Source: "+SourcePath+n
            +"验收范围 / Evidence: "+n+reference+n+n
            +"点击 Save & Open Copy 仅保存新副本。保存时校验源文本和项目，不执行仿真。";
    }

    internal string Envelope()
    {
        string model=ReadResource(ResourcePrefix+File,1024*1024);
        return Wrap(File,Digest,model);
    }

    // A Library entry is pinned to the curated source; do not present old
    // evidence for edited content. Line endings are the only normalized bytes.
    internal static string Wrap(string file,string digest,string text)
    {
        string canonical=text.Replace("\r\n","\n");
        string actual;
        using(var sha=SHA256.Create())
            actual=BitConverter.ToString(sha.ComputeHash(Utf8.GetBytes(canonical))).Replace("-","");
        if(!String.Equals(actual,digest,StringComparison.Ordinal))
            throw new InvalidDataException("Embedded model changed since its metadata was pinned. No copy was written.");
        string format=canonical.TrimStart('\uFEFF');
        bool correct=file.EndsWith(".graph",StringComparison.Ordinal)
            ?format.StartsWith("ruat-graph 1\n",StringComparison.Ordinal)
            :file.EndsWith(".ruat",StringComparison.Ordinal)&&format.StartsWith("ruat 2\n",StringComparison.Ordinal);
        if(!correct)throw new InvalidDataException("Library source and format do not agree.");
        return "ruat-workbench 1\nmodel "+Utf8.GetByteCount(text).ToString(CultureInfo.InvariantCulture)+"\n"+text+"\nend\n";
    }

    internal static string ReadResource(string name,int limit)
    {
        using(var f=Assembly.GetExecutingAssembly().GetManifestResourceStream(name))
        {
            if(f==null||f.Length<1||f.Length>limit)throw new InvalidDataException("Missing or oversized built-in library asset: "+name);
            byte[] bytes=new byte[(int)f.Length];
            for(int i=0;i<bytes.Length;)
            {
                int count=f.Read(bytes,i,bytes.Length-i);
                if(count==0)throw new EndOfStreamException("Incomplete built-in library asset.");
                i+=count;
            }
            return Utf8.GetString(bytes);
        }
    }
}

internal sealed class ModelLibrary
{
    private readonly List<BuiltInModel> models;

    private ModelLibrary(List<BuiltInModel> models) { this.models=models; }
    internal int Count { get { return models.Count; } }
    internal IEnumerable<BuiltInModel> Models { get { return models.AsReadOnly(); } }

    internal static ModelLibrary Load()
    {
        return Parse(BuiltInModel.ReadResource("RUAT.ModelLibrary.catalog",32*1024));
    }

    internal static ModelLibrary Parse(string meta)
    {
        using(var r=new StringReader(meta))
        {
            if(r.ReadLine()!="RUAT-MODEL-LIBRARY 1")throw new InvalidDataException("Unknown built-in library version.");
            string row;
            var ids=new HashSet<string>(StringComparer.Ordinal);
            var assets=new HashSet<string>(StringComparer.Ordinal);
            var all=new List<BuiltInModel>();
            while((row=r.ReadLine())!=null)
            {
                if(row.Length==0)continue;
                string[] f=row.Split('\t');
                if(f.Length!=11||f.Any(x=>String.IsNullOrWhiteSpace(x)||x.Length>400||x.Any(Char.IsControl))||all.Count>=64
                    || !Regex.IsMatch(f[0],@"\A[a-z][a-z0-9-]{0,39}\z")
                    || !Regex.IsMatch(f[1],@"\A[a-z][a-z0-9-]{0,39}\.(graph|ruat)\z")
                    || !Regex.IsMatch(f[10],@"\A[0-9A-F]{64}\z")
                    || !(f[7]=="analytic"||f[7]=="schedule"||f[7]=="authored"||f[7]=="formula")
                    || (f[1].EndsWith(".ruat",StringComparison.Ordinal)!=(f[7]=="authored"))
                    || !ids.Add(f[0]) || !assets.Add(f[1]))
                    throw new InvalidDataException("Invalid built-in model metadata at item "+(all.Count+1)+".");
                all.Add(new BuiltInModel(f));
            }
            if(all.Count==0)throw new InvalidDataException("No built-in models were packaged.");
            return new ModelLibrary(all);
        }
    }

    internal BuiltInModel[] Search(string input)
    {
        string safe=input.Length>180?input.Substring(0,180):input;
        // A pasted or truncated surrogate must not break the input event.
        string normalized;
        try { normalized=safe.Normalize(NormalizationForm.FormKC); }
        catch(ArgumentException) { normalized=safe; }
        string[] terms=normalized.Split((char[])null,StringSplitOptions.RemoveEmptyEntries);
        return models.Where(m=>m.Matches(terms)).ToArray();
    }
}
