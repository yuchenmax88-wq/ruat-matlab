using System;
using System.Drawing;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using System.Xml;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private void TestOverlayDialog(SciencePreview snapshot,Action<bool,string> test)
    {
        using(var dialog=new ScienceOverlayDialog(snapshot,new[]{0},false){Opacity=0})
        {
            dialog.Show(this);
            var grid=dialog.Controls.OfType<TableLayoutPanel>().Single();
            var list=grid.Controls.OfType<CheckedListBox>().Single();
            var submit=grid.Controls.OfType<FlowLayoutPanel>().Single().Controls.OfType<Button>().Single(b=>b.Text=="Show overlay");
            test(!submit.Enabled,"One selected series must not enable an overlay.");
            list.SetItemChecked(5,true);
            test(!submit.Enabled&&grid.Controls.OfType<Label>().Any(l=>l.Text.Contains("Different units")),
                "A real picker must visibly reject V versus degC.");
            list.SetItemChecked(5,false);list.SetItemChecked(6,true);
            test(!submit.Enabled,"V and mV must not be treated as already converted.");
            list.SetItemChecked(6,false);list.SetItemChecked(1,true);
            test(submit.Enabled,"Two identical validated units enable the actual selector.");
            list.SetItemChecked(2,true);list.SetItemChecked(3,true);list.SetItemChecked(4,true);
            test(!submit.Enabled,"Five series must not be accepted by the picker.");
            list.SetItemChecked(2,false);list.SetItemChecked(3,false);list.SetItemChecked(4,false);
            submit.PerformClick();dialog.Hide();
            test(dialog.Selection!=null&&dialog.Selection.SequenceEqual(new[]{0,1}),"Use the real picker selection.");
        }
    }

    private async Task SaveOverlayPair(DocumentTab doc,string stem,Action<bool,string> test)
    {
        foreach(bool vector in new[]{false,true})
        {
            string file=stem+(vector?".svg":".png");
            var frozen=FreezeFiberPng(doc);
            test(frozen.Overlay!=null&&frozen.Overlay.Plan==doc.Science.Overlay&&frozen.Overlay.Selection==doc.Science.OverlayPoint,
                "Dispatch must freeze the visible plot and actual selection.");
            using(var request=new FiberPngRequest(doc,frozen,vector))
                test(await SaveFiberPng(request,file)&&File.Exists(file),"The actual native exporter did not save the frozen overlay.");
        }
    }


    private bool DriveComparisonPicker(ScienceViewMode mode,int[] chosen,Action<bool,string> test)
    {
        bool visited=false;Exception trouble=null;
        using(var driver=new Timer{Interval=40})
        {
            driver.Tick+=(s,e)=>{
                var dlg=Application.OpenForms.OfType<ScienceOverlayDialog>().FirstOrDefault(f=>f.Owner==this);
                if(dlg==null)return;
                visited=true;driver.Stop();
                try
                {
                    var grid=dlg.Controls.OfType<TableLayoutPanel>().Single();
                    var modes=grid.Controls.OfType<ComboBox>().Single();
                    var channels=grid.Controls.OfType<CheckedListBox>().Single();
                    modes.SelectedIndex=(int)mode;
                    for(int i=0;i<channels.Items.Count;i++)channels.SetItemChecked(i,chosen.Contains(i));
                    var show=grid.Controls.OfType<FlowLayoutPanel>().Single().Controls.OfType<Button>().First(b=>b.DialogResult!=DialogResult.Cancel);
                    test(show.Enabled,"New mode enables actual compare picker when selected channels are valid.");
                    show.PerformClick();
                }
                catch(Exception ex){trouble=ex;dlg.DialogResult=DialogResult.Cancel;}
            };
            driver.Start();scienceOverlay.PerformClick();driver.Stop();
        }
        if(trouble!=null)throw trouble;
        return visited;
    }

    private void ClickIndependent(PointF location)
    {
        var p=new Point((int)Math.Round(location.X),(int)Math.Round(location.Y));
        HistoryTestMessage(independentPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(p));
    }

    private static object IndependentEvidence(IndependentSciencePlan plan,int checks)
    {
        return new {checks,axis=plan.Source.Utc?"utc_unix_seconds":"numeric_seconds",start=plan.Left,end=plan.Right,
            series=plan.Series.Select((s,i)=>new {name=s.Source.Name,unit=s.Source.Unit,min=plan.Minimum[i],max=plan.Maximum[i],
                valid=s.Trace.Valid,missing=s.Trace.Missing,gaps=s.Trace.Gaps,
                points=s.Trace.Points.Select(p=>new {t=p.Data.Time,v=p.Data.Value,kind=p.Mark.ToString(),bin=p.Bucket}).ToArray(),
                lines=s.Trace.Segments.Select(l=>new[]{l.A.Time,l.A.Value,l.B.Time,l.B.Value}).ToArray()}).ToArray()};
    }

    private async Task<object[]> TestIndependentPlots(DocumentTab owner,string numeric,string empty,string folder,Action<bool,string> test)
    {
        int checks=0;
        Action<bool,string> verify=(ok,n)=>{test(ok,n);checks++;};
        var cfg=owner.Science;
        cfg.Start="0";cfg.End="4";cfg.Bins=4;
        await LoadScienceFile(numeric);
        var snapshot=cfg.View;
        long revision=owner.Revision;
        verify(snapshot!=null&&sciencePlot.Visible&&!independentPlot.Visible,"Fresh numeric snap starts with a single chart.");
        verify(IndependentSciencePlan.Problem(snapshot,new[]{0,1},ScienceViewMode.DualY)=="same-unit"&&
            IndependentSciencePlan.Problem(snapshot,new[]{0,5,6},ScienceViewMode.DualY)=="count",
            "Dual Y requires two distinct unit strings, not three or two equal units.");
        var forbidden=Path.Combine(folder,"independent-must-not-export.svg");
        using(var original=new FiberPngRequest(owner,FreezeFiberPng(owner),true))
        {
            var started=SaveFiberPng(original,forbidden);
            verify(AttachScienceOverlay(owner,snapshot,revision,new[]{0,5},ScienceViewMode.DualY)&&
                !await started&&!File.Exists(forbidden),"Moving to dual Y cancels an in-flight ordinary export.");
            verify(!await SaveFiberPng(original,forbidden)&&!File.Exists(forbidden),"Old capture cannot export under dual Y.");
        }
        verify(DriveComparisonPicker(ScienceViewMode.DualY,new[]{0,5},verify),"Actual comparison button opened its real dual Y dialog.");
        var dual=independentPlot.View;
        verify(dual!=null&&dual.Source==snapshot&&dual.Mode==ScienceViewMode.DualY&&independentPlot.Visible&&
            !sciencePlot.Visible&&!overlayPlot.Visible&&scienceSingle.Visible&&sciencePng.Enabled&&scienceSvg.Enabled&&!scienceLogY.Visible&&
            scienceStatus.Text.Contains("two displayed Y axes"),"Native dual Y is visible and both figure buttons dispatch only this view.");
        var frozen=FreezeFiberPng(owner);
        verify(frozen.DualAxis!=null&&frozen.DualAxis.Plan==dual&&frozen.Overlay==null&&frozen.Narrow==null,
            "Direct freeze uses the accepted dual-axis figure, never the old shared range or single channel.");
        verify(dual.Series[0].Source.Unit=="V"&&dual.Series[1].Source.Unit=="degC"&&dual.Minimum[0]==1&&dual.Maximum[0]==100&&
            dual.Minimum[1]==20&&dual.Maximum[1]==28&&dual.Left==0&&dual.Right==4&&
            !ScienceLine(dual.Series[0].Trace,2.4,3)&&dual.Series[1].Trace.Gaps.Count==0,
            "Dual y ranges come independently from frozen extrema; one x range and no cross-channel gap.");
        using(var image=new Bitmap(independentPlot.Width,independentPlot.Height))
        {
            independentPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
            var area=independentPlot.BoundsFor(0);
            verify(area.Width>275&&area.Height>100&&area==independentPlot.BoundsFor(1)&&
                FindColor(image,Rectangle.Inflate(area,4,4),independentPlot.Ink(0),15,1)&&
                FindColor(image,Rectangle.Inflate(area,4,4),independentPlot.Ink(1),15,1),"Actual dual-axis control paints both series.");
            var near=dual.Position(1,new SciencePoint(4,28),area);
            verify(near==new PointF(area.Right,area.Top),"Right endpoint maps to actual shared endpoint and independent cap.");
            ClickIndependent(near);
            verify(cfg.OverlayPoint>=0&&dual.Points[cfg.OverlayPoint].Channel==1&&scienceCursor.Text.Contains("28 degC")&&
                scienceCursor.Text.Contains("right Y"),"Endpoint click selects the true right-axis UTC/numeric source sample.");
            HistoryTestMessage(independentPlot.Handle,0x0100,new IntPtr((int)Keys.Up),new IntPtr(1));
            verify(dual.Points[cfg.OverlayPoint].Channel==0&&scienceCursor.Text.Contains("left Y"),"Keyboard switches sample ownership explicitly.");
        }
        var both=IndependentEvidence(dual,checks);checks=0;
        verify(!AttachScienceOverlay(owner,snapshot,revision,new[]{0,0},ScienceViewMode.SmallMultiples)&&
            independentPlot.View==dual,"Duplicate channel rejection leaves the verified dual chart unchanged.");
        using(var fileLock=new FileStream(numeric,FileMode.Open,FileAccess.Read,FileShare.None))
            verify(DriveComparisonPicker(ScienceViewMode.SmallMultiples,new[]{0,5,6,7},verify),
                "Actual comparison button selects small multiples even with the source CSV unavailable.");
        var panes=independentPlot.View;
        verify(panes!=null&&panes.Source==snapshot&&panes.Mode==ScienceViewMode.SmallMultiples&&!sciencePng.Enabled&&!scienceSvg.Enabled&&
            panes.Series.Select(s=>s.Source.Unit).SequenceEqual(new[]{"V","degC","mV","V"})&&panes.Maximum[2]==9000&&
            !panes.Minimum[3].HasValue&&!panes.Maximum[3].HasValue&&panes.Series[3].Trace.Points.Count==0&&
            panes.Series[3].Trace.Gaps.SequenceEqual(new[]{0,1,2,3}),"Panes preserve each original channel including all-missing, with no fake zero.");
        using(var image=new Bitmap(independentPlot.Width,independentPlot.Height))
        {
            independentPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
            var areas=Enumerable.Range(0,4).Select(i=>independentPlot.BoundsFor(i)).ToArray();
            for(int j=0;j<4;j++)
            {
                int i=j;
                verify(areas[i].Height>=22&&areas[i].Left==areas[0].Left&&areas[i].Right==areas[0].Right&&
                    (i==0||areas[i-1].Bottom<areas[i].Top),"Each real pane is distinct with the same time span and x pixels.");
                if(i<3)
                    verify(FindColor(image,Rectangle.Inflate(areas[i],4,4),independentPlot.Ink(i),15,1),"Expected real channel color in its own pane.");
            }
            var stripe=Rectangle.Round(panes.MissingBox(2,areas[0],0));stripe.Inflate(-1,0);
            verify(FindColor(image,stripe,independentPlot.Ink(0),15,1),"Feed's missing stripe appears in its pane.");
            var noStripe=panes.MissingBox(2,areas[1],0);
            verify(image.GetPixel((int)(noStripe.Left+noStripe.Width/2),(int)noStripe.Top+2).ToArgb()==independentPlot.BackColor.ToArgb(),
                "Neighboring complete pane does not show another channel's gap.");
            var right=panes.Position(2,new SciencePoint(4,9000),areas[2]);
            ClickIndependent(right);
            verify(panes.Points[cfg.OverlayPoint].Channel==2&&scienceCursor.Text.Contains("9000 mV"),"Selecting the exact right boundary respects real pane and original unit.");
            using(var cursorFrame=new Bitmap(image.Width,image.Height))
            {
                ClickIndependent(panes.Position(2,new SciencePoint(2.4,7000),areas[2]));
                independentPlot.DrawToBitmap(cursorFrame,new Rectangle(Point.Empty,cursorFrame.Size));
                int x=(int)Math.Round(panes.X(2.4,areas[3]));
                bool redrawn=Enumerable.Range(areas[3].Top+3,areas[3].Height-6)
                    .Any(y=>image.GetPixel(x,y).ToArgb()!=cursorFrame.GetPixel(x,y).ToArgb());
                verify(redrawn&&scienceCursor.Text.Contains("7000 mV")&&panes.Series[3].Trace.Points.Count==0,
                    "An interior-time guide is actually painted through the empty pane without creating a reading.");
                ClickIndependent(right);
            }
            ClickIndependent(new PointF(areas[3].Left+areas[3].Width/2,areas[3].Top+areas[3].Height/2));
            verify(panes.Points[cfg.OverlayPoint].Channel==2,"An empty pane does not invent a nearest sample.");
        }
        var side=Path.Combine(folder,"actual-independent-extra.graph");
        File.WriteAllBytes(side,File.ReadAllBytes(owner.Path));
        verify(await OpenProject(side,null,false),"Second owner opens independently.");
        var other=Active;
        verify(!independentPlot.Visible&&independentPlot.View==null&&!AttachScienceOverlay(owner,snapshot,revision,new[]{0,5},ScienceViewMode.DualY),
            "Inactive owner cannot show or reattach a captured plan.");
        documentTabs.SelectedTab=owner.Page;
        verify(independentPlot.View==panes&&scienceCursor.Text.Contains("9000 mV"),"Return restores only owner's cursor and view.");
        source.AppendText("\r\n# independent revision fence");
        verify(cfg.Independent==null&&!independentPlot.Visible&&sciencePlot.Visible&&scienceSvg.Enabled&&
            !AttachScienceOverlay(owner,snapshot,revision,new[]{0,5},ScienceViewMode.DualY),"Source edit clears comparison and kills stale modal revision.");
        verify(TryCloseTab(other,o=>Departure.Discard),"Close synthetic unmodified other tab.");
        string extremes=Path.Combine(folder,"independent-extreme.csv");
        File.WriteAllText(extremes,"time_s,Extreme[V],Adjacent[A],Flat[K]\n0,-1.6e150,1,7\n"+
            "1,0,1.0000000000000002,7\n2,1.6e150,1,7\n");
        await LoadScienceFile(extremes);
        verify(cfg.View!=snapshot&&cfg.Independent==null,"Replacing the numeric snapshot clears the old layout.");
        verify(AttachScienceOverlay(owner,cfg.View,owner.Revision,new[]{0,1,2},ScienceViewMode.SmallMultiples),"Three independently validated extreme channels.");
        var limits=independentPlot.View;
        verify(limits.Minimum[0]==-1.6e150&&limits.Maximum[0]==1.6e150&&limits.Minimum[1]==1&&
            limits.Maximum[1]==BitConverter.Int64BitsToDouble(BitConverter.DoubleToInt64Bits(1.0)+1)&&
            limits.Minimum[2]==7&&limits.Maximum[2]==7,"Opposite extremal, one-ULP and constant ranges are kept exact.");
        using(var extremeFrame=new Bitmap(independentPlot.Width,independentPlot.Height))
        {
            independentPlot.DrawToBitmap(extremeFrame,new Rectangle(Point.Empty,extremeFrame.Size));
            var box=independentPlot.BoundsFor(0);
            verify(!box.IsEmpty&&limits.Position(0,new SciencePoint(0,-1.6e150),box).Y==box.Bottom&&
                limits.Position(0,new SciencePoint(2,1.6e150),box).Y==box.Top&&
                Math.Abs(limits.Position(0,new SciencePoint(1,0),box).Y-(box.Top+box.Height*.5))<.01,
                "Extreme signed domain projects endpoints and zero without overflow.");
            verify(SciencePlotPanel.Fraction(0,-1.6e308,1.6e308)==.5,
                "The pure coordinate helper also handles signed span overflow outside CSV statistics limits.");
            var close=independentPlot.BoundsFor(1);var level=independentPlot.BoundsFor(2);
            verify(limits.Position(1,new SciencePoint(1,limits.Maximum[1].Value),close).Y==close.Top&&
                Math.Abs(limits.Position(2,new SciencePoint(1,7),level).Y-(level.Top+level.Height*.5))<.01,
                "Adjacent doubles remain separated and a constant value uses the center.");
        }

        cfg.Start=cfg.End="";
        await LoadScienceFile(empty);
        verify(cfg.View.Utc&&AttachScienceOverlay(owner,cfg.View,owner.Revision,new[]{0,1},ScienceViewMode.SmallMultiples)&&
            independentPlot.View.Points.Length==0&&independentPlot.View.Maximum.All(v=>!v.HasValue),
            "The UTC-only missing pair draws no imaginary points or values.");
        using(var utcFrame=new Bitmap(independentPlot.Width,independentPlot.Height))
        {
            independentPlot.DrawToBitmap(utcFrame,new Rectangle(Point.Empty,utcFrame.Size));
            verify(!independentPlot.BoundsFor(0).IsEmpty&&!independentPlot.BoundsFor(1).IsEmpty,"Both empty UTC panes still have real axes.");
        }
        scienceSingle.PerformClick();
        verify(sciencePlot.Visible&&!independentPlot.Visible&&scienceSvg.Enabled,"The single-trace action restores export after comparison.");
        var results=IndependentEvidence(panes,checks);
        return new[]{both,results};
    }


    internal void SelfTestScienceOverlay(string numeric,string empty,string dense,string aFile,string bFile,string folder,string evidence)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1300,900);
        Shown+=async(sender,eventArgs)=>{
            int checks=0,exit=2;string fail=null;object record=null;object[] independent=null;
            var at=new Func<string,string>(n=>Path.Combine(folder,n));
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);checks++;};
            try
            {
                resultPages.SelectedTab=sciencePage;
                test(!scienceOverlay.Visible,"No data: no overlay action.");
                test(await OpenProject(aFile,null,false),"Open isolated first model.");
                var a=Active;
                scienceStart.Text="0";scienceEnd.Text="4";scienceBins.Value=4;
                await LoadScienceFile(numeric);
                var snapshot=a.Science.View;long rev=a.Revision;
                test(snapshot!=null&&snapshot.Series.Count==8&&scienceOverlay.Enabled&&
                    !scienceSingle.Visible&&sciencePlot.Visible&&scienceSvg.Enabled,"Retain the standard single trace.");
                TestOverlayDialog(snapshot,test);
                var stopped=at("must-not-export.svg");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                {
                    var task=SaveFiberPng(request,stopped);
                    test(AttachScienceOverlay(a,snapshot,rev,new[]{0,1})&&!await task&&!File.Exists(stopped),
                        "Switch to overlay cancels an in-flight single-channel export.");
                }
                var overlay=overlayPlot.View;
                test(overlay!=null&&overlay.Source==snapshot&&overlayPlot.Visible&&!sciencePlot.Visible&&
                    scienceSingle.Visible&&scienceSvg.Enabled&&sciencePng.Enabled&&!scienceChannel.Enabled&&
                    scienceStatus.Text.Contains("include this overlay"),"Both buttons now export all visible overlay channels.");
                test(overlay.Unit=="V"&&overlay.Left==0&&overlay.Right==4&&overlay.Minimum==0&&overlay.Maximum==150&&
                    overlay.Series[0].Trace.Gaps.SequenceEqual(new[]{2})&&overlay.Series[1].Trace.Gaps.Count==0,
                    "The shared axis and each channel's own gaps must come from the real data.");
                test(ScienceLine(overlay.Series[0].Trace,0,0.1)&&!ScienceLine(overlay.Series[0].Trace,2.4,3)&&
                    ScienceLine(overlay.Series[1].Trace,2.4,3)&&!ScienceLine(overlay.Series[1].Trace,0,0.1),
                    "Do not join mixed-missing/dense or equal-extrema summary bins; the other trace can remain complete.");
                using(var image=new Bitmap(overlayPlot.Width,overlayPlot.Height))
                {
                    overlayPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    var rect=overlayPlot.PlotBounds;
                    test(rect.Width>400&&rect.Height>100&&
                        FindColor(image,Rectangle.Inflate(rect,4,4),overlayPlot.ChannelInk(0),15,1)&&
                        FindColor(image,Rectangle.Inflate(rect,4,4),overlayPlot.ChannelInk(1),15,1),
                        "Actual WinForms pixels must show both series in the shared panel.");
                    var x=overlay.Project(new SciencePoint(3,150),rect);
                    test(Math.Abs(x.X-(rect.Left+rect.Width*.75))<.001&&x.Y==rect.Top,"Independent B maximum at t=3 plots at its correct viewport location.");
                    var gap=overlay.Gap(2,rect,0);
                    var safe=Rectangle.Round(gap);safe.Inflate(-2,-1);
                    test(FindColor(image,safe,overlayPlot.ChannelInk(0),15,1),"A's missing bin must show in its own numbered lane.");
                    test(image.GetPixel((int)(gap.Left+gap.Width/2),(int)gap.Bottom+5).ToArgb()==overlayPlot.BackColor.ToArgb(),
                        "A missing cell in A must not paint a gap in B's lane.");
                    var common=overlay.Project(new SciencePoint(0,1),rect);
                    var click=new Point((int)Math.Round(common.X),(int)Math.Round(common.Y));
                    HistoryTestMessage(overlayPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(click));
                    test(a.Science.OverlayPoint>=0&&scienceCursor.Text.Contains("Feed")&&scienceCursor.Text.Contains("Ref")&&
                        scienceCursor.Text.Contains("1 V")&&overlay.Overlap(a.Science.OverlayPoint).Length==2,
                        "A real overlap at (0,1) must identify both actual channels, not just the one painted last.");
                }
                using(var lockSource=new FileStream(numeric,FileMode.Open,FileAccess.Read,FileShare.None))
                    await SaveOverlayPair(a,at("overlay-numeric"),test);
                var existing=at("overlay-numeric.svg");var evidenceBefore=File.ReadAllBytes(existing);
                using(var retry=new FiberPngRequest(a,FreezeFiberPng(a),true))
                    test(!await SaveFiberPng(retry,existing)&&File.ReadAllBytes(existing).SequenceEqual(evidenceBefore),
                        "Saving again must preserve the existing figure exactly.");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a)))
                {
                    var moveTo=at("moved-selection.png");var save=SaveFiberPng(request,moveTo);
                    HistoryTestMessage(overlayPlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                    test(!await save&&!File.Exists(moveTo),"An actual point change cancels before the PNG move.");
                }
                test(scienceCursor.Text.Contains("Feed")&&scienceCursor.Text.Contains("2 V"),"Keyboard inspects the next true sample.");
                HistoryTestMessage(overlayPlot.Handle,0x0100,new IntPtr((int)Keys.Down),new IntPtr(1));
                int selected=a.Science.OverlayPoint;
                test(scienceCursor.Text.Contains("Ref")&&overlay.Points[selected].Channel==1,"A keyboard channel change selects a real B point.");
                test(!AttachScienceOverlay(a,snapshot,rev,new[]{0,6})&&overlayPlot.View==overlay,
                    "Rejected unit choice must not change the verified plot.");
                record=new {axis=overlay.Source.Utc?"utc_unix_seconds":"numeric_seconds",unit=overlay.Unit,
                    start=overlay.Left,end=overlay.Right,min=overlay.Minimum,max=overlay.Maximum,
                    series=overlay.Series.Select(c=>new {name=c.Source.Name,valid=c.Trace.Valid,missing=c.Trace.Missing,gaps=c.Trace.Gaps,
                        points=c.Trace.Points.Select(p=>new {t=p.Data.Time,v=p.Data.Value,kind=p.Mark.ToString(),bin=p.Bucket}).ToArray(),
                        lines=c.Trace.Segments.Select(p=>new[]{p.A.Time,p.A.Value,p.B.Time,p.B.Value}).ToArray()}).ToArray()};
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                {
                    var stop=at("cancel-overlay.svg");var task=SaveFiberPng(request,stop);
                    scienceCancel.PerformClick();
                    test(!await task&&!File.Exists(stop),"Actual Cancel must publish no SVG.");
                }
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                {
                    var stop=at("reselected-overlay.svg");var task=SaveFiberPng(request,stop);
                    test(AttachScienceOverlay(a,snapshot,rev,new[]{0,2})&&!await task&&!File.Exists(stop),
                        "A different selected channel set cannot publish the earlier chart.");
                    test(AttachScienceOverlay(a,snapshot,rev,new[]{0,1}),"Restore the trusted channel pair.");
                    overlay=overlayPlot.View;
                    overlayPlot.Bind(overlay,selected);a.Science.OverlayPoint=selected;
                }
                test(await OpenProject(bFile,null,false),"Open an isolated other tab.");
                var b=Active;
                documentTabs.SelectedTab=a.Page;
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                {
                    var stop=at("inactive-overlay.svg");var task=SaveFiberPng(request,stop);
                    documentTabs.SelectedTab=b.Page;
                    test(!await task&&!File.Exists(stop),"Tab switch must cancel the old overlay export.");
                }
                test(!overlayPlot.Visible&&overlayPlot.View==null&&b.Science.Overlay==null,"Other tab cannot see or pick A's overlay.");
                test(!AttachScienceOverlay(a,snapshot,rev,new[]{0,1}),"An asynchronous/modal result may not mutate an inactive tab.");
                documentTabs.SelectedTab=a.Page;
                test(overlayPlot.View==overlay&&a.Science.OverlayPoint==selected&&scienceCursor.Text.Contains("Ref"),
                    "A preserves its own overlay and inspected source point when you return.");
                var load=LoadScienceFile(dense);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                await load;
                test(overlayPlot.View==overlay&&a.Science.View==snapshot,"A stale CSV read may not attach another same-shaped overlay.");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                {
                    var stop=at("edited-overlay.svg");var task=SaveFiberPng(request,stop);
                    source.AppendText(Environment.NewLine+"# synthetic overlay revision");
                    test(!await task&&!File.Exists(stop),"Draft revision invalidates the still-pending overlay save.");
                }
                test(a.Revision!=rev&&!overlayPlot.Visible&&a.Science.Overlay==null&&sciencePlot.Visible&&scienceSvg.Enabled,
                    "The original immutable CSV stays, but an edited document must leave its revision-bound overlay.");
                test(!AttachScienceOverlay(a,snapshot,rev,new[]{0,1}),"Stale modal revision must be rejected even when the view identity matches.");
                test(AttachScienceOverlay(a,snapshot,a.Revision,new[]{0,1}),"Current revision may select fresh channels.");
                scienceSingle.PerformClick();
                test(sciencePlot.Visible&&!overlayPlot.Visible&&sciencePng.Enabled&&scienceChannel.Enabled,
                    "Single trace button restores that channel and old exporters.");
                var imagePath=at("one-channel.svg");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a),true))
                    test(await SaveFiberPng(request,imagePath)&&File.Exists(imagePath),"Restored single export still executes.");
                test(AttachScienceOverlay(a,snapshot,a.Revision,new[]{0,1}),"Reenter the verified plot.");
                await LoadScienceFile(numeric);
                test(a.Science.View!=snapshot&&a.Science.Overlay==null&&!overlayPlot.Visible&&sciencePlot.Visible,
                    "A successful replacement cannot inherit an earlier overlay selection.");
                test(TryCloseTab(a,d=>Departure.Discard)&&Active==b&&!overlayPlot.Visible,"Closing owner removes the prior viewport.");

                resultPages.SelectedTab=sciencePage;
                b.Science.Start="";b.Science.End="";b.Science.Bins=4;
                await LoadScienceFile(empty);
                var date=b.Science.View;
                test(date!=null&&date.Utc&&AttachScienceOverlay(b,date,b.Revision,new[]{0,1}),"UTC source yields an overlay.");
                test(!overlayPlot.View.HasValues&&overlayPlot.View.Points.Length==0&&overlayPlot.View.Series.All(x=>x.Trace.Gaps.Count>0),
                    "An all-missing pair has missing lanes, but no values or fictional zero reading.");
                using(var emptyFrame=new Bitmap(overlayPlot.Width,overlayPlot.Height))
                {
                    overlayPlot.DrawToBitmap(emptyFrame,new Rectangle(Point.Empty,emptyFrame.Size));
                    test(!overlayPlot.PlotBounds.IsEmpty,"All-missing UTC overlay still draws axes and missing lanes.");
                }
                await SaveOverlayPair(b,at("overlay-empty"),test);
                b.Science.Start="0";b.Science.End="256";b.Science.Bins=256;
                await LoadScienceFile(dense);
                test(AttachScienceOverlay(b,b.Science.View,b.Revision,new[]{0,1,2,3})&&overlayPlot.View.Points.Length==2048&&
                    overlayPlot.View.Series.All(x=>x.Trace.Points.Count==512),
                    "At the exact supported 4×512 boundary all real retained markers are available.");
                using(var capFrame=new Bitmap(overlayPlot.Width,overlayPlot.Height))
                {
                    overlayPlot.DrawToBitmap(capFrame,new Rectangle(Point.Empty,capFrame.Size));
                    test(!overlayPlot.PlotBounds.IsEmpty&&overlayPlot.View.Series.All(x=>x.Trace.Gaps.Count==0),"The full bounded chart is actually painted.");
                }
                await SaveOverlayPair(b,at("overlay-boundary"),test);
                independent=await TestIndependentPlots(b,numeric,empty,folder,test);
                await TestDualAxisFigure(b,folder,test);
                test(!Directory.GetFiles(folder,".ruat-*.tmp").Any(),"No temporary exports may survive.");
                exit=0;
            }
            catch(Exception ex){fail=ex.ToString();}
            finally
            {
                try
                {
                    if(fail!=null)WriteHistoryEvidence(evidence,fail);
                    else
                    {
                        var json=new JavaScriptSerializer();
                        var report=JsonView.Parse(json.Serialize(record));
                        report.Add("dualY",independent[0]);report.Add("smallMultiples",independent[1]);
                        WriteHistoryEvidence(evidence,"PASS native multichannel overlay assertions: "+checks+"\n"+json.Serialize(report));
                    }
                }
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }

    private static string DualFixtureDigest(byte[] data)
    {
        using(var h=System.Security.Cryptography.SHA256.Create())
            return BitConverter.ToString(h.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }

    private static string DualFixtureBits(double x)
    {return unchecked((ulong)BitConverter.DoubleToInt64Bits(x)).ToString("x16",CultureInfo.InvariantCulture);}

    private static IDictionary<string,object> ReadDualPngProvenance(string path)
    {
        // Test-only check of the published RUAT writer's first iTXt placement and CRC.
        byte[] d=File.ReadAllBytes(path);
        Func<int,uint> big=i=>((uint)d[i]<<24)|((uint)d[i+1]<<16)|((uint)d[i+2]<<8)|d[i+3];
        var sig=new byte[]{137,80,78,71,13,10,26,10};
        if(d.Length<75||d.Length>16*1024*1024||!d.Take(8).SequenceEqual(sig)||big(8)!=13||
            Encoding.ASCII.GetString(d,12,4)!="IHDR"||Encoding.ASCII.GetString(d,37,4)!="iTXt")
            throw new InvalidDataException("Dual export is not bounded native PNG plus iTXt.");
        uint n=big(33);byte[] key=Encoding.ASCII.GetBytes("RUAT Provenance");
        if(n<key.Length+5||n>2*1024*1024||n>d.Length-45||!d.Skip(41).Take(key.Length).SequenceEqual(key)||
            !d.Skip(41+key.Length).Take(5).SequenceEqual(new byte[5]))
            throw new InvalidDataException("Dual export lost its uncompressed provenance.");
        int end=41+(int)n;uint crc=0xffffffffU;
        for(int i=37;i<end;i++){
            crc^=d[i];for(int j=0;j<8;j++)crc=(crc&1)==0?(crc>>1):0xedb88320U^(crc>>1);
        }
        if((crc^0xffffffffU)!=big(end)||!d.Skip(d.Length-12).SequenceEqual(new byte[]{0,0,0,0,73,69,78,68,174,66,96,130}))
            throw new InvalidDataException("Dual PNG provenance CRC or terminal IEND is invalid.");
        int offset=41+key.Length+5;
        return JsonView.Parse(new UTF8Encoding(false,true).GetString(d,offset,end-offset));
    }

    private static XmlDocument ReadDualSvg(string path)
    {
        if(new FileInfo(path).Length>12*1024*1024)throw new InvalidDataException("Dual SVG exceeded vector budget.");
        var doc=new XmlDocument{XmlResolver=null};
        using(var xml=XmlReader.Create(path,new XmlReaderSettings{XmlResolver=null,DtdProcessing=DtdProcessing.Prohibit,
            MaxCharactersInDocument=13*1024*1024}))doc.Load(xml);
        return doc;
    }

    private static XmlElement ExportEl(XmlNode n){return (XmlElement)n;}
    private static double ExportCoordinate(XmlNode n,string field)
    {return Double.Parse(ExportEl(n).GetAttribute(field),CultureInfo.InvariantCulture);}

    private async Task TestDualAxisFigure(DocumentTab owner,string folder,Action<bool,string> passed)
    {
        // This oracle is based on the literal authored rows, not on the live
        // plan, PNG metadata, SVG metadata, or the renderer's projection helper.
        var cfg=owner.Science;
        string local=Path.Combine(folder,"dual-native-utc.csv");
        string raw="timestamp,Bus[V],Oil[degC]\n"+
            "2026-12-15T00:00:00+08:00,0,40\n2026-12-14T16:00:01Z,5,60\n2026-12-14T11:00:02-05:00,,80\n"+
            "2026-12-15T00:00:03+08:00,15,100\n2026-12-14T16:00:04Z,20,\n"+
            "2026-12-14T17:00:05+01:00,25,140\n2026-12-15T00:00:06+08:00,30,120\n";
        var input=new UTF8Encoding(false,true).GetBytes(raw);
        File.WriteAllBytes(local,input);
        const double t0=1797264000;
        cfg.Start="2026-12-14T16:00:00Z";cfg.End="2026-12-14T16:00:07Z";cfg.Bins=7;
        await LoadScienceFile(local);
        var snap=cfg.View;long rev=owner.Revision;
        passed(snap!=null&&snap.Path==local&&snap.Utc&&DriveComparisonPicker(ScienceViewMode.DualY,new[]{0,1},passed),
            "Real picker attaches dual independent axes to the UTC snapshot.");
        passed(sciencePng.Enabled&&scienceSvg.Enabled&&independentPlot.Visible&&!sciencePlot.Visible&&
            scienceStatus.Text.Contains("two displayed Y axes"),"Both visible dual-figure export actions are now enabled.");
        using(var rendered=new Bitmap(independentPlot.Width,independentPlot.Height))
            independentPlot.DrawToBitmap(rendered,new Rectangle(Point.Empty,rendered.Size));
        var actual=cfg.Independent;
        ClickIndependent(actual.Position(1,new SciencePoint(t0+5,140),independentPlot.BoundsFor(1)));
        var png=Path.Combine(folder,"dual-native-utc.png");var svg=Path.Combine(folder,"dual-native-utc.svg");
        var digest=DualFixtureDigest(input);
        using(var held=new FileStream(local,FileMode.Open,FileAccess.Read,FileShare.None))
        {
            var p=FreezeFiberPng(owner);
            passed(p.DualAxis!=null&&p.Overlay==null&&p.Narrow==null&&p.DualAxis.Plan==actual&&p.DualAxis.Digest==digest&&
                p.DualAxis.Pick!=null&&p.DualAxis.Pick.Side==1&&p.DualAxis.Pick.Observed.Value==140,"Freeze exactly the accepted dual view, source digest and right-axis pick.");
            using(var q=new FiberPngRequest(owner,p))passed(await SaveFiberPng(q,png),"Actual dual PNG saves without rereading the locked CSV.");
            using(var q=new FiberPngRequest(owner,p,true))passed(await SaveFiberPng(q,svg),"Actual dual SVG saves from the same frozen plan.");
        }
        var svgDoc=ReadDualSvg(svg);
        passed(svgDoc.DocumentElement.GetAttribute("viewBox")=="0 0 2400 1600"&&
            svgDoc.SelectNodes("//*[local-name()='image' or local-name()='use' or local-name()='script' or local-name()='foreignObject' or local-name()='a']").Count==0&&
            svgDoc.SelectNodes("//@*[local-name()='href' or local-name()='style']").Count==0,
            "The actual SVG contains native vector geometry, not a bitmap or imported resource.");
        var svgMetaNodes=svgDoc.SelectNodes("//*[@id='ruat-provenance']");
        passed(svgMetaNodes.Count==1,"Actual dual SVG has exactly one figure provenance block.");
        var sMeta=JsonView.Parse(svgMetaNodes[0].InnerText);
        var pMeta=ReadDualPngProvenance(png);
        var values=new[]{new double?[]{0,5,null,15,20,25,30},new double?[]{40,60,80,100,null,140,120}};
        string[] roles={"left","right"},units={"V","degC"},colors={"#125890","#962f21"};
        int[] gapAt={2,4};double[] min={0,40},max={30,140};
        var xAt=new Func<int,double>(t=>490+1420*t/7d);
        var yAt=new Func<int,double,double>((c,value)=>1082-720*(value-min[c])/(max[c]-min[c]));
        foreach(var pair in new[]{new {Data=sMeta,Kind="svg"},new {Data=pMeta,Kind="png"}})
        {
            var meta=pair.Data;
            passed((string)meta["schema"]=="ruat-science-dual-y-"+pair.Kind+"/1"&&(string)meta["mode"]=="dual_y"&&
                (string)meta["source_file"]=="dual-native-utc.csv"&&(string)meta["source_sha256"]==digest&&
                (int)meta["source_bytes"]==input.Length&&(int)meta["bucket_count"]==7&&(int)meta["source_rows"]==7&&
                (string)meta["time_axis"]=="utc_unix_seconds"&&(string)meta["plotted_start_s"]==DualFixtureBits(t0)&&
                (string)meta["plotted_end_s"]==DualFixtureBits(t0+7)&&(int)meta["selected_marker"]==10&&
                ((string)meta["value_scope"]).Contains("not an export of all raw records"),
                "The published metadata marks actual frozen source bytes, UTC, selected axis sample and display-only record scope.");
            var channels=JsonView.List(meta["channels"]);var marks=JsonView.List(meta["markers"]);
            passed(channels.Count==2&&marks.Count==12,"Each published format records only the twelve real marks.");
            int markId=0;
            for(int c=0;c<2;c++)
            {
                var channel=JsonView.Map(channels[c]);
                passed((string)channel["axis"]==roles[c]&&(string)channel["unit"]==units[c]&&(int)channel["source_column"]==c+2&&
                    (string)channel["reading_min"]==DualFixtureBits(min[c])&&(string)channel["reading_max"]==DualFixtureBits(max[c])&&
                    JsonView.List(channel["gap_buckets"]).Cast<int>().SequenceEqual(new[]{gapAt[c]}),
                    "Each actual format reports the original independent extrema and own missing lane.");
                var segments=JsonView.List(channel["segments"]);int n=0;
                for(int t=0;t<values[c].Length;t++){
                    var v=values[c][t];if(!v.HasValue)continue;
                    var mark=JsonView.Map(marks[markId]);
                    passed((int)mark["id"]==markId++&&(int)mark["channel_id"]==c&&(int)mark["bucket"]==t&&
                        (string)mark["axis"]==roles[c]&&(string)mark["kind"]=="complete_sample"&&
                        (string)mark["time_s"]==DualFixtureBits(t0+t)&&(string)mark["value"]==DualFixtureBits(v.Value),
                        "Source timestamp and unit-bearing observed value survive bit-for-bit.");
                    if(t+1>=values[c].Length||!values[c][t+1].HasValue)continue;
                    passed(JsonView.List(segments[n++]).Cast<string>().SequenceEqual(new[]{DualFixtureBits(t0+t),DualFixtureBits(v.Value),
                        DualFixtureBits(t0+t+1),DualFixtureBits(values[c][t+1].Value)}),"A published line is an exact retained adjacent pair.");
                }
                passed(n==4&&segments.Count==n,"No metadata segment bridges either original missing observation.");
            }
        }
        pMeta.Remove("schema");sMeta.Remove("schema");
        var js=new JavaScriptSerializer();
        passed(js.Serialize(pMeta)==js.Serialize(sMeta),"Both actual formats have the same frozen figure semantics, apart from the format id.");
        using(var b=new Bitmap(png))
        {
            passed(b.Width==2400&&b.Height==1600,"Reopened actual dual PNG at 2400 by 1600.");
            for(int c=0;c<2;c++)
            {
                var query="//*[@data-axis='"+roles[c]+"']";
                var labels=svgDoc.SelectNodes("//*[@class='dual-channel' and @data-axis='"+roles[c]+"']//*[@class='dual-axis-unit']");
                passed(labels.Count==1&&labels[0].InnerText.Contains("["+units[c]+"]")&&
                    (c==0?ExportCoordinate(labels[0],"x")<490:ExportCoordinate(labels[0],"x")>1910),
                    "The visible SVG labels put the correct unit on the correct side.");
                var ticks=svgDoc.SelectNodes(query+"//*[@class='dual-reading-label']");
                passed(ticks.Count==5&&ticks[0].InnerText==min[c].ToString(CultureInfo.InvariantCulture)&&
                    ticks[4].InnerText==max[c].ToString(CultureInfo.InvariantCulture),"Each physical SVG axis has its own numeric scale.");
                Color color=ColorTranslator.FromHtml(colors[c]);
                passed(FindColor(b,c==0?new Rectangle(86,188,260,37):new Rectangle(1920,188,390,37),color,12),
                    "PNG axis labels actually render at opposite sides.");
                var points=svgDoc.SelectNodes(query+"/*[@class='dual-source-marker']");
                passed(points.Count==6,"Actual SVG has only the six retained observed points for its axis.");
                int i=0;
                for(int t=0;t<values[c].Length;t++){
                    if(!values[c][t].HasValue)continue;
                    var mark=points[i++];var vector=mark.FirstChild;var v=values[c][t].Value;
                    double x=xAt(t),y=yAt(c,v);
                    passed(vector.LocalName=="circle"&&ExportEl(mark).GetAttribute("data-bucket")==t.ToString(CultureInfo.InvariantCulture)&&
                        Math.Abs(ExportCoordinate(vector,"cx")-x)<0.07&&Math.Abs(ExportCoordinate(vector,"cy")-y)<0.07&&
                        ExportEl(vector).GetAttribute(c==0?"fill":"stroke")==colors[c]&&
                        FindColor(b,new Rectangle((int)x-11,(int)y-11,23,23),color,3),
                        "Actual vector and raster marker project the authored time against that side's independent range.");
                }
                var links=svgDoc.SelectNodes(query+"/*[@class='dual-observed-segment']");i=0;
                passed(links.Count==4,"Actual SVG has four original segments on this axis.");
                for(int t=0;t<values[c].Length-1;t++){
                    if(!values[c][t].HasValue||!values[c][t+1].HasValue)continue;
                    var l=links[i++];double xa=xAt(t),xb=xAt(t+1),ya=yAt(c,values[c][t].Value),yb=yAt(c,values[c][t+1].Value);
                    passed(Math.Abs(ExportCoordinate(l,"x1")-xa)<0.07&&Math.Abs(ExportCoordinate(l,"x2")-xb)<0.07&&
                        Math.Abs(ExportCoordinate(l,"y1")-ya)<0.07&&Math.Abs(ExportCoordinate(l,"y2")-yb)<0.07&&
                        FindColor(b,new Rectangle((int)((xa+xb)/2)-4,(int)((ya+yb)/2)-4,9,9),color,2),
                        "Actual vector and raster line endpoints do not bridge missing values or map onto the other axis.");
                }
                double midX=(xAt(gapAt[c])+xAt(gapAt[c]+1))/2;int lane=1091+28*c;
                var gap=svgDoc.SelectNodes(query+"/*[@class='dual-missing-bin']");
                passed(gap.Count==1&&Math.Abs(ExportCoordinate(gap[0].FirstChild,"x")-xAt(gapAt[c]))<.07&&
                    (int)ExportCoordinate(gap[0].FirstChild,"y")==lane&&
                    b.GetPixel((int)midX,lane+4).ToArgb()==color.ToArgb()&&
                    b.GetPixel((int)midX,1091+28*(1-c)+4).ToArgb()==Color.White.ToArgb(),
                    "The actual missing-bucket ink appears only in that axis's lane and not its neighbor.");
            }
        }
        byte[] beforePng=File.ReadAllBytes(png),beforeSvg=File.ReadAllBytes(svg);
        using(var request=new FiberPngRequest(owner,FreezeFiberPng(owner)))
            passed(!await SaveFiberPng(request,png)&&File.ReadAllBytes(png).SequenceEqual(beforePng),"No-overwrite preserves true dual PNG bytes.");
        using(var request=new FiberPngRequest(owner,FreezeFiberPng(owner),true))
            passed(!await SaveFiberPng(request,svg)&&File.ReadAllBytes(svg).SequenceEqual(beforeSvg),"No-overwrite preserves true dual SVG bytes.");

        var canceled=Path.Combine(folder,"dual-canceled.png");
        using(var req=new FiberPngRequest(owner,FreezeFiberPng(owner)))
        {
            var writing=SaveFiberPng(req,canceled);scienceCancel.PerformClick();
            passed(!await writing&&!File.Exists(canceled),"The real cancel button prevents dual PNG publication.");
        }
        var stale=Path.Combine(folder,"dual-stale.svg");
        using(var req=new FiberPngRequest(owner,FreezeFiberPng(owner),true))
        {
            var writing=SaveFiberPng(req,stale);
            ClickIndependent(actual.Position(1,new SciencePoint(t0+6,120),independentPlot.BoundsFor(1)));
            passed(cfg.OverlayPoint!=req.Input.DualAxis.Selection&&!await writing&&!File.Exists(stale),
                "Changing the picked time fences the earlier two-axis SVG.");
        }
        var old=Path.Combine(folder,"dual-revised.png");
        using(var req=new FiberPngRequest(owner,FreezeFiberPng(owner)))
        {
            var writing=SaveFiberPng(req,old);source.AppendText(Environment.NewLine+"# synthetic dual revision");
            passed(owner.Revision!=rev&&!await writing&&!File.Exists(old)&&sciencePlot.Visible&&sciencePng.Enabled,
                "A changed owner revision kills the old dual request and restores existing single-axis export.");
        }
        passed(File.ReadAllBytes(local).SequenceEqual(input),"Original UTC sample file remains byte-for-byte untouched.");
        string empty=Path.Combine(folder,"dual-null-and-flat.csv");
        File.WriteAllText(empty,"time_s,Absent[A],Fixed[K]\n0,,7\n1,,7\n2,,7\n");
        cfg.Start=cfg.End="";cfg.Bins=2;await LoadScienceFile(empty);
        passed(cfg.View.Path==empty&&AttachScienceOverlay(owner,cfg.View,owner.Revision,new[]{0,1},ScienceViewMode.DualY),
            "The bounded real dual view supports an empty channel and a constant recorded channel.");
        var absent=FreezeFiberPng(owner).DualAxis;
        passed(absent.Sides[0].Ticks.Count==0&&absent.Sides[0].Marks.Count==0&&absent.Sides[0].Gaps.Count==2&&
            absent.Sides[1].Ticks.Count==1&&absent.Sides[1].Ticks[0].Y==722,"Empty side has no invented zero; constant side has its single centered true reading.");
        string emptyOut=Path.Combine(folder,"dual-null-and-flat.svg");
        using(var req=new FiberPngRequest(owner,new FiberPng(absent),true))
            passed(await SaveFiberPng(req,emptyOut),"True native vector export also supports an empty axis.");
        var emptyDoc=ReadDualSvg(emptyOut);
        var emptyData=JsonView.Parse(emptyDoc.SelectSingleNode("//*[@id='ruat-provenance']").InnerText);
        var side=JsonView.Map(JsonView.List(emptyData["channels"])[0]);
        passed(side["reading_min"]==null&&side["reading_max"]==null&&
            emptyDoc.SelectNodes("//*[@data-axis='left']//*[@class='dual-source-marker' or @class='dual-reading-tick']").Count==0&&
            emptyDoc.SelectNodes("//*[@data-axis='left']//*[@class='dual-empty-axis']").Count==1,
            "Actual empty-axis SVG carries no guessed reading or axis tick and contains visible empty text.");

        string limits=Path.Combine(folder,"dual-near.csv");
        File.WriteAllText(limits,"time_s,Extreme[V],Near[A]\n0,-1.6e150,1\n1,0,1.0000000000000002\n2,1.6e150,1\n");
        await LoadScienceFile(limits);
        passed(cfg.View.Path==limits&&AttachScienceOverlay(owner,cfg.View,owner.Revision,new[]{0,1},ScienceViewMode.DualY),
            "The extreme and adjacent-value chart uses the actual accepted source.");
        var close=FreezeFiberPng(owner).DualAxis;
        passed(close.Sides[0].Ticks.All(t=>!Single.IsInfinity(t.Y)&&!Single.IsNaN(t.Y))&&close.Sides[1].Ticks.Count==2&&
            close.Sides[1].Ticks[0].Caption!=close.Sides[1].Ticks[1].Caption&&
            close.Sides[1].Ticks[0].Y==close.Box.Bottom&&close.Sides[1].Ticks[1].Y==close.Box.Top,
            "Near-ULP values retain separate ticks without fabricated intermediate labels; extreme signed ticks stay finite.");

        WriteHistoryEvidence(Path.Combine(folder,"dual-native-figure-proof.json"),js.Serialize(new
        {
            source=digest,window=new[]{DualFixtureBits(t0),DualFixtureBits(t0+7)},png=DualFixtureDigest(beforePng),svg=DualFixtureDigest(beforeSvg),
            windows_match=true,marker_counts=new[]{6,6},original_segments=new[]{4,4},gap_buckets=gapAt,
            png_svg_refused_overwrite=true,source_bytes_unchanged=true,canceled=true,selection_and_revision_fenced=true,
            null_axis_exact=true,near_limits_projection_checked=true
        }));
    }

}
