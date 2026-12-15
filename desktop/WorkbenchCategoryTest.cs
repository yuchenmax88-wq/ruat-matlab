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
    private async Task<CategorySpec> TestChooseCategory(string input,Action<bool,string> test)
    {
        using(var d=new CategoryDialog(false,input,InspectMappedColumns){Opacity=0})
        {
            d.Show(this);
            var table=d.Controls.OfType<TableLayoutPanel>().Single();
            var col=(ComboBox)table.Controls["category-column"];
            var apply=(Button)table.Controls.OfType<FlowLayoutPanel>().Single().Controls["category-apply"];
            test(!apply.Enabled&&!col.Enabled,"Never guess category column.");
            await d.Inspect();
            test(col.SelectedIndex==-1&&col.Items.Cast<string>().SequenceEqual(new[]{"1 · 编号","2 · 标签, 原始"})&&!apply.Enabled,
                "Use real inspected quoted CJK headers; no column selected.");
            col.SelectedIndex=1;
            test(apply.Enabled,"Opt in to one explicit column.");
            apply.PerformClick();d.Hide();
            test(d.Spec!=null&&d.Spec.Name=="标签, 原始"&&d.Spec.Column==2,"Respect actual selected column.");
            return d.Spec;
        }
    }

    private async Task<CategorySpec> TestCategorySpec(string path,string delimiter="comma",bool header=true)
    {
        return new CategorySpec(delimiter,header,2,await InspectMappedColumns(path,delimiter,header,CancellationToken.None));
    }

    private static object CategoryEvidence(CategorySnapshot v)
    {
        return new {name=v.Spec.Name,column=v.Spec.Column,rows=v.Rows,counted=v.Counted,missing=v.Missing,
            categories=v.Counts.Select(c=>new {label=c.Label,count=c.Count,first_row=c.FirstRow}).ToArray()};
    }

    internal void SelfTestCategories(string folder,string aPath,string bPath,string result)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1320,850);
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string failure=null;
            var records=new Dictionary<string,object>(StringComparer.Ordinal);
            Func<string,string> at=f=>Path.Combine(folder,f);
            Action<bool,string> test=(ok,message)=>{if(!ok)throw new InvalidDataException(message);checks++;};
            try
            {
                test(await OpenProject(aPath,null,false),"Open first isolated synthetic project.");
                var a=Active;resultPages.SelectedTab=categoryPage;
                test(catOpen.Enabled&&!catReload.Enabled&&catPlot.View==null&&catList.Items.Count==0,"No invented category data.");
                string input=at("类别 & 来源.csv");
                var setting=await TestChooseCategory(input,test);
                await LoadCategory(input,setting);
                var v=catPlot.View;
                test(v!=null&&v.Rows==19&&v.Counted==16&&v.Missing==3&&v.Counts.Count==12,"Exact and complete row counts.");
                test(v.Counts.Take(4).Select(x=>x.Label).SequenceEqual(new[]{"冷,区","A","a","标签\"A"}),"Category order and case are distinct.");
                test(v.Counts[4].Label==" A "&&v.Counts[5].Label=="é"&&v.Counts[6].Label=="e\u0301"&&v.Counts[7].Label==" \u00a0",
                    "Whitespace and canonically equivalent Unicode are retained as entered.");
                test(v.Counts[8].Label=="0"&&v.Counts[9].Label=="00"&&v.Counts[10].Count==2&&v.Counts[11].Label=="𠮷",
                    "Do not parse text as a number, and preserve valid non-BMP text.");
                test(catStatus.Text.Contains("19 source rows = 16 counted + 3 missing")&&catStatus.Text.Contains("first-seen"),
                    "Actual status exposes conservation and order.");
                test(catList.Items.Count==12&&catList.Columns[1].Text=="Exact label"&&catList.AccessibleName.Contains("physical row"),
                    "Keyboard-accessible native category table.");
                test(catList.Items[6].SubItems[1].Text=="\"e\\u0301\""&&catList.Items[7].SubItems[1].Text=="\"\\u0020\\u00A0\""&&
                    catList.Items[11].SubItems[1].Text=="\"𠮷\"","Distinguishable display of invisible and supplementary text.");
                records["mixed"]=CategoryEvidence(v);
                using(var bitmap=new Bitmap(catPlot.Width,catPlot.Height))
                {
                    catPlot.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));
                    var frame=catPlot.Painted;
                    test(frame!=null&&frame.Box.Width>360&&frame.Box.Height>90,"Real GDI category viewport.");
                    var high=frame.Bar(0);var second=frame.Bar(1);var third=frame.Bar(2);
                    test(high.Width==second.Width&&high.Height==frame.Box.Height&&
                        Math.Abs(second.Height-frame.Box.Height*2d/3)<.001&&Math.Abs(third.Height-frame.Box.Height/3d)<.001,
                        "Uniform nominal categories; height proportional to exact counts 3, 2 and 1.");
                    var strong=new Rectangle((int)frame.Mid(0)-3,(int)high.Top+8,6,9);
                    var low=new Rectangle((int)frame.Mid(1)-3,(int)high.Top+8,6,9);
                    var gap=new Rectangle((int)(high.Right+second.Left)/2-1,(int)frame.Box.Bottom-18,2,4);
                    test(FindColor(bitmap,strong,catPlot.BarInk,1,1)&&!FindColor(bitmap,low,catPlot.BarInk,1,1)&&
                        !FindColor(bitmap,gap,catPlot.BarInk,1,1),"Painted colors show unequal counts and gap between categories.");
                    var p=new Point((int)frame.Mid(3),frame.Box.Top+10);
                    HistoryTestMessage(catPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(p));
                    test(catCursor.Text.Contains("标签")&&catCursor.Text.Contains("physical row 6, column 2")&&catList.SelectedIndices[0]==3,
                        "Real mouse hit selects category and source evidence, synced to list.");
                    HistoryTestMessage(catPlot.Handle,0x0100,new IntPtr((int)Keys.End),new IntPtr(1));
                    test(catCursor.Text.Contains("𠮷")&&catList.SelectedIndices[0]==11,"End navigates to the actual last category.");
                    HistoryTestMessage(catPlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                    test(catCursor.Text.Contains("count 2")&&catList.SelectedIndices[0]==10,"Left navigates the existing nominal order.");
                    catList.Focus();catList.Items[4].Selected=true;
                    test(catCursor.Text.Contains("\\u0020A\\u0020")&&a.Science.Category.Selected==4,
                        "Native table also selects an exact whole label without changing its source.");
                }
                test(await OpenProject(bPath,null,false),"Open second isolated project.");
                var b=Active;
                test(catPlot.View==null&&catList.Items.Count==0&&b.Science.Category.View==null,"No cross-tab category or label leak.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=categoryPage;
                test(catPlot.View==v&&a.Science.Category.Selected==4&&catList.SelectedIndices[0]==4,"Restore owner and selection on return.");
                var running=LoadCategory(input,setting);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;await running;
                test(catPlot.View==v&&b.Science.Category.View==null,"Tab round-trip cannot revive late category counts.");
                running=LoadCategory(input,setting);
                resultPages.SelectedTab=histogramPage;resultPages.SelectedTab=categoryPage;await running;
                test(catPlot.View==v,"Changing result pages cancels instead of applying a late category chart.");
                running=LoadCategory(input,setting);catCancel.PerformClick();await running;
                test(catPlot.View==v&&catStatus.Text.Contains("canceled"),"Explicit cancel preserves verified result.");
                running=LoadCategory(input,setting);
                source.AppendText(Environment.NewLine+"# new synthetic source revision");await running;
                test(catPlot.View==v,"Source edit/revision rejects late result.");
                await LoadCategory(at("changed.csv"),setting);
                test(catPlot.View==v&&catStatus.Text.Contains("layout changed"),"Witness rejects swapped headers; no old source confusion.");
                foreach(var pair in new[]{new[]{"too-many","32 labels"},new[]{"wide-label","96 UTF-8 bytes"},
                    new[]{"over-rows","100000 source data rows"},new[]{"malformed","quoting"}})
                {
                    var path=at(pair[0]+".csv");await LoadCategory(path,await TestCategorySpec(path));
                    test(catPlot.View==v&&catList.Items.Count==12&&catStatus.Text.Contains(pair[1]),"Failure retains chart: "+pair[0]);
                }
                await LoadCategory(at("over-bytes.csv"),setting);
                test(catPlot.View==v&&catStatus.Text.Contains("16 MiB"),"Input file byte bound is enforced.");

                foreach(var name in new[]{"header-only","all-blank","tab-no-header","limit"})
                {
                    bool tab=name=="tab-no-header";
                    var path=at(name+(tab?".tsv":".csv"));
                    await LoadCategory(path,await TestCategorySpec(path,tab?"tab":"comma",!tab));
                    var chart=catPlot.View;
                    test(chart!=null&&chart.Path==path&&catList.Items.Count==chart.Counts.Count,"Real paint source for "+name);
                    records[name]=CategoryEvidence(chart);
                    using(var bitmap=new Bitmap(catPlot.Width,catPlot.Height))
                    {
                        catPlot.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));
                        var frame=catPlot.Painted;
                        test(frame!=null&&frame.Box.Height>90,"GDI graphics render "+name);
                        if(name=="header-only"||name=="all-blank")
                            test(chart.Counts.Count==0&&!FindColor(bitmap,Rectangle.Inflate(frame.Box,-4,-4),catPlot.BarInk,1,1)&&
                                (name=="header-only"?chart.Rows==0&&catCursor.Text.Contains("zero data"):chart.Missing==3&&catCursor.Text.Contains("All source")),
                                "No invented bar, and zero rows distinct from all missing in native UI.");
                        else if(name=="tab-no-header")
                            test(chart.Counts[0].FirstRow==1&&chart.Counts[0].Label=="x\ty"&&chart.Counts[0].Count==2,
                                "Native no-header keeps the first record and a quoted delimiter.");
                        else
                            test(chart.Rows==100000&&chart.Counts.Count==32&&chart.Counts.All(x=>x.Count==3125)&&frame.Bar(31).Height==frame.Box.Height,
                                "Maximum 100000 rows by 32 labels without partial/truncated categories.");
                    }
                }
                var closing=LoadCategory(input,setting);
                test(TryCloseTab(a,d=>Departure.Discard),"Close owner while request in flight.");
                await closing;
                test(Active==b&&catPlot.View==null&&b.Science.Category.View==null,"Closed or canceled owner never leaks its result.");
                exit=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                try{WriteHistoryEvidence(result,failure??("PASS native category assertions: "+checks+"\n"+new JavaScriptSerializer().Serialize(records)));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
