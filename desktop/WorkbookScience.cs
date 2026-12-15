using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using RuAT.Xlsx;

internal sealed class WorkbookCatalog
{
    internal readonly string File,Digest;
    internal readonly bool Date1904;
    internal readonly string[] Sheets;
    internal WorkbookCatalog(string file,CancellationToken stop)
    {
        File=Package.LocalPath(file);
        using(var book=new Package(File,stop))
        {Digest=book.Digest;Date1904=book.Date1904;Sheets=(string[])book.Sheets.Clone();}
    }
}

internal sealed class WorkbookPlotOptions
{
    internal readonly WorkbookCatalog Catalog;
    internal readonly CellRange Range;
    internal readonly string Sheet,TimeColumn,ValueColumn,Unit,Zone;
    internal readonly int TimeIndex,ValueIndex;
    internal readonly bool Serial;
    internal readonly TimeSpan Offset;

    internal WorkbookPlotOptions(WorkbookCatalog catalog,string sheet,string range,string time,string value,
        string unit,bool serial,string zone)
    {
        if(catalog==null||!catalog.Sheets.Contains(sheet,StringComparer.Ordinal))
            throw Package.Bad("Select the exact worksheet from the inspected workbook.");
        Range=CellRange.Parse(range);
        TimeIndex=CellAddress.Col(time);ValueIndex=CellAddress.Col(value);
        if(TimeIndex==ValueIndex||!Range.HasColumn(TimeIndex)||!Range.HasColumn(ValueIndex))
            throw Package.Bad("Choose distinct time and reading columns inside the selected range.");
        if(String.IsNullOrWhiteSpace(unit)||unit.Length>96||!unit.All(UnitChar))
            throw Package.Bad("Declare an explicit RUAT unit, for example degC or V.");
        if(!serial&&!String.IsNullOrEmpty(zone))throw Package.Bad("Numeric seconds do not have a timezone.");
        Offset=serial?Package.Timezone(zone):TimeSpan.Zero;
        Catalog=catalog;Sheet=sheet;TimeColumn=time;ValueColumn=value;Unit=unit;Serial=serial;Zone=serial?zone:null;
    }

    private static bool UnitChar(char c)
    {
        // Only characters that cannot alter the canonical CSV measurement
        // header. The Rust Unit parser is authoritative for actual dimensions.
        return c>='a'&&c<='z'||c>='A'&&c<='Z'||c>='0'&&c<='9'||"µμΩ°*/^-".IndexOf(c)>=0;
    }
}

internal sealed class WorkbookProjection
{
    internal readonly WorkbookPlotOptions Options;
    internal readonly string Csv;
    internal readonly WorkbookOrigin Origin;
    internal readonly FrozenWorkbookSamples Original;
    internal readonly string OriginalRefusal;
    internal WorkbookProjection(WorkbookPlotOptions options,CancellationToken stop)
    {
        Options=options;
        string[,] grid;
        using(var workbook=new Package(options.Catalog.File,stop))
        {
            if(workbook.Digest!=options.Catalog.Digest)
                throw Package.Bad("Workbook bytes changed after worksheet inspection. Inspect again before importing.");
            grid=workbook.ReadGrid(options.Sheet,options.Range,new[]{options.TimeIndex,options.ValueIndex},false,null);
        }
        var csv=new StringBuilder();int missing=0;
        csv.Append(options.Serial?"timestamp,Reading[":"time_s,Reading[").Append(options.Unit).Append("]\n");
        for(int r=0;r<grid.GetLength(0);r++)
        {
            stop.ThrowIfCancellationRequested();
            string time=grid[r,0],reading=grid[r,1];
            string address=options.TimeColumn+(options.Range.First.Row+r).ToString(CultureInfo.InvariantCulture);
            if(time==null)throw Package.Bad(address+": missing time cell. No selected row is skipped.");
            if(options.Serial)
                try{time=Package.Date(time,options.Catalog.Date1904,options.Offset).ToString("yyyy-MM-dd'T'HH:mm:ss.ffffff'Z'",CultureInfo.InvariantCulture);}
                catch(InvalidDataException e){throw Package.Bad(address+": "+e.Message);}
            if(reading==null)missing++;
            csv.Append(time).Append(',').Append(reading).Append('\n');
        }
        Csv=csv.ToString();Origin=new WorkbookOrigin(options,missing);
        try{Original=new FrozenWorkbookSamples(options,grid,stop);}
        catch(InvalidDataException error){OriginalRefusal=error.Message;}
    }

