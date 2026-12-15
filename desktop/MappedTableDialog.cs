using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed class MappedColumns
{
    internal readonly string[] Names;
    internal readonly string Witness;

    internal MappedColumns(IDictionary<string,object> raw)
    {
        if(!Object.Equals(raw["schema"],1)||!Object.Equals(raw["operation"],"science-columns")||
            !Object.Equals(raw["status"],"inspected"))throw new InvalidDataException("Unexpected column inspection response.");
        Names=JsonView.List(raw["columns"]).Cast<object>().Select(v=>v as string).ToArray();
        if(Names.Length<2||Names.Length>64)throw new InvalidDataException("The source must have 2 to 64 columns.");
        var key=new StringBuilder(Names.Length*24);
        var utf8=new UTF8Encoding(false,true);
        foreach(string name in Names)
        {
            if(String.IsNullOrEmpty(name)||utf8.GetByteCount(name)>96||name.Any(Char.IsControl))
                throw new InvalidDataException("Invalid inspected column label.");
            foreach(byte b in utf8.GetBytes(name))key.Append(b.ToString("x2",CultureInfo.InvariantCulture));
            key.Append('.');
        }
        Witness=raw["witness"] as string;
        if(!String.Equals(key.ToString(),Witness,StringComparison.Ordinal))throw new InvalidDataException("Column layout does not match inspection.");
    }
}

internal sealed class MappedTableOptions
{
    internal readonly string Delimiter,Unit,Axis,Zone;
    internal readonly bool Header;
    internal readonly int Time,Value;
    internal readonly MappedColumns Layout;
    internal MappedTableOptions(string delimiter,bool header,int time,int value,string unit,string axis,string zone,MappedColumns layout)
    {
        if(layout==null||time<1||value<1||time>layout.Names.Length||value>layout.Names.Length||time==value||
            String.IsNullOrWhiteSpace(unit)||axis!="seconds"&&axis!="timestamp")
            throw new InvalidOperationException("Explicit, distinct time and measurement columns and a unit are required.");
        Delimiter=delimiter;Header=header;Time=time;Value=value;Unit=unit;Axis=axis;Zone=zone;Layout=layout;
    }
    internal string[] Arguments(string file)
    {
        return new[]{"science-mapped",file,Delimiter,Header?"header":"no-header",
            Time.ToString(CultureInfo.InvariantCulture),Value.ToString(CultureInfo.InvariantCulture),Unit,Axis,Zone,Layout.Witness};
    }
    internal bool Matches(MappedSource result)
    {
        return result!=null&&result.Delimiter==Delimiter&&result.Header==Header&&result.Time==Time&&result.Value==Value&&
            result.Width==Layout.Names.Length&&result.TimeName==Layout.Names[Time-1]&&result.ValueName==Layout.Names[Value-1]&&
            result.Unit==Unit&&result.Axis==(Axis=="seconds"?"numeric_seconds":"utc_unix_seconds")&&
            result.Offset==(Zone=="source"||Zone=="none"?null:Zone);
    }
}

internal sealed class MappedSource
{
    internal readonly string Delimiter,TimeName,ValueName,Unit,Axis,Offset;
    internal readonly bool Header;
    internal readonly int Width,Time,Value;

    internal MappedSource(IDictionary<string,object> raw)
    {
        Delimiter=(string)raw["delimiter"];Header=(bool)raw["header"];
        Width=SciencePreview.Count(raw["columns"],2,64);
        Time=SciencePreview.Count(raw["time_column"],1,Width);Value=SciencePreview.Count(raw["value_column"],1,Width);
        TimeName=(string)raw["time_name"];ValueName=(string)raw["value_name"];Unit=(string)raw["unit"];
        Axis=(string)raw["axis"];Offset=(string)raw["default_offset"];
        if(Time==Value||Delimiter!="comma"&&Delimiter!="tab"&&Delimiter!="semicolon"||
            Axis!="numeric_seconds"&&Axis!="utc_unix_seconds"||Axis=="numeric_seconds"&&Offset!=null||
            String.IsNullOrEmpty(TimeName)||String.IsNullOrEmpty(ValueName)||String.IsNullOrEmpty(Unit)||
            TimeName.Length>96||ValueName.Length>96||Unit.Length>96)
            throw new InvalidDataException("Invalid mapped table provenance.");
    }

    internal object Provenance()
    {
        return new {delimiter=Delimiter,header=Header,column_count=Width,time_column=Time,time_name=TimeName,
            measurement_column=Value,measurement_name=ValueName,declared_unit=Unit,axis=Axis,default_offset=Offset};
    }
}

