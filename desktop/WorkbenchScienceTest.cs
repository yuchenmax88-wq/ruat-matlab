using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitForScience()
    {
        for(int i=0;i<300;i++)
        {
            if(pendingScience==null)return;
            await Task.Delay(20);
        }
        throw new TimeoutException("Native science read did not finish.");
    }

    private static bool ScienceLine(ScienceTrace trace,double from,double to)
    {
        return trace.Segments.Exists(line=>line.A.Time==from&&line.B.Time==to);
    }

    private async Task CheckScienceLogY(DocumentTab owner,DocumentTab other,string evidence,Action<bool,string> test)
    {
        var prefix=evidence+"-"+Guid.NewGuid().ToString("N");
        var path=prefix+".csv";var utcPath=prefix+"-utc.csv";
        const string rows="time_s,Decade[V],Near[V],Tiny[V],Zero[V],Below[V],Gaps[V],Empty[V],Wide[V]\n"+
            "0,1,1e100,5e-324,1,1,1,,5e-324\n"+
            "1,10,1.0000000000000002e100,5e-324,-0,-0.001,,,1\n"+
            "2,100,1.0000000000000004e100,5e-324,10,100,100,,1e150\n";
        foreach(string file in new[]{path,utcPath})
        {
            using(var stream=new FileStream(file,FileMode.CreateNew,FileAccess.Write))
            using(var writer=new StreamWriter(stream,new System.Text.UTF8Encoding(false)))
                writer.Write(file==path?rows:"timestamp,T[V]\n2026-12-15T08:00:00+08:00,1\n2026-12-15T00:00:01Z,10\n");
        }
        SetNarrowTestWindow("","",8);
        await LoadScienceFile(path);
        var view=owner.Science.View;
        test(view!=null&&view.Path==path&&scienceLogY.Visible&&scienceLogY.Enabled&&
            !sciencePlot.LogY&&scienceSvg.Enabled&&sciencePng.Enabled,"Expected a new linear time series. "+scienceStatus.Text);
        var before=sciencePlot.Trace;
        var stale=prefix+"-stale.png";
        var saving=WriteNarrowTest(stale,false);
        scienceLogY.PerformClick();
        test(!await saving&&!File.Exists(stale),"An in-flight linear export may not publish after a switch to log Y.");
        test(sciencePlot.LogY&&owner.Science.LogY&&sciencePlot.Trace==before&&scienceStatus.Text.Contains("Log10")&&
            !scienceSvg.Enabled&&!sciencePng.Enabled&&!CanExportFiberPng(owner),"Log Y must not offer a mismatched figure.");
        test(!await WriteNarrowTest(stale,true)&&!File.Exists(stale),"Direct Save must obey the same export gate.");
        using(var frame=new Bitmap(sciencePlot.Width,sciencePlot.Height))
        {
            sciencePlot.DrawToBitmap(frame,new Rectangle(Point.Empty,frame.Size));
            var r=sciencePlot.PaintedPlotBounds;
            int x=r.Left+r.Width/2,y=r.Top+r.Height/2;
            test(!r.IsEmpty&&r.Height>40&&FindColor(frame,new Rectangle(x-3,y-3,7,7),palette.Plot,2,1),
                "10 V must be halfway up the actual [1,100] V logarithmic plot.");
            test(!FindColor(frame,new Rectangle(x-3,r.Bottom-r.Height/11-3,7,7),palette.Plot,1,1),
                "Linear midpoint from the old view must not be drawn.");
            HistoryTestMessage(sciencePlot.Handle,0x0201,new IntPtr(1),SurfacePointer(new Point(r.Left,r.Bottom)));
            test(sciencePlot.NarrowPoint==0&&scienceCursor.Text.Contains("1 V"),"The bottom edge must remain pickable.");
            HistoryTestMessage(sciencePlot.Handle,0x0201,new IntPtr(1),SurfacePointer(new Point(r.Right+1,r.Top)));
            test(sciencePlot.NarrowPoint==0,"An out-of-bounds click must not move the selected sample.");
            HistoryTestMessage(sciencePlot.Handle,0x0201,new IntPtr(1),SurfacePointer(new Point(r.Right,r.Top)));
            test(sciencePlot.NarrowPoint==2&&scienceCursor.Text.Contains("100 V"),"The last timestamp must be pickable.");
            HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
            test(sciencePlot.NarrowPoint==1&&scienceCursor.Text.Contains("10 V"),"Cursor reads the source value, not its logarithm.");
        }
        documentTabs.SelectedTab=other.Page;
        test(!sciencePlot.LogY&&!other.Science.LogY,"Log Y must not leak into the other tab.");
        documentTabs.SelectedTab=owner.Page;
        test(sciencePlot.LogY&&owner.Science.View==view&&!sciencePng.Enabled,"Restore the same frozen log view.");
        scienceLogY.PerformClick();
        test(!sciencePlot.LogY&&sciencePng.Enabled&&scienceSvg.Enabled&&await WriteNarrowTest(prefix+"-linear.svg",true),
            "Explicitly returning to linear must restore real exports.");
        scienceLogY.PerformClick();
        scienceChannel.SelectedIndex=1;
        test(!sciencePlot.LogY&&sciencePng.Enabled,"Changing channel resets log Y.");
        scienceLogY.PerformClick();
        var points=sciencePlot.Trace.Points;
        double lo=points[0].Data.Value,mid=points[1].Data.Value,hi=points[2].Data.Value;
        test(sciencePlot.LogY&&Math.Log(lo)==Math.Log(hi)&&lo<mid&&mid<hi&&
            Math.Abs(SciencePlotPanel.LogFraction(mid,lo,hi)-0.5)<1e-12,
            "Near-equal readings with indistinguishable endpoint logs must not collapse.");
        scienceChannel.SelectedIndex=2;scienceLogY.PerformClick();
        test(sciencePlot.LogY&&sciencePlot.Trace.Points[0].Data.Value==Double.Epsilon&&
            SciencePlotPanel.LogFraction(Double.Epsilon,Double.Epsilon,Double.Epsilon)==0.5,
            "Positive constant subnormals must remain centered.");
        scienceChannel.SelectedIndex=5;scienceLogY.PerformClick();
        test(sciencePlot.LogY&&sciencePlot.Trace.Gaps.Count==1&&sciencePlot.Trace.Points.Count==2&&
            sciencePlot.Trace.Segments.Count==0,"A log axis cannot connect across a missing value.");
        scienceChannel.SelectedIndex=6;scienceLogY.PerformClick();
        test(!sciencePlot.LogY&&scienceStatus.Text.Contains("no readings")&&sciencePlot.Trace.Points.Count==0,
            "Empty series must retain the empty linear view with a diagnostic.");
        scienceChannel.SelectedIndex=7;scienceLogY.PerformClick();
        double span=SciencePlotPanel.LogFraction(1,Double.Epsilon,Double.MaxValue);
        test(sciencePlot.LogY&&span>0.51&&span<0.52,"Finite endpoint ratios must not overflow.");
        using(var frame=new Bitmap(sciencePlot.Width,sciencePlot.Height))
        {
            sciencePlot.DrawToBitmap(frame,new Rectangle(Point.Empty,frame.Size));
            var r=sciencePlot.PaintedPlotBounds;
            test(FindColor(frame,new Rectangle(r.Left+r.Width/2-3,r.Bottom-(int)(r.Height*323.3062153431158/473.3062153431158)-3,7,7),
                palette.Plot,1,1),"Extreme observed dynamic range must render at the expected log position.");
        }
        test(AttachScienceOverlay(owner,view,owner.Revision,new[]{0,4})&&!sciencePlot.LogY&&
            !scienceLogY.Visible&&scienceSvg.Enabled,"An overlay has its own linear axis and export.");
        scienceSingle.PerformClick();
        test(scienceLogY.Visible&&!sciencePlot.LogY&&sciencePng.Enabled,"Return to linear single trace.");
        SetNarrowTestWindow("","",1);await LoadScienceFile(path);
        foreach(int index in new[]{3,4})
        {
            scienceChannel.SelectedIndex=index;scienceLogY.PerformClick();
            test(!sciencePlot.LogY&&scienceStatus.Text.Contains("positive")&&sciencePng.Enabled&&
                sciencePlot.Trace.Valid==3&&sciencePlot.Trace.Points.Count==2,
                "A zero or negative in a dense extrema-only bin must reject the entire log view.");
        }
        SetNarrowTestWindow("1.5","2",1);await LoadScienceFile(path);scienceLogY.PerformClick();
        test(sciencePlot.LogY&&sciencePlot.Trace.Valid==1&&sciencePlot.Trace.Points[0].Data.Value==100,
            "Only the displayed window is eligible; out-of-range values are not plotted.");
        SetNarrowTestWindow("","",8);await LoadScienceFile(utcPath);scienceLogY.PerformClick();
        test(sciencePlot.LogY&&sciencePlot.PointCaption(0).Contains("2026-12-15 00:00:00.000000Z"),
            "UTC time must stay unchanged when only the Y projection changes.");
        var pending=LoadScienceFile(path);
        test(!scienceLogY.Enabled,"Pending reads must block log changes.");
        owner.Editor.Select(owner.Editor.TextLength,0);
        ReplaceForCompletion(owner.Editor.Handle,0x00c2,new IntPtr(1),"# invalidate log view\r\n");
        owner.Editor.UndoSource();
        await pending;
        test(!owner.Dirty&&!sciencePlot.LogY&&!owner.Science.LogY&&owner.Science.View.Path==utcPath&&scienceSvg.Enabled,
            "Editing and undo must reject stale reads and clear the source revision's Y mode.");
        test(File.ReadAllText(path)==rows,"Log rendering or navigation changed the original CSV.");
    }

    internal void SelfTestScience(string numeric,string utc,string malformed,string graphA,string graphB,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            object plotEvidence=null;
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);checks++;};
            try
            {
                test(Active==emptyDocument&&documents.Count==0,"A CSV preview must not require a model open.");
                resultPages.SelectedTab=sciencePage;
                await LoadScienceFile(utc);
                var standalone=emptyDocument.Science.View;
                test(standalone!=null&&standalone.Utc&&standalone.Automatic&&standalone.Last-standalone.First==1&&
                    scienceChannel.Items.Count==1&&scienceStatus.Text.Contains(utc)&&
                    standalone.Series[0].Name=="T30"&&standalone.Series[0].Unit=="degC",
                    "Opening a standalone CSV must use the explicit UTC axis and original engineering units.");
                var tiny=sciencePlot.Trace;
                test(tiny.Points.Count==3&&tiny.Missing==1&&
                    BitConverter.DoubleToInt64Bits(tiny.Points[0].Data.Value)==BitConverter.DoubleToInt64Bits(1e-35)&&
                    BitConverter.DoubleToInt64Bits(tiny.Points[1].Data.Value)==BitConverter.DoubleToInt64Bits(-2e-35)&&
                    !ScienceLine(tiny,standalone.First+0.25,standalone.Last),
                    "Transport must preserve tiny f64 readings and not bridge the explicit missing reading.");
                test(sciencePlot.PointCaption(1).Contains("2026-12-15 00:00:00.250000Z")&&
                    sciencePlot.PointCaption(1).Contains("degC")&&sciencePlot.PointCaption(1).Contains("raw sample"),
                    "A selected timestamp must be rendered as actual UTC, not the Windows local clock.");
                test(sciencePlot.Focus(),"Scientific plot did not receive keyboard focus.");
                HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(scienceCursor.Text==sciencePlot.PointCaption(0),"Keyboard must expose the exact displayed point.");
                HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(scienceCursor.Text==sciencePlot.PointCaption(1),"Keyboard must step between recorded points.");

                test(await OpenProject(graphA,null,false),"First independent project did not open.");
                var a=Active;
                var aText=a.Editor.Text;
                test(a.Science.View==null&&!scienceStatus.Text.Contains(utc)&&emptyDocument.Science.View==standalone,
                    "The no-project snapshot must not leak into a new model tab.");
                scienceStart.Text="0";scienceEnd.Text="8";scienceBins.Value=8;
                await LoadScienceFile(numeric);
                var initial=a.Science.View;
                test(initial!=null&&!initial.Utc&&!initial.Automatic&&initial.Start==0&&initial.End==8&&
                    scienceChannel.Items.Count==2&&scienceChannel.SelectedIndex==0&&scienceStatus.Text.Contains(numeric),
                    "Explicit seconds and bin settings must reach the Rust engine.");
                var t=initial.Series[0];
                var plan=sciencePlot.Trace;
                test(t.Name=="T10"&&t.Unit=="degC"&&t.Distance==10&&t.Valid==14&&t.Missing==2&&
                    plan.Valid==14&&plan.Missing==2&&plan.Gaps.Count==2&&plan.Gaps[0]==2&&plan.Gaps[1]==6,
                    "Displayed missing cells must keep their distinct bin locations and counts.");
                test(t.Bins[1].Minimum.Value==15&&t.Bins[1].Minimum.Time==1.2&&t.Bins[1].Maximum.Value==40&&
                    t.Bins[1].Maximum.Time==1.1&&plan.Points.Exists(p=>p.Data.Time==2.25&&p.Mark==ScienceMark.MixedGap),
                    "The trace must use exact independent analytic extrema, and distinguish mixed bins.");
                test(plan.Segments.Count==7&&ScienceLine(plan,0,0.2)&&ScienceLine(plan,3.7,4)&&ScienceLine(plan,7,8)&&
                    !ScienceLine(plan,0.2,1.1)&&!ScienceLine(plan,2.25,3)&&!ScienceLine(plan,5.1,7),
                    "Segments are allowed only between known successive displayed samples with no missing or dense bucket barrier.");
                using(var frame=new Bitmap(sciencePlot.Width,sciencePlot.Height))
                {
                    sciencePlot.DrawToBitmap(frame,new Rectangle(0,0,frame.Width,frame.Height));
                    int pixels=0;
                    int ink=palette.Plot.ToArgb();
                    var drawn=sciencePlot.PaintedPlotBounds;
                    for(int y=drawn.Top+1;y<drawn.Bottom&&pixels<20;y++)
                        for(int x=drawn.Left+1;x<drawn.Right&&pixels<20;x++)
                            if(frame.GetPixel(x,y).ToArgb()==ink)pixels++;
                    if(pixels<20)frame.Save(evidence+".png",System.Drawing.Imaging.ImageFormat.Png);
                    test(pixels>=20,"The actual native WinForms control did not paint the trace. "+
                        "size="+frame.Width+"x"+frame.Height+", plot pixels="+pixels+", visible="+sciencePlot.Visible+
                        ", selected="+(resultPages.SelectedTab==sciencePage));
                }
                var points=new List<object>();
                foreach(var marker in plan.Points)points.Add(new{time_s=marker.Data.Time,value=marker.Data.Value,kind=marker.Mark.ToString()});
                var logY=new Dictionary<string,int>();
                plotEvidence=new{name=t.Name,unit=t.Unit,valid=plan.Valid,missing=plan.Missing,points=points,logY=logY};
                scienceChannel.SelectedIndex=1;
                test(sciencePlot.Trace!=plan&&scienceChannel.Text.Contains("T20")&&sciencePlot.PointCaption(0).Contains("30"),
                    "The real channel selector must replace the trace with the second sensor.");
                scienceChannel.SelectedIndex=0;

                test(await OpenProject(graphB,null,false),"Second independent project did not open.");
                var b=Active;
                var bText=b.Editor.Text;
                test(b.Science.View==null&&a.Science.View==initial&&!scienceStatus.Text.Contains(numeric),
                    "CSV content must be isolated across real documents.");
                documentTabs.SelectedTab=a.Page;
                var stale=LoadScienceFile(utc);
                documentTabs.SelectedTab=b.Page;
                documentTabs.SelectedTab=a.Page;
                await stale;
                test(a.Science.View==initial&&b.Science.View==null&&scienceStatus.Text.Contains(numeric),
                    "A stale read cannot apply after a switch away and back.");
                var revision=LoadScienceFile(utc);
                a.Editor.Select(a.Editor.TextLength,0);
                ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"# temporary data preview revision\r\n");
                a.Editor.UndoSource();
                await revision;
                test(a.Editor.Text==aText&&!a.Dirty&&scienceStatus.Text.Contains(numeric)&&a.Science.View==initial,
                    "A source edit/undo must revoke an in-flight read without changing a completed CSV snapshot.");

                documentTabs.SelectedTab=b.Page;
                scienceStart.Text="2026-12-15T08:00:00+08:00";scienceEnd.Text="2026-12-15T00:00:01Z";scienceBins.Value=8;
                await LoadScienceFile(utc);
                var bView=b.Science.View;
                test(bView!=null&&bView.Utc&&!bView.Automatic&&bView.Last-bView.First==1&&
                    b.Editor.Text==bText&&a.Science.View==initial&&sciencePlot.Trace.Points.Count==3,
                    "A second tab can show its own explicit calendar window without editing either source.");
                var canceled=LoadScienceFile(numeric);
                scienceCancel.PerformClick();
                await canceled;
                test(b.Science.View==bView&&scienceStatus.Text.Contains(utc),"Explicit cancellation must keep the committed snapshot.");

                scienceStart.Text="";scienceEnd.Text="";
                await LoadScienceFile(malformed);
                test(b.Science.View==bView&&scienceStatus.Text.Contains(utc)&&scienceStatus.Text.Contains("line 4")&&
                    scienceStatus.Text.Contains("Previous snapshot"),
                    "A malformed late record must never replace the previous view with a success or partial trace.");
                scienceStart.Text="2026-12-16T00:00:00Z";
                await LoadScienceFile(utc);
                test(b.Science.View==bView&&scienceStatus.Text.Contains("both window limits"),
                    "An incomplete request should not change the last completed view.");
                scienceEnd.Text="2026-12-16T00:00:01Z";
                scienceReload.PerformClick();
                await WaitForScience();
                test(b.Science.View!=bView&&b.Science.View.Utc&&sciencePlot.Trace.Points.Count==0&&sciencePlot.Trace.Missing==0,
                    "The real replot action must retain an empty, valid window without fabricating samples.");

                documentTabs.SelectedTab=a.Page;
                test(a.Science.View==initial&&scienceStatus.Text.Contains(numeric)&&scienceStart.Text=="0"&&scienceEnd.Text=="8"&&
                    GraphValue(await RunProject(null))==6.0,"A's data window and unrelated model computation must both still work.");
                int beforeLogY=checks;
                await CheckScienceLogY(a,b,evidence,test);
                logY.Add("checks",checks-beforeLogY);
                var closing=LoadScienceFile(utc);
                test(TryCloseTab(a,d=>Departure.Cancel),"A clean owning project should be able to close during a CSV read.");
                await closing;
                test(Active==b&&b.Science.View!=null&&scienceStatus.Text.Contains(utc)&&b.Editor.Text==bText&&
                    emptyDocument.Science.View==standalone,"A closed view cannot publish into an active or standalone view.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try
                {
                    string evidenceText=error??("PASS native science assertions: "+checks+"\n"+
                        new JavaScriptSerializer().Serialize(plotEvidence));
                    WriteHistoryEvidence(evidence,evidenceText);
                }
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