    internal string Describe(string engineMessage)
    {
        var hit=Regex.Match(engineMessage,@"\Aline ([0-9]+), field ([12]): (.*)\z",RegexOptions.CultureInvariant,TimeSpan.FromMilliseconds(100));
        int line;
        if(!hit.Success||!Int32.TryParse(hit.Groups[1].Value,NumberStyles.None,CultureInfo.InvariantCulture,out line)||
            line<2||line>Options.Range.Rows+1)return engineMessage;
        var col=hit.Groups[2].Value=="1"?Options.TimeColumn:Options.ValueColumn;
        return col+(Options.Range.First.Row+line-2).ToString(CultureInfo.InvariantCulture)+": "+hit.Groups[3].Value;
    }

    internal bool Matches(SciencePreview result)
    {
        return result!=null&&result.Mapping==null&&result.Legacy==null&&result.Utc==Options.Serial&&
            result.Rows==Options.Range.Rows&&result.Series.Count==1&&result.Series[0].Name=="Reading"&&
            result.Series[0].Unit==Options.Unit&&result.Series[0].Missing==Origin.Missing;
    }
}

internal sealed class WorkbookOrigin
{
    internal readonly WorkbookPlotOptions Options;
    internal readonly int Missing;
    internal WorkbookOrigin(WorkbookPlotOptions options,int missing){Options=options;Missing=missing;}
    internal object Provenance()
    {
        return new {schema="ruat-xlsx-projection/1",source_sha256=Options.Catalog.Digest,worksheet=Options.Sheet,
            source_range=Options.Range.Text,source_row_first=Options.Range.First.Row,source_row_last=Options.Range.Last.Row,
            source_time_column=Options.TimeColumn,source_measurement_column=Options.ValueColumn,declared_unit=Options.Unit,
            workbook_date_system=Options.Catalog.Date1904?"1904":"1900",time_mode=Options.Serial?"excel_serial":"numeric_seconds",
            fixed_input_offset=Options.Zone,missing_measurement_cells=Missing,formula_policy="reject_selected_formulas",
            calendar_precision=Options.Serial?"microseconds, nearest even before analysis; plots use f64 UTC seconds":null};
    }
}

internal sealed class WorkbookScienceDialog:Form
{
    private readonly bool chinese;
    private readonly TextBox file=new TextBox(),range=new TextBox(),time=new TextBox(),value=new TextBox(),unit=new TextBox(),zone=new TextBox();
    private readonly ComboBox sheet=new ComboBox(),mode=new ComboBox();
    private readonly Label message=new Label();
    private readonly Button browse=new Button(),inspect=new Button(),apply=new Button();
    private CancellationTokenSource request;
    private WorkbookCatalog catalog;
    internal WorkbookPlotOptions Options {get;private set;}

