using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private static object HeatEvidence(FiberHeatGrid g)
    {
        var source=g.Source.Legacy;
        var cells=new List<object>();
        for(int row=0;row<g.Distance.Samples.Count;row++)
        for(int t=0;t<g.Time.Samples.Count;t++)
        {
            var sensor=g.Source.Series[row];var cell=g.Cell(row,t);var obs=cell.Observation;
            cells.Add(new {row=sensor.SourceRow,col=obs.Column,distance=NarrowPlotExport.Bits(sensor.Distance.Value),
                time=NarrowPlotExport.Bits(obs.Time),label=obs.Label,offset=obs.Offset,uses_default=obs.FromDefault,
                kind=cell.Kind.ToString(),original=HeatBits(cell.Original),value=HeatBits(cell.Value),left=HeatBits(cell.Left),right=HeatBits(cell.Right)});
        }
        return new {unit=g.Unit,rows=g.Distance.Samples.Count,times=g.Time.Samples.Count,
            low=HeatBits(g.Low),high=HeatBits(g.High),observed=g.Observed,suspect=g.Suspect,estimated=g.Estimated,
            missing=g.Missing,first=source.FirstRow,last=source.LastRow,cells=cells.ToArray()};
    }

    private static string HeatBits(double? value){return value.HasValue?NarrowPlotExport.Bits(value.Value):null;}
    private static Point HeatCenter(Rectangle r){return new Point(r.Left+r.Width/2,r.Top+r.Height/2);}

    internal void SelfTestFiberHeatmap(string folder,string aFile,string bFile,string evidence)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1390,940);
        Shown+=async(s,eventArgs)=>{
            int checks=0,exit=2;string failure=null;
            Func<string,string> at=f=>Path.Combine(folder,f+".csv");
            var records=new Dictionary<string,object>(StringComparer.Ordinal);
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);checks++;};
            Func<string,string,string,string,LegacyFiberOptions> options=(last,low,high,gap)=>new LegacyFiberOptions("4",last,"+08:00","degC",low,high,gap);
            try
            {
                test(await OpenProject(aFile,null,false),"Open first isolated synthetic owner.");
                var a=Active;
                resultPages.SelectedTab=heatPage;
                test(heatPlot.Grid==null&&!heatDistance.Enabled&&heatStatus.Text.Contains("Load a legacy"),"Unloaded tab has no fake heatmap.");
                heatBack.PerformClick();
                test(resultPages.SelectedTab==sciencePage,"Real Back button opens the original importer/trace.");
                var filtered=options("6","0","100","6");string mixed=at("irregular");
                await LoadScienceFile(mixed,filtered);
                test(a.Science.View!=null&&a.Science.View.Legacy!=null&&scienceHeat.Enabled,"Existing importer enables real heatmap shortcut.");
                var raw=a.Science.View;
                using(var locked=new FileStream(mixed,FileMode.Open,FileAccess.Read,FileShare.None))
                {
                    scienceHeat.PerformClick();
                    test(resultPages.SelectedTab==heatPage&&heatPlot.Grid.Source==raw,"Open from frozen importer while source is exclusively locked.");
                    var g=heatPlot.Grid;
                    test(g.Observed==8&&g.Suspect==1&&g.Estimated==1&&g.Missing==2,"Each of 12 original cells is fully accounted.");
                    test(g.Low==1&&g.High==9&&heatStatus.Text.Contains("1 … 9 degC"),"Raw outlier 150 and estimate do not influence observed scale.");
                    test(g.Time.Edges.SequenceEqual(new[]{0d,.125,.5625,.9375,1d})&&
                        g.Distance.Edges.SequenceEqual(new[]{0d,.125,.625,1d}),"Independent hand-derived exact irregular midpoint extents.");
                    test(g.Time.Samples[3]-g.Time.Samples[0]==8&&g.Distance.Samples.SequenceEqual(new[]{0d,3d,12d})&&
                        heatDistance.Items.Count==3&&heatTime.Items.Count==4,"Use actual irregular distances and UTC spacing.");
                    records["irregular"]=HeatEvidence(g);
                    using(var image=new Bitmap(heatPlot.Width,heatPlot.Height))
                    {
                        heatPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));var f=heatPlot.Painted;
                        test(f!=null&&f.Box.Width>115&&f.Box.Height>=65&&f.VisibleCells==12,"Real WinForms/GDI painting of all 12 cells: "+
                            (f==null?heatPlot.Size.ToString():f.Box.ToString()+" · visible "+f.VisibleCells));
                        var low=f.Cell(0,0);var selected=f.Cell(1,1);
                        test(low.Left==f.Box.Left&&low.Bottom==f.Box.Bottom&&low.Width==(int)Math.Round(f.Box.Width/8d,MidpointRounding.AwayFromZero)&&
                            low.Height==(int)Math.Round(f.Box.Height/8d,MidpointRounding.AwayFromZero)&&
                            f.Cell(2,3).Right==f.Box.Right&&f.Cell(2,3).Top==f.Box.Top,
                            "Display stops exactly at first and last sample coordinates; increasing distance is up.");
                        test(image.GetPixel(HeatCenter(low).X,HeatCenter(low).Y).ToArgb()==Color.FromArgb(34,54,112).ToArgb()&&
                            image.GetPixel(HeatCenter(f.Cell(0,3)).X,HeatCenter(f.Cell(0,3)).Y).ToArgb()==Color.FromArgb(248,220,112).ToArgb(),
                            "Actual raster uses distinct tested low and high observed colors.");
                        var scale=heatPlot.PaintedScale;
                        test(!scale.IsEmpty&&image.GetPixel(scale.Left+5,scale.Top+1).R>240&&image.GetPixel(scale.Left+5,scale.Bottom-2).R<45,
                            "Visible independent scale runs high at top, low at bottom.");
                        var miss=f.Cell(2,2);var guess=f.Cell(0,2);
                        test(FindColor(image,Rectangle.Inflate(selected,-3,-3),Color.FromArgb(248,207,147),2,2)&&
                            FindColor(image,Rectangle.Inflate(miss,-3,-3),Color.FromArgb(222,227,234),2,2)&&
                            FindColor(image,Rectangle.Inflate(guess,-3,-3),Color.FromArgb(218,202,248),2,2),
                            "Actual suspect, missing and opt-in estimate fills differ from each other and the value ramp.");
                        int ri,ti;
                        test(!f.TryPick(new Point(f.Box.Left-1,f.Box.Top),out ri,out ti)&&!f.TryPick(new Point(f.Box.Right,f.Box.Top),out ri,out ti),
                            "Outside the sampled display rectangle cannot select a fabricated/extrapolated cell.");
                        test(f.TryPick(new Point(selected.Left,selected.Top),out ri,out ti)&&ri==1&&ti==1,
                            "Shared pixel boundaries use a deterministic half-open hit rule.");
                        HistoryTestMessage(heatPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(HeatCenter(selected)));
                        test(heatCursor.Text.Contains("row 5 col 3")&&heatCursor.Text.Contains("raw outside threshold 150 degC")&&
                            heatDistance.SelectedIndex==1&&heatTime.SelectedIndex==1,"Real mouse picks raw suspect with exact source and linked selectors.");
                        HistoryTestMessage(heatPlot.Handle,0x0100,new IntPtr((int)Keys.Up),new IntPtr(1));
                        test(heatDistance.SelectedIndex==2&&heatCursor.Text.Contains("missing original reading"),"Up moves up the real distance axis into true missing.");
                        HistoryTestMessage(heatPlot.Handle,0x0100,new IntPtr((int)Keys.End),new IntPtr(1));
                        test(heatDistance.SelectedIndex==2&&heatTime.SelectedIndex==3&&heatCursor.Text.Contains("raw 4 degC"),
                            "End jumps to actual largest coordinates without seeking new samples.");
                        HistoryTestMessage(heatPlot.Handle,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
                        test(heatDistance.SelectedIndex==0&&heatTime.SelectedIndex==0&&heatCursor.Text.Contains("raw 1 degC"),
                            "Home jumps to the actual first source sample.");
                        heatTime.SelectedIndex=2;
                        test(heatCursor.Text.Contains("linear estimate")&&heatCursor.Text.Contains("UTC Unix s")&&heatCursor.Text.Contains("row 4 col 4"),
                            "Exact controls expose estimate provenance and unrounded numeric time.");
                    }
                }
                var keep=heatPlot.Grid;
                test(await OpenProject(bFile,null,false),"Open second isolated owner.");
                var b=Active;resultPages.SelectedTab=heatPage;
                test(heatPlot.Grid==null&&heatTime.Items.Count==0,"Frozen data and selectors never leak to another tab.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=heatPage;
                test(heatPlot.Grid==keep&&heatTime.SelectedIndex==2&&heatDistance.SelectedIndex==0,"Restores same frozen source and pick on tab return.");
                heatBack.PerformClick();
                var late=LoadScienceFile(mixed,options("6",null,null,null));
                resultPages.SelectedTab=heatPage;await late;
                test(heatPlot.Grid==keep,"Leaving active read for heatmap cancels the stale replacement.");
                heatBack.PerformClick();late=LoadScienceFile(mixed,options("6",null,null,null));
                source.AppendText(Environment.NewLine+"# test only late source revision");await late;
                resultPages.SelectedTab=heatPage;
                test(heatPlot.Grid==keep,"An invalidated source revision cannot replace frozen data.");
                heatBack.PerformClick();
                await LoadScienceFile(mixed,options("6",null,null,null));scienceHeat.PerformClick();
                test(heatPlot.Grid!=keep&&heatPlot.Grid.Suspect==0&&heatPlot.Grid.Estimated==0&&heatPlot.Grid.Observed==9&&
                    heatPlot.Grid.Missing==3&&heatPlot.Grid.High==150&&heatTime.SelectedIndex==-1,
                    "New snapshot defaults to no estimates/thresholds and resets a previous pick.");
                records["raw"]=HeatEvidence(heatPlot.Grid);

                foreach(var name in new[]{"singleton","unobserved","subpixel","limit","over","collapsed"})
                {
                    heatBack.PerformClick();
                    var opt=name=="limit"?options("19",null,null,null):name=="over"?options("20",null,null,null):
                        name=="unobserved"?options("4","0","100",null):name=="collapsed"?options("6",null,null,null):
                        name=="subpixel"?options("5",null,null,null):options("4",null,null,null);
                    await LoadScienceFile(at(name),opt);scienceHeat.PerformClick();var g=heatPlot.Grid;
                    if(name=="over"||name=="collapsed")
                    {
                        test(a.Science.View!=null&&a.Science.View.Path==at(name)&&g==null&&!heatTime.Enabled&&
                            heatStatus.Text.Contains(name=="over"?"8192":"cannot be distinguished"),"Fail honestly, retain old 2D: "+name);
                        continue;
                    }
                    test(g!=null&&g.Source.Path==at(name),"Native real source for "+name);
                    records[name]=HeatEvidence(g);
                    using(var image=new Bitmap(heatPlot.Width,heatPlot.Height))
                    {
                        heatPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));var f=heatPlot.Painted;
                        test(f!=null,"Finite actual GDI frame: "+name);
                        if(name=="singleton")
                        {
                            test(g.Distance.Singleton&&g.Time.Singleton&&g.Low==3&&g.High==3&&heatStatus.Text.Contains("no physical width")&&
                                f.Cell(0,0)==f.Box&&!heatPlot.PaintedScale.IsEmpty,"Single coordinate axes have a visibly marked display band and constant legend.");
                            var q=HeatCenter(f.Box);var l=heatPlot.PaintedScale;
                            test(image.GetPixel(q.X,q.Y).ToArgb()==Color.FromArgb(24,132,139).ToArgb()&&
                                image.GetPixel(l.Left+6,l.Top+3).ToArgb()==image.GetPixel(l.Left+6,l.Bottom-3).ToArgb(),
                                "Constant field uses solid midpoint color and does not draw a fake gradient.");
                        }
                        if(name=="unobserved")
                            test(g.Observed==0&&g.Low==null&&g.High==null&&g.Suspect==2&&g.Missing==1&&heatPlot.PaintedScale.IsEmpty&&
                                heatStatus.Text.Contains("Observed scale: none"),"No numeric color scale when only suspect/missing cells exist.");
                        if(name=="subpixel")
                        {
                            test(f.VisibleCells<6&&g.Time.Samples[1]>g.Time.Samples[0],"Leave collapsed pixel width empty without merging actual close times.");
                            heatTime.SelectedIndex=1;
                            test(heatCursor.Text.Contains("row 4 col 3")&&heatCursor.Text.Contains("raw 2 degC"),"Subpixel source cell remains exactly keyboard-selectable.");
                        }
                        if(name=="limit")
                            test(g.Distance.Samples.Count==16&&g.Time.Samples.Count==512&&g.Observed==8192&&
                                heatTime.Items.Count==512&&heatDistance.Items.Count==16,"8192 exact source cells and every original selection still available.");
                    }
                }
                heatBack.PerformClick();
                var closing=LoadScienceFile(mixed,filtered);
                test(TryCloseTab(a,d=>Departure.Discard),"Close an active import owner safely.");
                await closing;resultPages.SelectedTab=heatPage;
                test(Active==b&&heatPlot.Grid==null&&heatDistance.Items.Count==0,"No stale project leaks after owner close.");
                exit=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,failure??("PASS native fiber heatmap assertions: "+checks+"\n"+
                    new JavaScriptSerializer{MaxJsonLength=8*1024*1024}.Serialize(records)));}catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}

