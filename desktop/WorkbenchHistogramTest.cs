using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task<HistogramSpec> HistPicker(string input,Action<bool,string> test)
    {
        using(var d=new HistogramDialog(false,input,InspectMappedColumns){Opacity=0})
        {
            d.Show(this);
            var table=d.Controls.OfType<TableLayoutPanel>().Single();
            var col=(ComboBox)table.Controls["hist-column"];
            var apply=table.Controls.OfType<FlowLayoutPanel>().Single().Controls["hist-apply"];
            test(!apply.Enabled&&!col.Enabled,"Do not guess a column or interval before inspection.");
            await d.Inspect();
            test(col.SelectedIndex==-1&&col.Items.Cast<string>().SequenceEqual(new[]{"1 · 编号, 来源","2 · 电压 \"读数\""})&&!apply.Enabled,
                "Physical quoted UTF-8 headers inspected, no selection guessed.");
            col.SelectedIndex=1;
            ((TextBox)table.Controls["hist-unit"]).Text="V";
            ((TextBox)table.Controls["hist-low"]).Text="0";
            ((TextBox)table.Controls["hist-high"]).Text="4";
            test(!apply.Enabled,"A bin count must be provided deliberately.");
            ((TextBox)table.Controls["hist-bins"]).Text="257";
            test(!apply.Enabled,"Native picker does not enable a request above the bin budget.");
            ((TextBox)table.Controls["hist-bins"]).Text="4";
            test(apply.Enabled,"Explicit physical column, unit, interval and bin count.");
            ((Button)apply).PerformClick();d.Hide();
            test(d.Spec!=null&&d.Spec.Column==2&&d.Spec.Name=="电压 \"读数\""&&d.Spec.Bins==4&&d.Spec.Unit=="V",
                "Use the actual native dialog's chosen mapping.");
            return d.Spec;
        }
    }

    private async Task<HistogramSpec> HistSpec(string file,string low="0",string high="4",int bins=4,string delim="comma",bool header=true)
    {
        var cols=await InspectMappedColumns(file,delim,header,CancellationToken.None);
        return new HistogramSpec(delim,header,2,"V",low,high,bins,cols);
    }

    private static object HistEvidence(HistogramSnapshot h)
    {
        return new {name=h.Spec.Name,column=h.Spec.Column,unit=h.Spec.Unit,rows=h.Rows,missing=h.Missing,below=h.Below,
            above=h.Above,in_range=h.Inside,edges=h.Edges.Select(e=>NarrowPlotExport.Bits(e)).ToArray(),counts=h.Counts.ToArray()};
    }

    internal void SelfTestHistogram(string folder,string aPath,string bPath,string result)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1320,850);
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string failure=null;
            var records=new Dictionary<string,object>(StringComparer.Ordinal);
            var at=new Func<string,string>(f=>Path.Combine(folder,f));
            Action<bool,string> test=(ok,message)=>{if(!ok)throw new InvalidDataException(message);checks++;};
            try
            {
                test(await OpenProject(aPath,null,false),"Open the first synthetic project.");
                var a=Active;
                resultPages.SelectedTab=histogramPage;
                test(histOpen.Enabled&&!histReload.Enabled&&histPlot.View==null,"The native histogram opens without invented content.");
                string infile=at("实际 & 箱边界.csv");
                var choice=await HistPicker(infile,test);
                await LoadHistogram(infile,choice);
                var v=a.Science.Histogram.View;
                test(v!=null&&v.Counts.SequenceEqual(new[]{3,2,1,3})&&v.Rows==14&&v.Inside==9&&v.Below==2&&v.Above==1&&v.Missing==2,
                    "Count every raw row and partition missing, below, above and in-range exactly.");
                test(v.Edges.SequenceEqual(new[]{0d,1d,2d,3d,4d})&&histStatus.Text.Contains("14 source rows = 9 in bins + 2 missing + 2 below + 1 above"),
                    "Render the declared interval and reconciled totals from Rust.");
                records["exact"]=HistEvidence(v);
                using(var image=new Bitmap(histPlot.Width,histPlot.Height))
                {
                    histPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    var frame=histPlot.Painted;
                    test(frame!=null&&frame.Box.Width>400&&frame.Box.Height>100,"Actual WinForms painter has a real numeric plotting rectangle.");
                    RectangleF high=frame.Bar(0),shorter=frame.Bar(1);
                    test(high.Height==frame.Box.Height&&Math.Abs(shorter.Height-frame.Box.Height*2d/3)<.001,
                        "True bar heights are proportional to count 3 versus count 2, not densities or visible samples.");
                    var hiLoc=new Rectangle((int)(high.Left+high.Width/2)-5,(int)high.Top+12,10,10);
                    var lowLoc=new Rectangle((int)(shorter.Left+shorter.Width/2)-5,(int)high.Top+12,10,10);
                    test(FindColor(image,hiLoc,histPlot.BarInk,20,1)&&!FindColor(image,lowLoc,histPlot.BarInk,1,1),
                        "Actual painted pixels preserve the height difference.");
                    var last=frame.Bar(3);
                    var p=new Point((int)(last.Left+last.Width/2),frame.Box.Top+15);
                    HistoryTestMessage(histPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(p));
                    test(histCursor.Text.Contains("[3, 4] V")&&histCursor.Text.Contains("count 3"),
                        "Real mouse selection explicitly marks final upper edge as included.");
                    HistoryTestMessage(histPlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                    test(histCursor.Text.Contains("[2, 3) V")&&histCursor.Text.Contains("count 1"),
                        "Keyboard inspects a genuine half-open interior interval.");
                }
                test(await OpenProject(bPath,null,false),"Open a second synthetic project.");
                var b=Active;
                test(b.Science.Histogram.View==null&&histPlot.View==null,"The other tab never inherits this histogram.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=histogramPage;
                test(histPlot.View==v&&histCursor.Text.Contains("[2, 3)"),"Returning restores the owner's bin selection.");
                var late=LoadHistogram(infile,choice);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;await late;
                test(histPlot.View==v&&b.Science.Histogram.View==null,"Switching away and back cannot revive a late result.");
                var pane=LoadHistogram(infile,choice);
                resultPages.SelectedTab=sciencePage;resultPages.SelectedTab=histogramPage;await pane;
                test(histPlot.View==v,"Leaving the histogram pane cancels the in-flight snapshot.");
                var cancel=LoadHistogram(infile,choice);histCancel.PerformClick();await cancel;
                test(histPlot.View==v&&histStatus.Text.Contains("canceled"),"Cancel retains the old frozen histogram.");
                var revise=LoadHistogram(infile,choice);
                source.AppendText(Environment.NewLine+"# synthetic model edit while counting");await revise;
                test(histPlot.View==v,"Model revision cannot receive a late count result.");
                await LoadHistogram(at("changed.csv"),choice);
                test(histPlot.View==v&&histStatus.Text.Contains("layout changed"),"Stale inspected physical column mapping cannot be silently reused.");
                foreach(var spec in new[]{
                    new HistogramSpec("comma",true,2,"V","4","0",4,await InspectMappedColumns(infile,"comma",true,CancellationToken.None)),
                    await HistSpec(at("ulp.csv"),"1","1.0000000000000002",2)})
                {
                    string file=spec.Low=="4"?infile:at("ulp.csv");
                    await LoadHistogram(file,spec);
                    test(histPlot.View==v&&histStatus.Text.Contains(spec.Low=="4"?"finite lower":"collapse in binary64"),
                        "Reject invalid/reversed or indistinguishable bins, without changing the verified result.");
                }
                foreach(var pair in new[]{new[]{"bad","expected finite"},new[]{"underflow","underflows"},new[]{"over-rows","100000 source data rows"}})
                {
                    string f=at(pair[0]+".csv");await LoadHistogram(f,await HistSpec(f));
                    test(histPlot.View==v&&histStatus.Text.Contains(pair[1]),"Invalid "+pair[0]+" data must not publish a partial histogram.");
                }
                await LoadHistogram(at("over-bytes.csv"),choice);
                test(histPlot.View==v&&histStatus.Text.Contains("16 MiB"),"Reject input larger than the explicit byte limit.");

                foreach(string name in new[]{"ulp","constant","empty","outside","extreme","limit"})
                {
                    string f=at(name+(name=="constant"?".tsv":".csv"));
                    var config=name=="ulp"?await HistSpec(f,"1","1.0000000000000004",2):
                        name=="constant"?await HistSpec(f,"0","2",4,"tab",false):
                        name=="extreme"?await HistSpec(f,"-1.7976931348623157e308","1.7976931348623157e308",2):
                        name=="limit"?await HistSpec(f,"0","3",3):await HistSpec(f);
                    await LoadHistogram(f,config);
                    var hist=histPlot.View;
                    test(hist!=null&&hist.Path==f,"Load each real isolated table into the active histogram pane: "+name);
                    if(name=="ulp")
                        test(hist.Edges[1]==1.0000000000000002&&hist.Counts.SequenceEqual(new[]{1,2})&&hist.Below==1&&hist.Above==1,
                            "Distinguish consecutive representable edges and place the exact internal edge on its right.");
                    if(name=="limit")
                        test(hist.Rows==100000&&hist.Counts.SequenceEqual(new[]{25000,25000,50000}),"Exact row budget counts all values; inclusive upper edge reconciles.");
                    using(var bitmap=new Bitmap(histPlot.Width,histPlot.Height))
                    {
                        histPlot.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));
                        var frame=histPlot.Painted;
                        test(frame!=null&&frame.Box.Width>300,"The real count viewport paints: "+name);
                        if(name=="constant")
                            test(hist.Counts.SequenceEqual(new[]{0,0,3,0})&&hist.Spec.Name=="Column 2","Equal records stay in one correct bin; keep first no-header row.");
                        else if(name=="empty"||name=="outside")
                        {
                            test(hist.Inside==0&&hist.Maximum==0&&frame.Bar(0).Height==0&&
                                (name=="empty"?hist.Missing==3:hist.Missing==1&&hist.Below==1&&hist.Above==1),
                                "No false bars when nothing is in range; missing and real out-of-range values are distinct.");
                            var rect=Rectangle.Inflate(frame.Box,-5,-5);
                            test(!FindColor(bitmap,rect,histPlot.BarInk,1,2),"The painter puts no synthetic colored bar in a zero-count histogram.");
                        }
                        else if(name=="extreme")
                            test(hist.Edges[0]==-Double.MaxValue&&hist.Edges[1]==0&&hist.Edges[2]==Double.MaxValue&&
                                frame.Edge(1)==frame.Box.Left+frame.Box.Width/2f&&hist.Counts.SequenceEqual(new[]{2,3}),
                                "Opposite extreme finite coordinates yield a centered zero edge, without subtractive overflow.");
                    }
                    records[name]=HistEvidence(hist);
                }

                var closing=LoadHistogram(infile,choice);
                test(TryCloseTab(a,d=>Departure.Discard),"Close synthetic owner while count is pending.");
                await closing;
                test(Active==b&&histPlot.View==null&&b.Science.Histogram.View==null,"No late histogram may appear under a different tab.");
                exit=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                try{WriteHistoryEvidence(result,failure??("PASS native histogram assertions: "+checks+"\n"+new JavaScriptSerializer().Serialize(records)));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
