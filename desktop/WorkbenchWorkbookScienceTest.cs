using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using RuAT.Xlsx;

internal sealed partial class Workbench
{
    private static WorkbookPlotOptions TestWorkbookOptions(string file,bool serial=false,string zone=null,string range="C5:F8")
    {
        var catalog=new WorkbookCatalog(file,CancellationToken.None);
        return new WorkbookPlotOptions(catalog,"测温 & 实验",range,"F","C","degC",serial,zone);
    }

    private static object WorkbookEvidence(SciencePreview view)
    {
        return new {rows=view.Rows,unit=view.Series[0].Unit,utc=view.Utc,auto=view.Automatic,
            first=NarrowPlotExport.Bits(view.First),last=NarrowPlotExport.Bits(view.Last),
            start=NarrowPlotExport.Bits(view.Start),end=NarrowPlotExport.Bits(view.End),
            valid=view.Series[0].Valid,missing=view.Series[0].Missing,mean=NarrowPlotExport.Bits(view.Series[0].Mean),
            envelope=view.Series[0].Bins.Select(b=>new {valid=b.Valid,missing=b.Missing,min=NarrowPlotExport.Data(b.Minimum),max=NarrowPlotExport.Data(b.Maximum)}).ToArray(),
            workbook=view.Workbook.Provenance()};
    }

    private async Task<WorkbookPlotOptions> CheckWorkbookDialog(string file,Action<bool,string> test)
    {
        using(var selector=new WorkbookScienceDialog(false,file){Opacity=0})
        {
            selector.Show(this);
            var grid=selector.Controls.OfType<TableLayoutPanel>().Single();
            var sheet=(ComboBox)grid.Controls["workbook-sheet"];
            var mode=(ComboBox)grid.Controls["workbook-mode"];
            var apply=grid.Controls.OfType<FlowLayoutPanel>().Single().Controls["workbook-apply"];
            test(!apply.Enabled&&!sheet.Enabled,"No automatic worksheet/axis selection is allowed.");
            await selector.ListSheets();
            test(sheet.Items.Cast<string>().SequenceEqual(new[]{"Ignore","测温 & 实验"})&&sheet.SelectedIndex==-1&&!apply.Enabled,
                "Show the actual ordered worksheet names, with no selected default.");
            sheet.SelectedIndex=1;
            ((TextBox)grid.Controls["workbook-range"]).Text="C5:F8";
            ((TextBox)grid.Controls["workbook-time"]).Text="F";
            ((TextBox)grid.Controls["workbook-value"]).Text="F";
            ((TextBox)grid.Controls["workbook-unit"]).Text="degC";
            mode.SelectedIndex=0;
            test(!apply.Enabled,"The same source column cannot be time and reading.");
            ((TextBox)grid.Controls["workbook-value"]).Text="C";
            mode.SelectedIndex=1;
            test(!apply.Enabled,"Serial day input cannot guess a timezone.");
            ((TextBox)grid.Controls["workbook-zone"]).Text="+14:01";
            test(!apply.Enabled,"Out-of-range offset must not enable import.");
            ((TextBox)grid.Controls["workbook-zone"]).Text="+08:00";
            test(apply.Enabled,"Explicit serial date and fixed offset are supported.");
            mode.SelectedIndex=0;
            test(apply.Enabled&&!grid.Controls["workbook-zone"].Enabled,"Numeric seconds deliberately have no timezone.");
            ((Button)apply).PerformClick();
            test(selector.Options!=null&&selector.Options.Sheet=="测温 & 实验"&&selector.Options.TimeIndex==6&&
                selector.Options.ValueIndex==3&&selector.Options.Zone==null,"Actual dialog produces the exact chosen worksheet mapping.");
            selector.Hide();return selector.Options;
        }
    }

