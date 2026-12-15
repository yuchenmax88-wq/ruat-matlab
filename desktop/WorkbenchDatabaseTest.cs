using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitForDatabaseUi()
    {
        for(int i=0;i<100&&busy;i++)await Task.Delay(100);
        if(busy)throw new TimeoutException("Native database inspection did not finish.");
    }

    internal void SelfTestDatabase(string first,string second,string noBindings,string legacy,string catalog,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async (sender,args)=>{
            int result=2,checks=0;
            string error=null;
            Action<bool,string> test=(ok,message)=>{
                if(!ok)throw new InvalidDataException(message);
                checks++;
            };
            try
            {
                var bytesA=File.ReadAllBytes(first);
                var bytesB=File.ReadAllBytes(second);
                await OpenProject(first,null,false);
                var a=Active;
                await OpenProject(second,null,false);
                var b=Active;
                documentTabs.SelectedTab=a.Page;
                resultPages.SelectedTab=databasePane;
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                var aPage=CurrentBindings(a);
                test(aPage!=null&&aPage.Origin=="locked"&&aPage.Total==5&&bindingList.Items.Count==5&&
                    a.RunReport==null&&bindingDetail.Text.Contains("Feed@2")&&
                    bindingDetail.Text.Contains("\u7535\u6e90\u6e05\u5355 rev-A")&&bindingDetail.Text.Contains("25 C stabilized"),
                    "Actual selected pinned input, exact source and conditions are available without running.");
                test(bindingDetail.Text.Contains("5 V")&&bindingDetail.Text.Contains("reviewed (notice)")&&
                    bindingDetail.Text.Contains("local check A-001")&&bindingDetail.Text.Contains("not independently verified"),
                    "Reviewed metadata with attached evidence is declaration only, not trust or model pass.");
                bindingList.Items[1].Selected=true;
                var pending=aPage.Items[1];
                test(pending.Alias=="R"&&pending.Input=="Stage.R"&&pending.Record=="Filter@7"&&
                    pending.Value=="1000"&&pending.Unit=="ohm"&&pending.Conditions=="25 C, small signal"&&
                    pending.Severity=="caution"&&bindingDetail.Text.Contains("pending (caution)")&&
                    aPage.Items.All(x=>x.Input!="Stage.Spare"),
                    "Exactly used device fields appear with pending caution; unused fields do not.");
                bindingList.Items[3].Selected=true;
                test(aPage.Items[3].Review=="demo"&&bindingDetail.Text.Contains("demo (notice)")&&
                    bindingDetail.Text.Contains("ideal resistive load"),"Demo status and stored conditions do not imply verified.");
                bindingList.Items[4].Selected=true;
                test(aPage.Items[4].Severity=="caution"&&bindingDetail.Text.Contains("Review evidence: missing")&&
                    bindingDetail.Text.Contains("unqualified note"),"Declared reviewed without evidence remains a visible caution.");

                await RunProject(null);
                var aWave=a.View;
                var vars=JsonView.List(aWave["channels"]);
                var vc=JsonView.Map(vars[0]);
                var samples=JsonView.List(vc["values"]);
                double actual=Convert.ToDouble(samples[samples.Count-1],CultureInfo.InvariantCulture);
                double expected=5.0*(1.0-Math.Exp(-0.005/(1002.0*1e-6)));
                test((string)vc["name"]=="Vc"&&Math.Abs(actual-expected)<2e-8&&CurrentBindings(a)==aPage,
                    "Locked equation still gives the independent RC final voltage; its inspection is untouched.");
                inspectBindings.PerformClick();
                documentTabs.SelectedTab=b.Page;
                test(a!=b&&bindingList.Items.Count==0&&b.StoredBindings==null,
                    "Switching mid-query immediately clears the other project's property pane.");
                await WaitForDatabaseUi();
                test(Active==b&&CurrentBindings(a)!=null&&b.StoredBindings==null&&bindingList.Items.Count==0&&a.View==aWave,
                    "A late A reply attaches only to A and doesn't modify simulation.");
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                var bFirst=CurrentBindings(b);
                test(bFirst.Total==40&&bFirst.Items.Count==32&&bFirst.Items[0].Record=="Feed@1"&&
                    bFirst.Items[0].Value=="12"&&bindingDetail.Text.Contains("40 C provisional")&&nextBindings.Enabled,
                    "B's first page contains its distinct pinned revision, value, conditions and only 32 uses.");
                nextBindings.PerformClick();
                await WaitForDatabaseUi();
                test(CurrentBindings(b).Offset==32&&bindingList.Items.Count==8&&CurrentBindings(b).Items[0].Alias=="Vx27"&&
                    !nextBindings.Enabled&&previousBindings.Enabled,"Final page carries only the remaining stable aliases.");
                previousBindings.PerformClick();
                await WaitForDatabaseUi();
                test(CurrentBindings(b).Offset==0&&bindingList.Items.Count==32,"Previous returns the exact bounded first page.");

                documentTabs.SelectedTab=a.Page;
                inspectBindings.PerformClick();
                long revision=a.Revision;
                var sourceBefore=a.Editor.Text;
                ReplaceForTabTest(a,"unqualified note","changed note");
                test(a.Dirty&&!inspectBindings.Enabled&&bindingList.Items.Count==0,"Unsaved source invalidates stored property results.");
                undoTabButton.PerformClick();
                await WaitForDatabaseUi();
                test(!a.Dirty&&a.Revision>revision&&sourceBefore==a.Editor.Text&&CurrentBindings(a)==null&&bindingList.Items.Count==0,
                    "Edit-then-Undo discards the stale reply despite equal source bytes.");
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                var copy=Path.Combine(Path.GetDirectoryName(evidence),"inspected.ruaw");
                await SaveProject(copy,false);
                test(!a.Dirty&&CurrentBindings(a)==null&&File.Exists(copy)&&a.Editor.Text==sourceBefore,
                    "Reopen starts a new inspection revision and preserves the exact locked model source.");
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                test(CurrentBindings(a).Items[0].Record=="Feed@2"&&CurrentBindings(a).Items[0].Source.Contains("rev-A"),
                    "Saved copy uses the same pinned revision and source, not a newer lookup.");

                documentTabs.SelectedTab=b.Page;
                inspectBindings.PerformClick();
                test(TryCloseTab(b,doc=>Departure.Cancel)&&Active==a,"A clean tab can close while inspecting its records.");
                await WaitForDatabaseUi();
                test(b.StoredBindings==null&&bindingDetail.Text.Contains("Feed@2"),"Closed tab's late reply cannot overwrite A.");

                await OpenProject(noBindings,null,false);
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                test(CurrentBindings(Active).Origin=="none"&&bindingList.Items.Count==0&&
                    bindingDetail.Text.Contains("no versioned database bindings"),"Signal graph absence is explicit, not invented data.");
                await OpenProject(legacy,catalog,false);
                inspectBindings.PerformClick();
                await WaitForDatabaseUi();
                var legacyPage=CurrentBindings(Active);
                test(legacyPage.Origin=="legacy-catalog"&&legacyPage.Items.Count==3&&legacyPage.Items[0].Record==null&&
                    legacyPage.Items[0].Conditions==null&&legacyPage.Items[0].Review==null&&
                    legacyPage.Items[0].Severity=="unknown"&&bindingDetail.Text.Contains("not stored (legacy Catalog)"),
                    "Legacy Catalog exposes actual simple values without a made-up revision, conditions or approval.");
                test(bytesA.SequenceEqual(File.ReadAllBytes(first))&&bytesB.SequenceEqual(File.ReadAllBytes(second)),
                    "Inspection and explicit copy never write either input.");
                result=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try
                {
                    using(var stream=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(stream,engine.Utf8))
                        writer.WriteLine(error??("PASS native database assertions: "+checks));
                }
                catch {result=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=result;Close();
            }
        };
    }
}

