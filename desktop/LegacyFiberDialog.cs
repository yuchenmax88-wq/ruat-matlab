using System;
using System.Drawing;
using System.Windows.Forms;

internal sealed class LegacyFiberDialog : Form
{
    private readonly TextBox file=new TextBox(),first=new TextBox(),last=new TextBox(),zone=new TextBox(),
        unit=new TextBox(),minimum=new TextBox(),maximum=new TextBox(),gap=new TextBox();
    private readonly Label validation=new Label();
    private readonly bool chinese;
    internal string FileName {get{return file.Text;}}
    internal LegacyFiberOptions Options {get;private set;}

    private string T(string en,string zh){return chinese?zh:en;}
    private void Field(TableLayoutPanel grid, int row,TextBox input,string label,string value,int max=32)
    {
        var title=new Label{Text=label,Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleLeft};
        input.AccessibleName=label;input.Text=value;input.MaxLength=max;input.Dock=DockStyle.Fill;
        grid.Controls.Add(title,0,row);grid.Controls.Add(input,1,row);
        if(row!=0)grid.SetColumnSpan(input,2);
    }
    internal LegacyFiberDialog(bool zh,string path,LegacyFiberOptions previous)
    {
        chinese=zh;Text=T("Legacy optical fiber CSV","旧光纤宽表 CSV");
        StartPosition=FormStartPosition.CenterParent;AutoScaleMode=AutoScaleMode.Dpi;
        ClientSize=new Size(640,425);MinimumSize=new Size(550,400);
        ShowInTaskbar=false;MinimizeBox=false;MaximizeBox=false;
        var grid=new TableLayoutPanel{Dock=DockStyle.Fill,Padding=new Padding(12,8,12,3),RowCount=10,ColumnCount=3};
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,188));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
        grid.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,105));
        for(int i=0;i<8;i++)grid.RowStyles.Add(new RowStyle(SizeType.Absolute,28));
        grid.RowStyles.Add(new RowStyle(SizeType.Percent,100));grid.RowStyles.Add(new RowStyle(SizeType.Absolute,42));
        Field(grid,0,file,T("Local worksheet CSV","本机宽表 CSV"),path??"",32767);file.ReadOnly=true;
        Field(grid,1,first,T("First physical row (inclusive)","起始物理行（含）"),previous==null?"10":previous.First,5);
        Field(grid,2,last,T("Last physical row (inclusive)","结束物理行（含）"),previous==null?"68":previous.Last,5);
        Field(grid,3,zone,T("Default offset or source","缺省时区，或 source"),previous==null?"source":previous.Offset,12);
        Field(grid,4,unit,T("Declared reading unit","读数单位（必填）"),previous==null?"":previous.Unit,48);
        Field(grid,5,minimum,T("Suspect threshold min","阈值下限（可空）"),previous==null?"":previous.Minimum,40);
        Field(grid,6,maximum,T("Suspect threshold max","阈值上限（可空）"),previous==null?"":previous.Maximum,40);
        Field(grid,7,gap,T("Estimate max gap [s]","补点最大间隔 [s]（可空）"),previous==null?"":previous.Gap,40);
        var browse=new Button{Text=T("Choose CSV…","选择 CSV…"),Dock=DockStyle.Fill};
        grid.Controls.Add(browse,2,0);
        browse.Click+=(s,e)=>{
            using(var dialog=new OpenFileDialog{Title=T("Choose an authored legacy CSV","选择旧宽表 CSV"),
                Filter=T("Legacy CSV (*.csv)|*.csv","旧宽表 CSV (*.csv)|*.csv"),Multiselect=false,CheckFileExists=true})
            {
                if(dialog.ShowDialog(this)==DialogResult.OK)file.Text=dialog.FileName;
            }
        };
        validation.Dock=DockStyle.Fill;validation.Padding=new Padding(0,6,0,0);
        validation.Text=T("Rows are physical source rows, not cleaned row indices. Use source to require offsets in every timestamp, or enter a default like +08:00. An offset in a cell wins. If thresholds are blank nothing is flagged. If max gap is blank nothing is estimated.",
            "按源文件的实际物理行裁剪，不按清洗后行号。source 表示每个时间单元格必须自带时区；也可填写 +08:00 等缺省值，单元格自带值优先。阈值均空则不标异常，最大间隔留空则不补点。");
        grid.Controls.Add(validation,0,8);grid.SetColumnSpan(validation,3);
        var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,Padding=new Padding(0,4,0,0),WrapContents=false};
        var cancel=new Button{Text=T("Cancel","取消"),Width=88,Height=28,DialogResult=DialogResult.Cancel};
        var submit=new Button{Text=T("Read and plot","导入并绘图"),Width=115,Height=28};
        footer.Controls.Add(cancel);footer.Controls.Add(submit);
        grid.Controls.Add(footer,0,9);grid.SetColumnSpan(footer,3);
        Controls.Add(grid);CancelButton=cancel;AcceptButton=submit;
        submit.Click+=(s,e)=>{
            string min=minimum.Text.Trim(),max=maximum.Text.Trim();
            if(String.IsNullOrWhiteSpace(file.Text)||String.IsNullOrWhiteSpace(first.Text)||String.IsNullOrWhiteSpace(last.Text)||
                String.IsNullOrWhiteSpace(zone.Text)||String.IsNullOrWhiteSpace(unit.Text)||(min.Length==0)!=(max.Length==0))
            {
                validation.Text=T("Choose a CSV, fill both row limits, declare the offset setting and unit, and give both thresholds or neither.",
                    "请选择 CSV，填写两个物理行界限、时区选项和读数单位；如设置阈值，上下限都要填写。");
                return;
            }
            Options=new LegacyFiberOptions(first.Text.Trim(),last.Text.Trim(),zone.Text.Trim(),unit.Text.Trim(),min,max,gap.Text.Trim());
            DialogResult=DialogResult.OK;
        };
    }
}