    internal void SelfTestXlsx(string folder,string aPath,string bPath,string result)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1290,880);
        Shown+=async(s,e)=>{
            int count=0,exit=2;string failure=null;
            CultureInfo original=Thread.CurrentThread.CurrentCulture;
            var evidence=new Dictionary<string,object>(StringComparer.Ordinal);
            var loc=new Func<string,string>(name=>Path.Combine(folder,name));
            Action<bool,string> test=(ok,message)=>{if(!ok)throw new InvalidDataException(message);count++;};
            try
            {
                Thread.CurrentThread.CurrentCulture=CultureInfo.GetCultureInfo("fr-FR");
                test(await OpenProject(aPath,null,false),"Open the first synthetic graph.");
                var a=Active;resultPages.SelectedTab=sciencePage;
                test(scienceWorkbook.Visible&&scienceWorkbook.Enabled,"Native XLSX entry is visible.");
                scienceBins.Value=4;
                var selected=await CheckWorkbookDialog(loc("输入 & 测温.xlsx"),test);
                await LoadScienceFile(selected.Catalog.File,null,null,selected);
                var v=a.Science.View;
                test(v!=null&&v.Workbook!=null&&!v.Utc&&v.Rows==4&&v.Series[0].Valid==3&&v.Series[0].Missing==1&&v.Last==7,
                    "Blank readout remains missing, with actual ordered seconds from physical column F.");
                test(scienceStatus.Text.Contains("测温 & 实验")&&scienceStatus.Text.Contains("range C5:F8")&&scienceStatus.Text.Contains("reading C")&&
                    scienceStatus.Text.Contains("Selected range:")&&!scienceStatus.Text.Contains("File mean:"),
                    "Source sheet, inclusive physical coordinates and chosen columns remain visibly available.");
                test(v.Series[0].Bins.Any(z=>z.Minimum!=null&&z.Minimum.Value==-2e-35),"Tiny nonzero reading must survive the pipe and CLR.");
                using(var image=new Bitmap(sciencePlot.Width,sciencePlot.Height))
                {
                    sciencePlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    test(!sciencePlot.PaintedPlotBounds.IsEmpty&&sciencePlot.Trace.Points.Count==3&&sciencePlot.Trace.Gaps.Count==1,
                        "Actual WinForms painting uses the real Rust series and missing lane.");
                }
                evidence["numeric"]=WorkbookEvidence(v);
                using(var export=new FiberPngRequest(a,FreezeFiberPng(a),true))
                    test(await SaveFiberPng(export,loc("workbook.svg")),"Export from the workbook snapshot through the native entry point.");
                scienceStart.Text="2";scienceEnd.Text="7";
                await LoadScienceFile(selected.Catalog.File,null,null,selected);
                var clipped=a.Science.View;
                test(clipped.Workbook!=null&&!clipped.Automatic&&clipped.Start==2&&clipped.End==7,
                    "Spreadsheet data uses the existing bounded time-window kernel.");
                evidence["window"]=WorkbookEvidence(clipped);
                scienceStart.Text="";scienceEnd.Text="";
                foreach(string name in new[]{"1900","1904","leap-edge"})
                {
                    var dated=TestWorkbookOptions(loc(name+".xlsx"),true,"+08:00");
                    await LoadScienceFile(dated.Catalog.File,null,null,dated);
                    var resultView=a.Science.View;
                    test(resultView!=clipped&&resultView.Utc&&resultView.Workbook.Options.Catalog.Date1904==(name=="1904"),
                        "Explicit serial interpretation and workbook date system must reach Rust UTC correctly: "+name);
                    evidence[name]=WorkbookEvidence(resultView);
                }
                var previous=a.Science.View;
                foreach(var k in new[]{new[]{"serial60","1900-02-29"},new[]{"formula-cache","formula cell"},new[]{"formula-empty","formula cell"},
                    new[]{"no-time","missing time cell"},new[]{"text","not numeric"},new[]{"merged","Merged cells"},new[]{"decoded-limit","oversized XLSX part"},
                    new[]{"duplicate-cell","addresses must match"}})
                {
                    var spec=TestWorkbookOptions(loc(k[0]+".xlsx"),k[0]=="serial60",k[0]=="serial60"?"Z":null);
                    await LoadScienceFile(spec.Catalog.File,null,null,spec);
                    test(a.Science.View==previous&&scienceStatus.Text.Contains(k[1]),"Bad source must not replace the last valid frozen result: "+k[0]+" "+scienceStatus.Text);
                }
                var unknownUnit=new WorkbookPlotOptions(selected.Catalog,selected.Sheet,"C5:F8","F","C","not_a_unit".Replace("_",""),false,null);
                await LoadScienceFile(selected.Catalog.File,null,null,unknownUnit);
                test(a.Science.View==previous&&scienceStatus.Text.Contains("XLSX not loaded"),"Only the Rust kernel validates the enacted physical unit.");
                var badNumber=TestWorkbookOptions(loc("overflow.xlsx"));
                await LoadScienceFile(badNumber.Catalog.File,null,null,badNumber);
                test(a.Science.View==previous&&scienceStatus.Text.Contains("C6:")&&scienceStatus.Text.Contains("expected finite"),
                    "Overflow is rejected at the verified workbook address.");
                var underflow=TestWorkbookOptions(loc("underflow.xlsx"));
                await LoadScienceFile(underflow.Catalog.File,null,null,underflow);
                test(a.Science.View==previous&&scienceStatus.Text.Contains("C6:")&&scienceStatus.Text.Contains("underflows"),
                    "A nonzero reading that rounds to zero is rejected with the actual cell address.");
                foreach(var k in new[]{new[]{"archive-limit","32 MiB"},new[]{"directory-limit","oversized XLSX directory"},
                    new[]{"external","External workbook"},new[]{"dtd","DTD"},new[]{"macro","Macro-enabled"}})
                {
                    string msg=null;
                    try{new WorkbookCatalog(loc(k[0]+".xlsx"),CancellationToken.None);}
                    catch(Exception ex){msg=ex.GetBaseException().Message;}
                    test(msg!=null&&msg.IndexOf(k[1],StringComparison.OrdinalIgnoreCase)>=0,"Inspect must reject bounded/unsupported "+k[0]+": "+msg);
                }
                string rangeError=null;
                try{TestWorkbookOptions(loc("输入 & 测温.xlsx"),false,null,"C5:F5000");}
                catch(InvalidDataException ex){rangeError=ex.Message;}
                test(rangeError!=null&&rangeError.Contains("4096"),"Range rows are bounded before any grid allocation.");
                var max=TestWorkbookOptions(loc("boundary.xlsx"),false,null,"C5:F4100");
                scienceBins.Value=256;
                await LoadScienceFile(max.Catalog.File,null,null,max);
                var full=a.Science.View;
                test(full!=previous&&full.Rows==4096&&full.Series[0].Valid==4096&&full.Bins==256,
                    "The exact supported selected-row and displayed bin limits keep every source record as counts.");
                evidence["boundary"]=WorkbookEvidence(full);
                scienceBins.Value=4;
                var edited=TestWorkbookOptions(loc("changed.xlsx"));
                File.Copy(loc("1900.xlsx"),edited.Catalog.File,true); // deliberately replaced synthetic test copy only
                await LoadScienceFile(edited.Catalog.File,null,null,edited);
                test(a.Science.View==full&&scienceStatus.Text.Contains("changed after worksheet inspection"),
                    "Workbook content witness must reject new bytes under the same pathname.");
                var stale=LoadScienceFile(selected.Catalog.File,null,null,selected);
                scienceCancel.PerformClick();await stale;
                test(a.Science.View==full&&scienceStatus.Text.Contains("canceled"),"Explicit Cancel rejects a pending worksheet read.");
                test(await OpenProject(bPath,null,false),"Open the second synthetic graph.");
                var b=Active;documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=sciencePage;
                var crossTab=LoadScienceFile(selected.Catalog.File,null,null,selected);
                documentTabs.SelectedTab=b.Page;await crossTab;
                test(b.Science.View==null&&a.Science.View==full,"Tab switch isolates late workbook results.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=sciencePage;
                var pane=LoadScienceFile(selected.Catalog.File,null,null,selected);
                resultPages.SelectedIndex=0;resultPages.SelectedTab=sciencePage;await pane;
                test(a.Science.View==full,"Leaving and returning to the plot pane must not revalidate a canceled read.");
                var revision=LoadScienceFile(selected.Catalog.File,null,null,selected);
                source.AppendText(Environment.NewLine+"# changed synthetic native source");
                await revision;
                test(a.Science.View==full,"Native draft edits reject a pending workbook result.");
                var closing=LoadScienceFile(selected.Catalog.File,null,null,selected);
                test(TryCloseTab(a,d=>Departure.Discard),"Close synthetic owner while workbook read is pending.");
                await closing;
                test(Active==b&&b.Science.View==null,"Close does not attach a worksheet result to another tab.");
                exit=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                Thread.CurrentThread.CurrentCulture=original;
                try{WriteHistoryEvidence(result,failure??("PASS native XLSX import assertions: "+count+"\n"+new JavaScriptSerializer().Serialize(evidence)));}
                catch{exit=2;}
                foreach(var tab in documents)tab.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