    internal WorkbookScienceDialog(bool zh,string initial)
    {
        chinese=zh;Text=T("Import a numeric XLSX range","导入 XLSX 数值区域");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(720,468);MinimumSize=new Size(620,455);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        var grid=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12),ColumnCount=3,RowCount=11};
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,195));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,135));
        for(int i=0;i<9;i++)grid.RowStyles.Add(new RowStyle(SizeType.Absolute,32));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent,100));
        grid.RowStyles.Add(new RowStyle(SizeType.Absolute,36));
        file.ReadOnly=true;file.Text=initial??"";
        Field(grid,0,T("Plain local .xlsx","本机普通 .xlsx"),file,"workbook-file",false);
        browse.Name="workbook-browse";browse.Text=T("Choose file…","选择文件…");browse.Dock=DockStyle.Fill;grid.Controls.Add(browse,2,0);
        sheet.DropDownStyle=ComboBoxStyle.DropDownList;
        Field(grid,1,T("Actual worksheet","工作表"),sheet,"workbook-sheet",false);
        inspect.Name="workbook-inspect";inspect.Text=T("List worksheets","列出工作表");inspect.Dock=DockStyle.Fill;grid.Controls.Add(inspect,2,1);
        range.MaxLength=21;Field(grid,2,T("Inclusive range (C5:F8)","区域包含两端（C5:F8）"),range,"workbook-range");
        time.MaxLength=value.MaxLength=3;
        Field(grid,3,T("Time column (F)","时间列（F）"),time,"workbook-time");
        Field(grid,4,T("Reading column (C)","读数列（C）"),value,"workbook-value");
        unit.MaxLength=96;Field(grid,5,T("Declared reading unit","明确声明读数单位"),unit,"workbook-unit");
        mode.DropDownStyle=ComboBoxStyle.DropDownList;
        mode.Items.AddRange(new[]{T("Numeric seconds (not a date)","数值秒（不当作日期）"),T("Excel serial days (stored date system)","Excel 日期序列（使用工作簿日期系统）")});
        Field(grid,6,T("Explicit time basis","明确时间基准"),mode,"workbook-mode");
        zone.MaxLength=6;Field(grid,7,T("Fixed offset (Z or +08:00)","固定偏移（Z 或 +08:00）"),zone,"workbook-zone");
        var policy=new Label{Text=T("Use data rows only. No header, unit, formula or date format is inferred.",
            "只选数据行。不猜测表头、单位、公式或日期格式。"),Dock=DockStyle.Fill};
        grid.Controls.Add(policy,0,8);grid.SetColumnSpan(policy,3);
        message.Dock=DockStyle.Fill;message.Name="workbook-message";grid.Controls.Add(message,0,9);grid.SetColumnSpan(message,3);
        var footer=new FlowLayoutPanel{FlowDirection=FlowDirection.RightToLeft,WrapContents=false,Dock=DockStyle.Fill};
        var cancel=new Button{Text=T("Cancel","取消"),Width=90,DialogResult=DialogResult.Cancel};
        apply.Name="workbook-apply";apply.Text=T("Plot numeric cells","绘制所选数值");apply.Width=145;
        footer.Controls.AddRange(new Control[]{cancel,apply});grid.Controls.Add(footer,0,10);grid.SetColumnSpan(footer,3);
        Controls.Add(grid);AcceptButton=apply;CancelButton=cancel;
        browse.Click+=(s,e)=>{
            using(var open=new OpenFileDialog{Title=Text,Filter=T("Excel workbook (*.xlsx)|*.xlsx","Excel 工作簿 (*.xlsx)|*.xlsx"),
                CheckFileExists=true,Multiselect=false})
                if(open.ShowDialog(this)==DialogResult.OK){file.Text=open.FileName;ResetList();}
        };
        inspect.Click+=async(s,e)=>await ListSheets();
        foreach(var cell in new[]{range,time,value,unit,zone})cell.TextChanged+=(s,e)=>UpdateForm();
        sheet.SelectedIndexChanged+=(s,e)=>UpdateForm();
        mode.SelectedIndexChanged+=(s,e)=>UpdateForm();
        FormClosed+=(s,e)=>{if(request!=null)request.Cancel();};
        apply.Click+=(s,e)=>{var valid=Selection();if(valid!=null){Options=valid;DialogResult=DialogResult.OK;}};
        ResetList();
    }

    private string T(string a,string b){return chinese?b:a;}
    private static void Field(TableLayoutPanel grid,int row,string caption,Control field,string id,bool wide=true)
    {
        grid.Controls.Add(new Label{Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleLeft,Text=caption},0,row);
        field.Name=id;field.AccessibleName=caption;field.Dock=DockStyle.Fill;
        grid.Controls.Add(field,1,row);
        if(wide)grid.SetColumnSpan(field,2);
    }

    private WorkbookPlotOptions Selection()
    {
        if(request!=null||catalog==null||sheet.SelectedIndex<0||mode.SelectedIndex<0)return null;
        try{return new WorkbookPlotOptions(catalog,(string)sheet.SelectedItem,range.Text.Trim(),time.Text.Trim(),
            value.Text.Trim(),unit.Text.Trim(),mode.SelectedIndex==1,mode.SelectedIndex==1?zone.Text.Trim():null);}
        catch(InvalidDataException){return null;}
    }

    private void UpdateForm()
    {
        bool free=request==null,ready=free&&catalog!=null;
        browse.Enabled=free;inspect.Enabled=free&&!String.IsNullOrWhiteSpace(file.Text);
        sheet.Enabled=mode.Enabled=range.Enabled=time.Enabled=value.Enabled=unit.Enabled=ready;
        zone.Enabled=ready&&mode.SelectedIndex==1;
        apply.Enabled=Selection()!=null;
    }

    private void ResetList()
    {
        catalog=null;sheet.Items.Clear();UpdateForm();
        message.Text=T("Select a workbook and list its worksheets first. The source is opened read-only.",
            "先选择工作簿并列出工作表。原件只读。");
    }

    internal async Task ListSheets()
    {
        if(request!=null||String.IsNullOrWhiteSpace(file.Text))return;
        ResetList();var token=new CancellationTokenSource();request=token;UpdateForm();
        string path=file.Text;
        message.Text=T("Inspecting a bounded local workbook…","正在检查有界本机工作簿…");
        try
        {
            var found=await Task.Run(()=>new WorkbookCatalog(path,token.Token),token.Token);
            if(IsDisposed||token.IsCancellationRequested||request!=token)return;
            catalog=found;sheet.Items.AddRange(found.Sheets);
            message.Text=T("Stored date system: ","工作簿日期系统：")+(found.Date1904?"1904":"1900")+
                T(". Choose a worksheet and fill the explicit mapping. Blank readings are missing.",
                    "。选择工作表并填写显式映射。空白读数记为缺测。");
        }
        catch(OperationCanceledException){}
        catch(Exception error)
        {if(!IsDisposed&&!token.IsCancellationRequested)message.Text=error.GetBaseException().Message;}
        finally{if(request==token)request=null;token.Dispose();if(!IsDisposed)UpdateForm();}
    }
}

internal sealed partial class Workbench
{
    private readonly Button scienceWorkbook=new Button();

    private void SetupScienceWorkbook()
    {
        ButtonLabel(scienceWorkbook,"XLSX…");scienceWorkbook.Width=82;
        scienceWorkbook.Click+=async(s,e)=>await ChooseScienceWorkbook();
        Translate(scienceWorkbook,"XLSX…","Excel 工作簿…","Read explicit numeric worksheet cells without Excel",
            "无需启动 Excel，从指定工作表读取数值单元格");
    }

    private async Task ChooseScienceWorkbook()
    {
        if(busy||pendingScience!=null)return;
        var doc=Active;var settings=doc.Science;long rev=doc.Revision;
        using(var dialog=new WorkbookScienceDialog(appearance.Chinese,settings.ChosenXlsx==null?null:settings.ChosenFile))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||dialog.Options==null||doc!=Active||doc.Science!=settings||doc.Revision!=rev)return;
            RevealResultDock();resultPages.SelectedTab=sciencePage;
            await LoadScienceFile(dialog.Options.Catalog.File,null,null,dialog.Options);
        }
    }
}