internal sealed class MappedTableDialog:Form
{
    private static readonly string[] Formats={"comma","tab","semicolon"};
    private readonly bool chinese;
    private readonly Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspect;
    private readonly TextBox file=new TextBox(),unit=new TextBox(),offset=new TextBox();
    private readonly ComboBox delimiter=new ComboBox(),timeCol=new ComboBox(),valueCol=new ComboBox(),axis=new ComboBox();
    private readonly CheckBox header=new CheckBox(),defaultZone=new CheckBox();
    private readonly Label message=new Label();
    private readonly Button apply=new Button(),check=new Button(),browse=new Button();
    private CancellationTokenSource active;
    private MappedColumns catalog;
    private readonly MappedTableOptions previous;
    internal MappedTableOptions Options {get;private set;}
    internal string FileName {get{return file.Text;}}
    private string T(string en,string zh){return chinese?zh:en;}

    private void Add(TableLayoutPanel table,int row,string label,Control input,bool fill=true)
    {
        table.Controls.Add(new Label{Text=label,Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleLeft},0,row);
        input.Dock=DockStyle.Fill;input.AccessibleName=label;table.Controls.Add(input,1,row);
        if(fill)table.SetColumnSpan(input,2);
    }

    internal MappedTableDialog(bool zh,string initial,MappedTableOptions previous,
        Func<string,string,bool,CancellationToken,Task<MappedColumns>> inspect)
    {
        chinese=zh;this.previous=previous;this.inspect=inspect;
        Text=T("Map CSV / TSV / TXT columns","映射 CSV / TSV / TXT 列");AutoScaleMode=AutoScaleMode.Dpi;
        StartPosition=FormStartPosition.CenterParent;
        ClientSize=new Size(680,442);MinimumSize=new Size(580,440);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        var grid=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),RowCount=11,ColumnCount=3};
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,175));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,130));
        for(int i=0;i<9;i++)grid.RowStyles.Add(new RowStyle(SizeType.Absolute,32));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent,100));grid.RowStyles.Add(new RowStyle(SizeType.Absolute,38));
        file.ReadOnly=true;file.Text=initial??"";
        Add(grid,0,T("Local table","本机表格"),file,false);
        browse.Text=T("Choose file…","选择文件…");browse.Dock=DockStyle.Fill;grid.Controls.Add(browse,2,0);
        foreach(var selection in new[]{delimiter,timeCol,valueCol,axis})selection.DropDownStyle=ComboBoxStyle.DropDownList;
        delimiter.Items.AddRange(new object[]{T("Comma (,)","逗号 (,)"),T("Tab (TSV)","制表符 (TSV)"),T("Semicolon (;)","分号 (;)")});
        delimiter.SelectedIndex=previous==null?0:Array.IndexOf(Formats,previous.Delimiter);
        Add(grid,1,T("Explicit delimiter","指定分隔符"),delimiter,false);
        check.Text=T("Inspect columns","检查列");check.Dock=DockStyle.Fill;grid.Controls.Add(check,2,1);
        header.Text=T("First physical row contains column names","第一物理行是列名");header.Checked=previous==null||previous.Header;
        Add(grid,2,T("Header policy","表头规则"),header);
        Add(grid,3,T("Time column","时间列"),timeCol);
        Add(grid,4,T("Measurement column","读数列"),valueCol);
        axis.Items.AddRange(new object[]{T("Numeric seconds","数值秒"),T("ISO timestamp (YYYY-MM-DDThh:mm:ss)","ISO 日期时间（使用 T）")});
        axis.SelectedIndex=previous==null?-1:previous.Axis=="seconds"?0:1;
        Add(grid,5,T("Time basis","时间基准"),axis);
        defaultZone.Text=T("Supply a default for offset-less timestamps","给无偏移的时间指定缺省值");
        defaultZone.Checked=previous!=null&&previous.Axis=="timestamp"&&previous.Zone!="source";
        Add(grid,6,T("Offset policy","时区规则"),defaultZone);
        offset.MaxLength=6;offset.Text=defaultZone.Checked?previous.Zone:"";
        Add(grid,7,T("Default offset (e.g. +08:00)","缺省时区，例如 +08:00"),offset);
        unit.MaxLength=96;unit.Text=previous==null?"":previous.Unit;Add(grid,8,T("Declared reading unit","明确声明读数单位"),unit);
        message.Dock=DockStyle.Fill;message.Padding=new Padding(0,5,0,0);grid.Controls.Add(message,0,9);grid.SetColumnSpan(message,3);
        var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),Width=98,DialogResult=DialogResult.Cancel};
        apply.Text=T("Plot mapped data","绘制映射数据");apply.Width=130;
        footer.Controls.AddRange(new Control[]{cancel,apply});grid.Controls.Add(footer,0,10);grid.SetColumnSpan(footer,3);
        Controls.Add(grid);CancelButton=cancel;AcceptButton=apply;
        browse.Click+=(s,e)=>{
            using(var open=new OpenFileDialog{Title=T("Choose a mapped local table","选择要映射的本机表格"),
                Filter=T("Delimited text (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt","分隔文本 (*.csv;*.tsv;*.txt)|*.csv;*.tsv;*.txt"),
                CheckFileExists=true,Multiselect=false})
                if(open.ShowDialog(this)==DialogResult.OK){file.Text=open.FileName;ResetColumns();}
        };
        delimiter.SelectedIndexChanged+=(s,e)=>ResetColumns();header.CheckedChanged+=(s,e)=>ResetColumns();
        foreach(var box in new[]{timeCol,valueCol,axis})box.SelectedIndexChanged+=(s,e)=>RefreshChoice();
        unit.TextChanged+=(s,e)=>RefreshChoice();offset.TextChanged+=(s,e)=>RefreshChoice();
        defaultZone.CheckedChanged+=(s,e)=>RefreshChoice();
        check.Click+=async(s,e)=>await Inspect();
        FormClosed+=(s,e)=>{if(active!=null)active.Cancel();};
        apply.Click+=(s,e)=>{
            if(!apply.Enabled)return;
            Options=new MappedTableOptions(Formats[delimiter.SelectedIndex],header.Checked,timeCol.SelectedIndex+1,
                valueCol.SelectedIndex+1,unit.Text.Trim(),axis.SelectedIndex==0?"seconds":"timestamp",
                axis.SelectedIndex==0?"none":defaultZone.Checked?offset.Text.Trim():"source",catalog);
            DialogResult=DialogResult.OK;
        };
        ResetColumns();
    }

    private void ResetColumns()
    {
        catalog=null;timeCol.Items.Clear();valueCol.Items.Clear();
        message.Text=T("Inspect the actual columns first. No date, offset, header or unit is guessed.",
            "先检查实际列。不会猜测日期、时区、表头或单位。");
        RefreshChoice();
    }

    private static bool GoodZone(string s)
    {
        if(s=="Z")return true;
        if(s.Length!=6||(s[0]!='+'&&s[0]!='-')||s[3]!=':')return false;
        foreach(int n in new[]{1,2,4,5})if(s[n]<'0'||s[n]>'9')return false;
        return (s[1]-'0')*10+s[2]-'0'<24&&(s[4]-'0')*10+s[5]-'0'<60;
    }

    private void RefreshChoice()
    {
        bool free=active==null;
        browse.Enabled=delimiter.Enabled=header.Enabled=free;
        check.Enabled=free&&!String.IsNullOrWhiteSpace(file.Text)&&delimiter.SelectedIndex>=0;
        timeCol.Enabled=valueCol.Enabled=free&&catalog!=null;
        defaultZone.Enabled=free&&axis.SelectedIndex==1;
        offset.Enabled=defaultZone.Enabled&&defaultZone.Checked;
        apply.Enabled=free&&catalog!=null&&timeCol.SelectedIndex>=0&&valueCol.SelectedIndex>=0&&
            timeCol.SelectedIndex!=valueCol.SelectedIndex&&axis.SelectedIndex>=0&&!String.IsNullOrWhiteSpace(unit.Text)&&
            (axis.SelectedIndex!=1||!defaultZone.Checked||GoodZone(offset.Text.Trim()));
    }

    private async Task Inspect()
    {
        if(active!=null||!check.Enabled)return;
        ResetColumns();
        var token=new CancellationTokenSource();
        active=token;RefreshChoice();
        message.Text=T("Inspecting the first physical record…","正在检查第一物理行…");
        try
        {
            var columns=await inspect(file.Text,Formats[delimiter.SelectedIndex],header.Checked,token.Token);
            if(IsDisposed||token.IsCancellationRequested||active!=token)return;
            catalog=columns;
            for(int i=0;i<columns.Names.Length;i++)
            {
                string entry=(i+1).ToString(CultureInfo.InvariantCulture)+" · "+columns.Names[i];
                timeCol.Items.Add(entry);valueCol.Items.Add(entry);
            }
            if(previous!=null&&previous.Layout.Witness==catalog.Witness)
            {timeCol.SelectedIndex=previous.Time-1;valueCol.SelectedIndex=previous.Value-1;}
            message.Text=T("Pick two distinct columns. A cell offset overrides the explicit fallback.",
                "选择两个不同的列。单元格自带的时区优先于缺省值。");
        }
        catch(OperationCanceledException){}
        catch(Exception ex){if(!IsDisposed&&!token.IsCancellationRequested)message.Text=ex.GetBaseException().Message;}
        finally
        {
            if(active==token)active=null;
            token.Dispose();
            if(!IsDisposed)RefreshChoice();
        }
    }
}
