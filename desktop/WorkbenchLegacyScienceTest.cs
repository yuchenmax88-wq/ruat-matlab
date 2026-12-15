using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private void SelectLegacyRow(int row)
    {
        var view=Active.Science.View;
        int index=view.Series.FindIndex(s=>s.SourceRow==row);
        if(index<0)throw new InvalidDataException("Native legacy selector lacks physical row "+row);
        scienceChannel.SelectedIndex=index;
    }

    private async Task WaitForLegacyRead()
    {
        for(int i=0;i<300;i++)
        {
            if(pendingScience==null)return;
            await Task.Delay(20);
        }
        throw new TimeoutException("Native legacy data read did not finish.");
    }

    private static byte[] SourceHash(string file)
    {
        using(var hash=System.Security.Cryptography.SHA256.Create())
        using(var data=File.OpenRead(file))
            return hash.ComputeHash(data);
    }

    internal void SelfTestLegacyScience(string wide,string encoding,string timeline,string modelA,string modelB,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            var audit=new List<object>();
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);checks++;};
            try
            {
                var originals=new Dictionary<string,string>();
                foreach(string file in new[]{wide,encoding,timeline,modelA,modelB})originals[file]=Convert.ToBase64String(SourceHash(file));
                var raw=new LegacyFiberOptions("10","68","+08:00","degC","","","");
                var thresholds=new LegacyFiberOptions("10","68","+08:00","degC","0","100","");
                var estimates=new LegacyFiberOptions("10","68","+08:00","degC","0","100","6");
                resultPages.SelectedTab=sciencePage;
                test(Active==emptyDocument&&documents.Count==0,"Legacy fiber view should not require a model.");
                await LoadScienceFile(wide,raw);
                var standalone=Active.Science.View;
                test(standalone!=null&&standalone.Legacy!=null&&standalone.Utc&&standalone.Legacy.FirstRow==10&&
                    standalone.Legacy.LastRow==68&&standalone.Rows==4&&standalone.Series.Count==59&&scienceObservation.Items.Count==4,
                    "Native legacy view must show 59 actual source distances and four observations in UTC.");
                test(standalone.Series[0].SourceRow==68&&standalone.Series[0].Distance==16&&
                    standalone.Series[58].SourceRow==10&&standalone.Series[58].Distance==45,
                    "Sort sensors by measured distance without replacing their physical row IDs.");
                var obs=standalone.Legacy.Observations;
                test(obs[0].Label=="首测，原始"&&obs[0].Column==2&&obs[0].Date=="2026/12/14"&&
                    obs[0].Clock=="23:59:58"&&obs[0].Offset=="+08:00"&&obs[0].FromDefault&&
                    obs[1].Offset=="+08:00"&&!obs[1].FromDefault&&obs[2].Offset=="Z"&&!obs[2].FromDefault&&
                    obs[2].Time-obs[0].Time==5,
                    "Malformed date inference, offset overrides, or lost spreadsheet labels are not permitted.");
                SelectLegacyRow(20);scienceObservation.SelectedIndex=1;
                test(sciencePlot.Trace.Missing==1&&sciencePlot.Trace.Estimated==0&&
                    sciencePlot.Trace.LegacyGaps.Count==1&&sciencePlot.Trace.LegacyGaps[0]==obs[1].Time&&
                    scienceCursor.Text.Contains("missing original reading")&&scienceCursor.Text.Contains("row 20 col 3")&&
                    scienceCursor.Text.Contains("2026-12-14 16:00:00.000000Z"),
                    "A real source blank must be inspectable at its true observation time and column.");
                test(sciencePlot.Trace.Segments.Count==1&&ScienceLine(sciencePlot.Trace,obs[2].Time,obs[3].Time)&&
                    !ScienceLine(sciencePlot.Trace,obs[0].Time,obs[2].Time),
                    "A gap must break the line; no hidden synthesis of observations.");
                SelectLegacyRow(30);
                test(sciencePlot.Trace.Suspect==0&&sciencePlot.Trace.Points.Exists(p=>p.Mark==ScienceMark.Exact&&p.Data.Value==400),
                    "Without an explicit threshold the spike stays a raw observation, not an inferred anomaly.");

                test(await OpenProject(modelA,null,false),"First model tab failed to open.");
                var a=Active;var original=a.Editor.Text;
                test(a.Science.View==null&&emptyDocument.Science.View==standalone,"A source project must not inherit the no-project data view.");
                await LoadScienceFile(wide,estimates);
                var projected=a.Science.View;
                test(projected!=null&&projected.Legacy.Gap==6&&projected.Legacy.Minimum==0&&projected.Legacy.Maximum==100&&
                    scienceObservation.Visible&&!scienceStart.Visible,
                    "Explicit options must reach the Rust projector; the raw observation selector replaces bin settings.");
                SelectLegacyRow(20);
                scienceObservation.SelectedIndex=1;
                test(sciencePlot.Trace.Estimated==1&&sciencePlot.Trace.Missing==1&&sciencePlot.Trace.Points.Exists(p=>
                    p.Mark==ScienceMark.Estimate&&p.Data.Value==32&&p.Legacy.Original==null)&&
                    scienceCursor.Text.Contains("linear estimate 32 degC")&&scienceCursor.Text.Contains("original missing"),
                    "An explicitly requested estimate must show 32 degC as an estimate, never as an original.");
                test(!ScienceLine(sciencePlot.Trace,obs[0].Time,obs[1].Time)&&!ScienceLine(sciencePlot.Trace,obs[1].Time,obs[2].Time)&&
                    scienceCursor.Text.Contains("15:59:58")&&scienceCursor.Text.Contains("16:00:03"),
                    "An estimate has both true source anchors, and is not connected as if observed.");
                SelectLegacyRow(30);scienceObservation.SelectedIndex=2;
                test(sciencePlot.Trace.Suspect==1&&sciencePlot.Trace.Estimated==0&&sciencePlot.Trace.Segments.Count==0&&
                    sciencePlot.Trace.Points.Exists(p=>p.Mark==ScienceMark.Suspect&&p.Data.Value==400)&&
                    scienceCursor.Text.Contains("raw outside threshold 400 degC"),
                    "A threshold-suspect raw point is retained and blocks interpolation over its neighboring missing reading.");
                SelectLegacyRow(40);scienceObservation.SelectedIndex=0;
                test(sciencePlot.Trace.Points.Count==0&&sciencePlot.Trace.Missing==4&&scienceCursor.Text.Contains("missing original reading"),
                    "A completely missing sensor remains a valid empty trace with provenance.");
                SelectLegacyRow(10);
                using(var bitmap=new Bitmap(sciencePlot.Width,sciencePlot.Height))
                {
                    sciencePlot.DrawToBitmap(bitmap,new Rectangle(0,0,bitmap.Width,bitmap.Height));
                    var drawn=sciencePlot.PaintedPlotBounds;
                    int pixels=0,ink=palette.Plot.ToArgb();
                    for(int y=drawn.Top+1;y<drawn.Bottom&&pixels<20;y++)
                        for(int x=drawn.Left+1;x<drawn.Right&&pixels<20;x++)
                            if(bitmap.GetPixel(x,y).ToArgb()==ink)pixels++;
                    test(!drawn.IsEmpty&&pixels>=20,"Legacy optical trace must be painted by the real compact native chart.");
                }
                foreach(var sensor in projected.Series)
                foreach(var cell in sensor.LegacyCells)
                    audit.Add(new{source_sheet_row=sensor.SourceRow,distance_m=sensor.Distance,name=sensor.Name,unit=sensor.Unit,
                        time_s=cell.Observation.Time,original=cell.Original,projected=cell.Value,left_s=cell.Left,right_s=cell.Right,
                        origin=cell.Kind.ToString().ToLowerInvariant()});

                foreach(var invalid in new[]{
                    new LegacyFiberOptions("68","10","+08:00","degC","","",""),
                    new LegacyFiberOptions("10","68","source","degC","","",""),
                    new LegacyFiberOptions("10","68","+08:00","made-up","","",""),
                    new LegacyFiberOptions("10","68","+08:00","degC","100","0","")})
                {
                    await LoadScienceFile(wide,invalid);
                    test(a.Science.View==projected&&scienceStatus.Text.Contains("Previous snapshot"),
                        "Invalid crop, timezone, unit or bounds may not replace the last completed view.");
                }
                await LoadScienceFile(encoding,raw);
                test(a.Science.View==projected&&scienceStatus.Text.Contains("line 20")&&scienceStatus.Text.Contains("expected UTF-8"),
                    "Bad encoding is named by physical row, with no partial chart.");
                await LoadScienceFile(timeline,raw);
                test(a.Science.View==projected&&scienceStatus.Text.Contains("line 3, field 5")&&scienceStatus.Text.Contains("strictly increasing"),
                    "Invalid real timestamps are rejected before drawing.");

                test(await OpenProject(modelB,null,false),"Second model tab failed to open.");
                var b=Active;
                test(b.Science.View==null&&a.Science.View==projected,"A different model tab starts without A's legacy data.");
                documentTabs.SelectedTab=a.Page;
                var pending=LoadScienceFile(wide,raw);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                await pending;
                test(a.Science.View==projected&&b.Science.View==null,
                    "A verified but stale legacy read may not bind after a switch away and back.");
                var revision=LoadScienceFile(wide,raw);
                a.Editor.Select(a.Editor.TextLength,0);
                ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"# temporary legacy-science revision\r\n");
                a.Editor.UndoSource();
                await revision;
                test(a.Editor.Text==original&&!a.Dirty&&a.Science.View==projected,
                    "An edit and undo revokes the pending legacy read even with identical restored model source.");

                documentTabs.SelectedTab=b.Page;
                await LoadScienceFile(wide,thresholds);
                var bView=b.Science.View;
                SelectLegacyRow(20);
                test(bView.Legacy.Gap==null&&sciencePlot.Trace.Estimated==0&&sciencePlot.Trace.Missing==1&&
                    a.Science.View==projected,"Threshold-only mode must not enable estimate or change the other tab.");
                scienceReload.PerformClick();
                await WaitForLegacyRead();
                test(b.Science.View!=null&&b.Science.View!=bView&&b.Science.View.Legacy.Gap==null&&
                    b.Science.View.Legacy.Maximum==100,"Native re-read should use the last explicit legacy options, not time bins.");
                documentTabs.SelectedTab=a.Page;
                test(a.Science.View==projected&&GraphValue(await RunProject(null))==6.0,
                    "Displaying the legacy data must not affect the engineering model or its computed result.");
                test(TryCloseTab(a,d=>Departure.Cancel)&&Active==b&&b.Science.View.Legacy.Gap==null&&
                    emptyDocument.Science.View==standalone,"Clean close discards only the originating tab's ephemeral data view.");
                foreach(var file in originals)
                    test(Convert.ToBase64String(SourceHash(file.Key))==file.Value,"An original input was changed.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try
                {
                    var serializer=new JavaScriptSerializer();serializer.MaxJsonLength=16*1024*1024;
                    WriteHistoryEvidence(evidence,error??("PASS native legacy fiber assertions: "+checks+"\n"+serializer.Serialize(audit)));
                }
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
