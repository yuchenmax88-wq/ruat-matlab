using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private T MappedTestControl<T>(MappedTableDialog dialog,Func<T,bool> select) where T:Control
    {
        return dialog.Controls.OfType<TableLayoutPanel>().SelectMany(p=>p.Controls.Cast<Control>()
            .Concat(p.Controls.OfType<FlowLayoutPanel>().SelectMany(q=>q.Controls.Cast<Control>())))
            .OfType<T>().Single(select);
    }

    private async Task<MappedTableOptions> InspectDialogForTest(string path,Action<bool,string> test)
    {
        using(var dialog=new MappedTableDialog(false,path,null,InspectMappedColumns){Opacity=0})
        {
            dialog.Show(this);
            var inspect=MappedTestControl<Button>(dialog,c=>c.Text=="Inspect columns");
            var apply=MappedTestControl<Button>(dialog,c=>c.Text=="Plot mapped data");
            test(inspect.Enabled&&!apply.Enabled,"No uninspected mapping is allowed.");
            inspect.PerformClick();
            var time=MappedTestControl<ComboBox>(dialog,c=>c.AccessibleName=="Time column");
            var value=MappedTestControl<ComboBox>(dialog,c=>c.AccessibleName=="Measurement column");
            for(int i=0;i<300&&time.Items.Count==0&&!inspect.Enabled;i++)await Task.Delay(20);
            test(time.Items.Count==3&&value.Items.Count==3&&time.Items[2].ToString().Contains("When \"local\"")&&
                value.Items[1].ToString().Contains("读数"),"The actual dialog list must come from Rust's decoded headings.");
            time.SelectedIndex=2;value.SelectedIndex=2;
            MappedTestControl<ComboBox>(dialog,c=>c.AccessibleName=="Time basis").SelectedIndex=1;
            MappedTestControl<TextBox>(dialog,c=>c.AccessibleName=="Declared reading unit").Text="degC";
            test(!apply.Enabled,"Dialog must refuse selecting the same field twice.");
            value.SelectedIndex=1;
            MappedTestControl<CheckBox>(dialog,c=>c.Text=="Supply a default for offset-less timestamps").Checked=true;
            var zone=MappedTestControl<TextBox>(dialog,c=>c.AccessibleName=="Default offset (e.g. +08:00)");
            zone.Text="+25:00";test(!apply.Enabled,"Invalid offset is blocked in the native form.");
            zone.Text="Z";
            test(apply.Enabled,"Explicit selected mapping must be actionable.");
            apply.PerformClick();dialog.Hide();
            var result=dialog.Options;
            test(result!=null&&result.Time==3&&result.Value==2&&result.Axis=="timestamp"&&result.Zone=="Z",
                "Use the actual native controls, not a guessed option.");
            return result;
        }
    }

    internal void SelfTestMapped(string fixtures,string aFile,string bFile,string evidence)
    {
        Opacity=0;ShowInTaskbar=false;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            Func<string,string> at=n=>Path.Combine(fixtures,n);
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);checks++;};
            try
            {
                resultPages.SelectedTab=sciencePage;
                test(scienceMapped.Enabled&&await OpenProject(aFile,null,false),"Open bench A and see mapped-table action.");
                var a=Active;string quoted=at("测次 & 读数.csv");
                var mapped=await InspectDialogForTest(quoted,test);
                scienceStart.Text="2026-12-15T08:00:00+08:00";scienceEnd.Text="2026-12-15T00:00:01Z";scienceBins.Value=4;
                await LoadScienceFile(quoted,null,mapped);
                var snap=a.Science.View;
                test(snap!=null&&snap.Mapping!=null&&snap.Mapping.TimeName=="When \"local\""&&snap.Mapping.ValueName=="读数"&&
                    snap.Utc&&snap.Rows==4&&snap.First==1797292800&&snap.Last==1797292801&&scienceStatus.Text.Contains("Mapped time #3"),
                    "Mapped UI must display exact UTC time basis and selected source columns.");
                test(sciencePlot.Trace.Valid==3&&sciencePlot.Trace.Missing==1&&sciencePlot.Trace.Points.Count==3&&
                    BitConverter.DoubleToInt64Bits(sciencePlot.Trace.Points[1].Data.Value)==BitConverter.DoubleToInt64Bits(-2e-35)&&
                    sciencePlot.Trace.Points[1].Data.Time==1797292800.75&&!ScienceLine(sciencePlot.Trace,1797292800,1797292800.75),
                    "Missing data breaks the mapped chart, tiny values and true clock bits are kept.");
                test(sciencePlot.PointCaption(1).Contains("00:00:00.750000Z")&&scienceChannel.Text.Contains("读数")&&
                    scienceChannel.Text.Contains("degC")&&sciencePng.Enabled&&scienceSvg.Enabled,
                    "The plotted column is named and can export with actual UTC/unit.");
                using(var image=new Bitmap(sciencePlot.Width,sciencePlot.Height))
                {
                    sciencePlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    var r=sciencePlot.PaintedPlotBounds;
                    test(!r.IsEmpty&&FindColor(image,new Rectangle(r.Left-2,r.Top-2,r.Width+4,r.Height+4),palette.Plot,4,1),
                        "The actual mapped trace must paint real samples.");
                }
                var imagePath=at("mapped.svg");
                using(var export=new FiberPngRequest(a,FreezeFiberPng(a),true))
                    test(await SaveFiberPng(export,imagePath)&&File.Exists(imagePath),"Mapped trace exports through the real no-clobber path.");
                var pending=LoadScienceFile(at("changed.csv"),null,mapped);
                await pending;
                test(a.Science.View==snap&&scienceStatus.Text.Contains("column layout changed"),"A changed heading cannot silently redirect a mapped column.");
                await LoadScienceFile(at("malformed-late.csv"),null,mapped);
                test(a.Science.View==snap&&scienceStatus.Text.Contains("line 3")&&scienceStatus.Text.Contains("single-line"),
                    "A malformed later quoted line cannot replace a verified snapshot.");
                await LoadScienceFile(at("bad-utf8.csv"),null,mapped);
                test(a.Science.View==snap&&scienceStatus.Text.Contains("expected UTF-8"),"Late invalid UTF-8 is not a partial success.");
                bool duplicate=false;try{await InspectMappedColumns(at("duplicate.csv"),"comma",true,CancellationToken.None);}
                catch(InvalidDataException ex){duplicate=ex.Message.Contains("duplicate")&&ex.Message.Contains("field 2");}
                test(duplicate,"The native header inspection must reject ambiguous case-only names with the actual field.");
                bool tooWide=false;try{await InspectMappedColumns(at("wide.csv"),"comma",true,CancellationToken.None);}
                catch(InvalidDataException ex){tooWide=ex.Message.Contains("64 fields");}
                test(tooWide,"Source-width limit must be checked before populating native selectors.");
                test(await OpenProject(bFile,null,false),"Open isolated benchmark B.");
                var b=Active;
                test(b.Science.View==null&&!scienceSvg.Enabled,"A second tab cannot use the first tab's mapped data.");
                documentTabs.SelectedTab=a.Page;
                var late=LoadScienceFile(quoted,null,mapped);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                await late;
                test(a.Science.View==snap&&b.Science.View==null,"Switching away and back invalidates an in-flight read.");
                late=LoadScienceFile(quoted,null,mapped);scienceCancel.PerformClick();await late;
                test(a.Science.View==snap,"Explicit cancel leaves prior mapped data unchanged.");
                late=LoadScienceFile(quoted,null,mapped);
                source.AppendText(Environment.NewLine+"# synthetic revision");
                await late;
                test(a.Science.View==snap,"Changing the actual draft revision invalidates a mapped read.");

                documentTabs.SelectedTab=b.Page;
                var tab=at("独立制表符.txt");
                var layout=await InspectMappedColumns(tab,"tab",false,CancellationToken.None);
                test(layout.Names.SequenceEqual(new[]{"Column 1","Column 2","Column 3"}),"Headerless names must be physical positions.");
                var numeric=new MappedTableOptions("tab",false,2,1,"V","seconds","none",layout);
                await LoadScienceFile(tab,null,numeric);
                var tabSnap=b.Science.View;
                test(tabSnap!=null&&!tabSnap.Utc&&tabSnap.Mapping.Delimiter=="tab"&&!tabSnap.Mapping.Header&&
                    tabSnap.Rows==3&&tabSnap.First==1&&tabSnap.Last==5&&tabSnap.Series[0].Name=="Column 1"&&
                    tabSnap.Series[0].Valid==2&&tabSnap.Series[0].Missing==1,
                    "A headerless TXT includes the physical first record and the selected measurement only.");
                scienceReload.PerformClick();await WaitForScience();
                test(b.Science.View!=tabSnap&&b.Science.View.Mapping.Delimiter=="tab","Read/replot must reuse the explicit mapping.");
                var afterReload=b.Science.View;
                await LoadScienceFile(tab);
                test(b.Science.View==afterReload,"The ordinary CSV entry cannot silently interpret a TXT mapping.");
                var illegal=new MappedTableOptions("tab",false,2,1,"nonsense-unit","seconds","none",layout);
                await LoadScienceFile(tab,null,illegal);
                test(b.Science.View==afterReload&&scienceStatus.Text.Contains("recognized unit"),"Rust rejects unsupported units and preserves the verified prior plot.");

                await LoadScienceFile(at("canonical.csv"));
                test(b.Science.View!=null&&b.Science.View.Mapping==null&&b.Science.View.Legacy==null&&b.Science.View.Rows==4,
                    "Narrow standard CSV remains its own unmodified input path.");
                test(a.Science.View==snap,"None of B's checks may replace A's immutable mapping.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,error??("PASS native mapped table checks: "+checks));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
