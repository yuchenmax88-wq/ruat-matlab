using System;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly Button scienceProcess=new Button();
    private ScienceProjectClient rowProcessingClient;
    private DocumentTab processingOwner;
    private long processingEpoch;

    private sealed class ProcessingDialog : Form
    {
        private readonly ComboBox method=new ComboBox();
        private readonly TextBox start=new TextBox(),end=new TextBox(),gap=new TextBox();
        private readonly NumericUpDown width=new NumericUpDown();
        private readonly Label problem=new Label();
        internal bool Smooth {get{return method.SelectedIndex==1;}}
        internal double First,Last;
        internal double? Gap;
        internal int WidthSamples {get{return (int)width.Value;}}

        internal ProcessingDialog(bool chinese,double first,double last,int row,bool utc=true,string column=null)
        {
            Func<string,string,string> cap=(en,zh)=>chinese?zh:en;
            Text=column==null?cap("Analyze frozen physical row ","分析冻结物理行 ")+row.ToString(CultureInfo.InvariantCulture):
                cap("Analyze original column: ","分析原始列：")+column;
            Name="OriginalProcessingDialog";method.Name="OriginalProcessingMethod";
            StartPosition=FormStartPosition.CenterParent;
            FormBorderStyle=FormBorderStyle.FixedDialog;ShowInTaskbar=false;MaximizeBox=false;MinimizeBox=false;
            ClientSize=new System.Drawing.Size(470,250);
            var table=new TableLayoutPanel{Dock=DockStyle.Fill,ColumnCount=2,Padding=new Padding(8),RowCount=7};
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute,175));
            table.ColumnStyles.Add(new ColumnStyle(SizeType.Percent,100));
            method.DropDownStyle=ComboBoxStyle.DropDownList;method.Items.AddRange(new object[]{
                cap("Line fit summary","线性拟合摘要"),cap("Full-window mean","完整窗口均值")});
            method.SelectedIndex=0;method.SelectedIndexChanged+=(o,e)=>width.Enabled=Smooth;
            start.Text=first.ToString("R",CultureInfo.InvariantCulture);
            end.Text=last.ToString("R",CultureInfo.InvariantCulture);
            foreach(var box in new[]{start,end,gap})box.MaxLength=48;
            width.Minimum=3;width.Maximum=255;width.Increment=2;width.Value=3;width.Enabled=false;
            Add(table,0,cap("Method","方法"),method);
            Add(table,1,utc?cap("From [UTC Unix s], inclusive","起始 [UTC Unix 秒]"):cap("From [recorded s], inclusive","起始 [记录秒]"),start);
            Add(table,2,utc?cap("To [UTC Unix s], inclusive","结束 [UTC Unix 秒]"):cap("To [recorded s], inclusive","结束 [记录秒]"),end);
            Add(table,3,cap("Analysis gap [s]; blank=none","分析间隔 [秒]；留空不限"),gap);
            Add(table,4,cap("Odd window size (samples)","奇数窗口大小（样本数）"),width);
            problem.Text=cap("Only retained original observations; no display estimates.",
                "只纳入已保留的原始观测，不使用显示估值。");problem.Dock=DockStyle.Fill;problem.AutoSize=true;
            table.Controls.Add(problem,0,5);table.SetColumnSpan(problem,2);
            var footer=new FlowLayoutPanel{Dock=DockStyle.Fill,FlowDirection=FlowDirection.RightToLeft,AutoSize=true};
            var cancel=new Button{Text=cap("Cancel","取消"),DialogResult=DialogResult.Cancel,AutoSize=true};
            var ok=new Button{Name="OriginalProcessingCompute",Text=cap("Compute","计算"),AutoSize=true};
            ok.Click+=(o,e)=>{
                double a,b,g=0.0;bool useGap=!String.IsNullOrWhiteSpace(gap.Text);
                if(!ReadNumber(start.Text,out a)||!ReadNumber(end.Text,out b)||a>b||Double.IsInfinity(b-a)||
                    useGap&&(!ReadNumber(gap.Text,out g)||g<=0)||Smooth&&(WidthSamples&1)==0)
                {
                    problem.Text=cap("Use finite ordered times, a positive gap if supplied, and an odd window.",
                        "请输入有限且顺序正确的时间，分析间隔须为正，窗口须为奇数。");
                    return;
                }
                First=a;Last=b;Gap=useGap?(double?)g:null;DialogResult=DialogResult.OK;
            };
            footer.Controls.Add(cancel);footer.Controls.Add(ok);table.Controls.Add(footer,0,6);table.SetColumnSpan(footer,2);
            Controls.Add(table);AcceptButton=ok;CancelButton=cancel;
        }

        private static void Add(TableLayoutPanel table,int row,string name,Control control)
        {
            var label=new Label{Text=name,AutoSize=true,Anchor=AnchorStyles.Left};
            control.Dock=DockStyle.Top;table.Controls.Add(label,0,row);table.Controls.Add(control,1,row);
        }

        private static bool ReadNumber(string input,out double value)
        {
            if(!Double.TryParse(input,NumberStyles.Float,CultureInfo.InvariantCulture,out value)||
                Double.IsNaN(value)||Double.IsInfinity(value))return false;
            if(value==0.0)
                foreach(char c in input){if(c=='e'||c=='E')break;if(c>='1'&&c<='9')return false;}
            return true;
        }
    }

    private void InstallCaptureProcessing(FlowLayoutPanel commands)
    {
        scienceProcess.Name="AnalyzeFrozenRow";
        ButtonLabel(scienceProcess,"Analyze row…");
        scienceProcess.Visible=false;
        commands.Controls.Add(scienceProcess);
        commands.Controls.SetChildIndex(scienceProcess,2);
        Translate(scienceProcess,"Analyze row…","分析物理行…","Analyze one frozen original row","分析一条冻结原始行");
        scienceProcess.Click+=async(o,e)=>await ChooseCaptureProcessing();
    }

    private bool CaptureProcessingAvailable(DocumentTab doc)
    {
        var s=doc.Science;var view=s.View;
        return doc==Active&&doc.Archive!=null&&resultPages!=null&&resultPages.SelectedTab==sciencePage&&
            view!=null&&view.Legacy!=null&&view.Utc&&view.ArchiveCaptureDigest==doc.Archive.FigureCaptureDigest&&
            s.Channel>=0&&s.Channel<view.Series.Count&&view.Series[s.Channel].SourceRow.HasValue&&
            !ScienceCompareActive(doc)&&!ScienceSurfaceActive(s);
    }

    private bool HasProcessingMarkers(DocumentTab doc)
    {
        var state=doc.Science;
        return CaptureProcessingAvailable(doc)&&state.ProcessingSource==state.View&&
            state.Processing!=null&&state.Processing.Smooth.Length!=0;
    }

    private void RefreshCaptureProcessingControls(DocumentTab doc,bool editable)
    {
        scienceProcess.Visible=doc.Archive!=null;
        scienceProcess.Enabled=editable&&archiveStop==null&&CaptureProcessingAvailable(doc);
    }

    private void InvalidateCaptureProcessing(DocumentTab owner)
    {
        owner.Science.Processing=null;owner.Science.ProcessingSource=null;
        if(processingOwner==owner){processingEpoch++;CancelArchiveRead();}
    }

    private void PresentCaptureProcessing(DocumentTab doc)
    {
        var settings=doc.Science;
        bool valid=CaptureProcessingAvailable(doc)&&settings.ProcessingSource==settings.View;
        sciencePlot.SetCaptureProcessing(valid?settings.Processing:null);
    }

    private async Task ChooseCaptureProcessing()
    {
        var doc=Active;
        if(!CaptureProcessingAvailable(doc)||archiveStop!=null)return;
        var view=doc.Science.View;
        var channel=doc.Science.Channel;
        var archive=doc.Archive;
        var owner=ArchiveFocus(doc);
        using(var dialog=new ProcessingDialog(appearance.Chinese,view.First,view.Last,view.Series[channel].SourceRow.Value))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||!owner.Matches(ArchiveFocus(Active))||
                doc.Science.View!=view||doc.Science.Channel!=channel||doc.Archive!=archive||!CaptureProcessingAvailable(doc))return;
            await Ui(()=>ProcessCapturedRow(doc,dialog.Smooth,dialog.First,dialog.Last,dialog.Gap,dialog.WidthSamples),true);
        }
    }

    // This method is the sole post-confirmation action used by the native button.
    private async Task<CaptureProcessingFrame> ProcessCapturedRow(DocumentTab doc,bool smooth,double start,double end,double? gap,int width)
    {
        if(!CaptureProcessingAvailable(doc)||archiveStop!=null)return null;
        var snapshot=doc.Science.View;int index=doc.Science.Channel;
        int physicalRow=snapshot.Series[index].SourceRow.Value;
        var archive=doc.Archive;
        var owner=ArchiveFocus(doc);
        var nonce=Guid.NewGuid().ToString("N");
        long request=++processingEpoch;
        CaptureProcessingFrame applied=null;
        processingOwner=doc;
        doc.Science.Processing=null;doc.Science.ProcessingSource=null;
        PresentCaptureProcessing(doc);
        ScienceNote(doc,Caption("Reading original samples from the frozen row…","正在读取冻结物理行的原始观测…"));
        try
        {
            await WithArchiveReader(doc,true,async token=>{
                if(rowProcessingClient==null)rowProcessingClient=new ScienceProjectClient();
                var raw=await rowProcessingClient.ProcessOriginalRow(archive.Frozen,smooth,physicalRow,start,end,gap,width,nonce,token);
                var verified=await Task.Run(()=>CaptureProcessingFrame.Decode(raw,nonce,snapshot,index,smooth,start,end,gap,width),token);
                if(token.IsCancellationRequested||request!=processingEpoch||!owner.Matches(ArchiveFocus(Active))||
                    doc.Archive!=archive||doc.Science.View!=snapshot||doc.Science.Channel!=index||!CaptureProcessingAvailable(doc))return;
                doc.Science.Processing=verified;doc.Science.ProcessingSource=snapshot;
                applied=verified;
                PresentCaptureProcessing(doc);
                ScienceNote(doc,verified.Summary+(verified.Smooth.Length!=0?Caption(" Derived marks are separate; use the raw + smooth report to include them.","派生标记单独绘制；请用原值与平滑报告保存。"):""));
            });
        }
        finally
        {
            if(processingOwner==doc)processingOwner=null;
            if(!IsDisposed&&!Disposing&&doc==Active&&request==processingEpoch&&applied==null)
                ScienceNote(doc,Caption("No row-analysis result was applied.","没有接收任何物理行分析结果。"));
        }
        return applied;
    }
}
