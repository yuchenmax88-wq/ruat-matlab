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
    private static object[] ContourProofPoint(FiberContourPoint p)
    {
        return new object[]{p.A,p.B,NarrowPlotExport.Bits(p.Fraction),NarrowPlotExport.Bits(p.X),NarrowPlotExport.Bits(p.Y)};
    }

    private static object ContourProof(FiberContourSnapshot x)
    {
        return new {nx=x.NX,ny=x.NY,level=NarrowPlotExport.Bits(x.Level),eligible=x.Eligible,masked=x.Masked,
            plateau_triangles=x.Plateau,paths=x.Paths,segments=x.Segments.Select(s=>new object[]{
                s.Row,s.Column,s.Path,ContourProofPoint(s.First),ContourProofPoint(s.Last)}).ToArray()};
    }

    private async Task LoadContourFixture(string file,string last,string low=null,string high=null,string gap=null)
    {
        resultPages.SelectedTab=sciencePage;
        await LoadScienceFile(file,new LegacyFiberOptions("4",last,"+08:00","degC",low,high,gap));
        resultPages.SelectedTab=heatPage;
    }

    private void InspectContour3D(Action<FiberContour3DDialog> inspect)
    {
        Exception failure=null;bool inspected=false;
        BeginInvoke(new Action(()=>{
            var dialog=Application.OpenForms.OfType<FiberContour3DDialog>().SingleOrDefault();
            try
            {
                if(dialog==null)throw new InvalidDataException("Native 3D contour dialog did not open.");
                inspect(dialog);inspected=true;
            }
            catch(Exception error){failure=error;}
            finally{if(dialog!=null)dialog.Close();}
        }));
        contour3D.PerformClick();
        if(failure!=null)throw new InvalidDataException("3D contour acceptance failed.",failure);
        if(!inspected)throw new InvalidDataException("No native 3D contour window was inspected.");
    }

    private static FiberContour3DFrame PaintContour3D(FiberContour3DPanel plot)
    {
        using(var image=new Bitmap(plot.Width,plot.Height))
            plot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
        return plot.Frame;
    }

    private static PointF IndependentContourPixel(Rectangle plot,double x,double y,double z,double azimuth,double elevation,double zoom)
    {
        double scale=Math.Min(plot.Width,plot.Height)*.275*zoom;
        double pixelX=plot.Left+.5*plot.Width+scale*(x*Math.Cos(azimuth)-y*Math.Sin(azimuth));
        double pixelY=plot.Top+.5*plot.Height+scale*((x*Math.Sin(azimuth)+y*Math.Cos(azimuth))*Math.Sin(elevation)-z*Math.Cos(elevation));
        return new PointF((float)pixelX,(float)pixelY);
    }

    private static bool ContourPixelNear(PointF actual,PointF expected)
    {return Math.Abs(actual.X-expected.X)<.00012&&Math.Abs(actual.Y-expected.Y)<.00012;}

    // Sampling a 2 px antialiased line in a single tiny square is phase-sensitive.
    // Check its analytically expected interior corridor across the whole segment.
    private static int ContourInk(Bitmap image,PointF a,PointF b,Color ink,out int[] bands)
    {
        double dx=(double)b.X-a.X,dy=(double)b.Y-a.Y,len=dx*dx+dy*dy;
        bands=new int[3];
        if(len<=0)return 0;
        var area=Rectangle.Intersect(new Rectangle(Point.Empty,image.Size),Rectangle.FromLTRB(
            (int)Math.Floor(Math.Min(a.X,b.X)-2),(int)Math.Floor(Math.Min(a.Y,b.Y)-2),
            (int)Math.Ceiling(Math.Max(a.X,b.X)+2),(int)Math.Ceiling(Math.Max(a.Y,b.Y)+2)));
        int count=0;double corridor=2*Math.Sqrt(len);
        for(int y=area.Top;y<area.Bottom;y++)
        for(int x=area.Left;x<area.Right;x++)
        {
            double vx=x+.5-a.X,vy=y+.5-a.Y,t=(vx*dx+vy*dy)/len;
            if(t<.2||t>=.8||Math.Abs(vx*dy-vy*dx)>corridor)continue;
            var p=image.GetPixel(x,y);
            if(Math.Abs(p.R-ink.R)>=5||Math.Abs(p.G-ink.G)>=5||Math.Abs(p.B-ink.B)>=5)continue;
            ++count;
            bands[t<.4?0:t<.6?1:2]++;
        }
        return count;
    }

    private object TestContour3DPlane(FiberContourSnapshot view,Action<bool,string> test)
    {
        int previous=(int)contourIndex.Value;string readout=contourCursor.Text;object pixels=null;
        InspectContour3D(w=>{
            test(w.Visible&&w.Source==view&&w.Source.Grid==view.Grid&&w.Info.Text.Contains("height 6 degC")&&
                w.Info.Text.Contains("Time 0–8 s")&&w.Info.Text.Contains("Distance 0–12 m")&&w.Info.Text.Contains("No surface")&&
                w.Info.Text.Contains("A–D diagonal")&&w.Info.Text.Contains("observed values only: 0–32 degC"),
                "The native 3D button opens the same frozen data and labels its original time, metre and reading scales.");
            FiberContour3DFrame frame;
            Point mid;
            using(var image=new Bitmap(w.Plot.Width,w.Plot.Height))
            {
                w.Plot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));frame=w.Plot.Frame;
                test(frame!=null&&frame.View==view&&frame.Lines.Length==4&&frame.Height==-.625,"All four contour segments are at 6 in the observed 0–32 range.");
                int i=0;
                foreach(var seg in view.Segments)
                {
                    var p=seg.First;var q=seg.Last;var line=frame.Lines[i++];
                    test(Math.Abs(p.X*8+p.Y*24-6)<1e-13&&Math.Abs(q.X*8+q.Y*24-6)<1e-13&&
                        ContourPixelNear(line.First.Pixel,IndependentContourPixel(frame.Plot,2*p.X-1,2*p.Y-1,-.625,-.62,.54,1))&&
                        ContourPixelNear(line.Last.Pixel,IndependentContourPixel(frame.Plot,2*q.X-1,2*q.Y-1,-.625,-.62,.54,1)),
                        "Every projected endpoint respects the physical, unevenly spaced analytic plane and actual height.");
                }
                var a=frame.Lines[2].First.Pixel;var b=frame.Lines[2].Last.Pixel;
                mid=new Point((int)Math.Round((a.X+b.X)/2),(int)Math.Round((a.Y+b.Y)/2));
                var reference=view.Segments[2];
                var p0Ref=IndependentContourPixel(frame.Plot,2*reference.First.X-1,2*reference.First.Y-1,-.625,-.62,.54,1);
                var p1Ref=IndependentContourPixel(frame.Plot,2*reference.Last.X-1,2*reference.Last.Y-1,-.625,-.62,.54,1);
                int[] bands;int ink=ContourInk(image,p0Ref,p1Ref,w.Plot.TraceInk,out bands);
                int oldHits=0;
                for(int n=1;n<=49&&FindColor(image,new Rectangle(mid.X-3,mid.Y-3,7,7),w.Plot.TraceInk,n,1);n++)oldHits=n;
                pixels=new {corridor=ink,bands=bands,legacy_window=oldHits};
                if(ink<8||bands.Any(n=>n==0))
                {
                    var path=Path.Combine(Path.GetDirectoryName(view.Grid.Source.Path),"contour3d-synthetic-diagnostic.png");
                    using(var output=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None))
                        image.Save(output,System.Drawing.Imaging.ImageFormat.Png);
                    test(false,"GDI must paint 8 core pixels across three bands; got "+ink+" / bands "+String.Join(",",bands)+
                        " at "+p0Ref+" to "+p1Ref+"; original 7×7 count "+oldHits+". Synthetic bitmap: "+path);
                }
                else test(true,"GDI trace along the independent segment covers all three bands.");
            }
            var hwnd=w.Plot.Handle;
            HistoryTestMessage(hwnd,0x0201,new IntPtr(1),SurfacePointer(mid));
            HistoryTestMessage(hwnd,0x0202,IntPtr.Zero,SurfacePointer(mid));
            test(w.Plot.Selected==2&&w.Readout.Text==ReadContourSegment(view,2)&&w.Readout.Text.Contains("Path 1, segment 3")&&
                w.Readout.Text.Contains("original rows")&&w.Readout.Text.Contains("columns")&&w.Readout.Text.Contains("Interpolated endpoints"),
                "Real native picking reveals path, actual source corners and interpolated endpoint provenance.");
            HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.PageDown),new IntPtr(1));
            test(w.Plot.Selected==3&&w.Readout.Text==ReadContourSegment(view,3),"PageDown selects the next genuine segment by number.");
            var start=new Point(frame.Plot.Left+frame.Plot.Width/2,frame.Plot.Top+frame.Plot.Height/2);
            var drag=new Point(start.X+25,start.Y-13);
            HistoryTestMessage(hwnd,0x0201,new IntPtr(1),SurfacePointer(start));
            HistoryTestMessage(hwnd,0x0200,new IntPtr(1),SurfacePointer(drag));
            HistoryTestMessage(hwnd,0x0202,IntPtr.Zero,SurfacePointer(drag));
            var rotated=PaintContour3D(w.Plot);
            var p0=view.Segments[0].First;
            test(rotated!=frame&&rotated.View==view&&rotated.Lines[0].First.Pixel!=frame.Lines[0].First.Pixel&&w.Plot.Selected==3&&
                ContourPixelNear(rotated.Lines[0].First.Pixel,IndependentContourPixel(frame.Plot,2*p0.X-1,2*p0.Y-1,-.625,-.32,.696,1)),
                "Native drag changes precisely the camera, not the data or prior selection.");
            HistoryTestMessage(hwnd,0x020A,new IntPtr(120<<16),SurfacePointer(w.Plot.PointToScreen(start)));
            var zoomed=PaintContour3D(w.Plot);
            test(zoomed!=rotated&&zoomed.Lines[0].First.Pixel!=rotated.Lines[0].First.Pixel&&
                ContourPixelNear(zoomed.Lines[0].First.Pixel,IndependentContourPixel(frame.Plot,2*p0.X-1,2*p0.Y-1,-.625,-.32,.696,1.14)),
                "Native mouse wheel scales the same projected data about the camera center.");
            HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
            var reset=PaintContour3D(w.Plot);
            test(reset.View==view&&reset.Height==frame.Height&&reset.Lines[0].First.Pixel==frame.Lines[0].First.Pixel&&w.Plot.Selected==3,
                "Home restores the exact original view without modifying source, selection or contour height.");
        });
        test(contourPlot.View==view&&contourIndex.Value==previous&&contourCursor.Text==readout,
            "While the source file stayed exclusively locked, 3D view opened, interacted, and closed with the original 2D plot unchanged.");
        return pixels;
    }

    private void TestContour3DCase(string name,FiberContourSnapshot view,Action<bool,string> test)
    {
        InspectContour3D(w=>{
            var frame=PaintContour3D(w.Plot);
            test(frame!=null&&frame.View==view&&frame.Lines.Length==view.Segments.Count,"3D uses exactly the matching committed "+name+" snapshot.");
            if(name=="checker")
            {
                var a=view.Segments[0];var b=view.Segments[1];
                test(a.First.X==.5&&a.First.Y==0&&a.Last.X==1&&a.Last.Y==.5&&
                    b.First.X==.5&&b.First.Y==1&&b.Last.X==0&&b.Last.Y==.5&&frame.Height==0,
                    "A/D saddle pairing must not change to the B/C surface diagonal.");
                test(ContourPixelNear(frame.Lines[0].First.Pixel,IndependentContourPixel(frame.Plot,0,-1,0,-.62,.54,1))&&
                    ContourPixelNear(frame.Lines[0].Last.Pixel,IndependentContourPixel(frame.Plot,1,0,0,-.62,.54,1))&&
                    ContourPixelNear(frame.Lines[1].First.Pixel,IndependentContourPixel(frame.Plot,0,1,0,-.62,.54,1))&&
                    ContourPixelNear(frame.Lines[1].Last.Pixel,IndependentContourPixel(frame.Plot,-1,0,0,-.62,.54,1)),
                    "Both actual saddle segments follow the independent A-D pairing in the projected frame.");
            }
            else if(name=="mask")
            {
                test(view.Grid.Suspect==1&&view.Grid.Estimated==2&&view.Masked==4&&frame.Lines.Length==4&&
                    view.Segments.All(s=>s.Column==0||s.Column==5),"No segment generated across suspect, missing-original or estimated cells.");
                double x=(view.Grid.Time.Centers[3]+view.Grid.Time.Centers[4])-1;
                var gap=frame.Camera.Project(x,0,frame.Height.Value).Pixel;
                var p=new Point((int)Math.Round(gap.X),(int)Math.Round(gap.Y));
                test(frame.Plot.Contains(p)&&frame.Pick(p)<0,"No hidden connector through a masked grid can be picked.");
                using(var image=new Bitmap(w.Plot.Width,w.Plot.Height))
                {
                    w.Plot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    test(!FindColor(image,new Rectangle(p.X-3,p.Y-3,7,7),w.Plot.TraceInk,2,1),
                        "No marker or line is actually painted in the masked gap.");
                }
            }
            else if(name=="plateau")
            {
                test(view.Plateau==2&&frame.Lines.Length==0&&!frame.Height.HasValue&&w.Plot.Selected<0,
                    "A plateau without a unique contour does not become a synthetic outline or height plane.");
                test(frame.Pick(new Point(frame.Plot.Left+frame.Plot.Width/2,frame.Plot.Top+frame.Plot.Height/2))<0,
                    "The empty viewport contains no pickable geometry.");
            }
            else if(name=="limit")
            {
                test(view.NX*view.NY==8192&&frame.Lines.Length==15330&&w.Info.Text.Contains("15330 segments"),
                    "8192-cell limit draws all 15330 engine segments, without decimating or substituting aggregate statistics.");
                HistoryTestMessage(w.Plot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                var rotated=PaintContour3D(w.Plot);
                test(rotated!=frame&&rotated.Lines.Length==15330&&rotated.View==view&&rotated.Lines[0].First.Pixel!=frame.Lines[0].First.Pixel,
                    "Upper-limit camera interaction still projects the complete frozen geometry.");
            }
        });
    }

    internal void SelfTestFiberContour(string folder,string aFile,string bFile,string evidence)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1380,930);
        Shown+=async(s,e)=>{
            int count=0,status=2;string failure=null;
            var records=new Dictionary<string,object>(StringComparer.Ordinal);
            var threeCases=new Dictionary<string,int>(StringComparer.Ordinal);
            int three=0;object threePixels=null;
            Func<string,string> at=k=>Path.Combine(folder,k+".csv");
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);count++;};
            Action<bool,string> test3=(ok,why)=>{test(ok,why);three++;};
            try
            {
                test(await OpenProject(aFile,null,false),"Open first contour fixture document.");
                var a=Active;
                resultPages.SelectedTab=contourPage;
                test(contourPlot.View==null&&!contourApply.Enabled&&!contour3D.Enabled&&contourStatus.Text.Contains("at least 2"),
                    "No invented contour without frozen fiber data.");
                string plane=at("plane");
                await LoadContourFixture(plane,"6");
                var grid=a.Science.Heat.Grid;
                test(grid!=null&&heatContour.Enabled,"An actual imported, valid grid enables the heatmap shortcut.");
                using(var file=new FileStream(plane,FileMode.Open,FileAccess.Read,FileShare.None))
                {
                    heatContour.PerformClick();
                    test(resultPages.SelectedTab==contourPage&&!contourApply.Enabled&&contourLevel.Text==""&&contourUnit.Text=="[degC]",
                        "Native workflow selects no default level and attaches the source unit.");
                    contourLevel.Text="6";test(contourApply.Enabled,"An explicit level is required.");
                    contourApply.PerformClick();
                    for(int i=0;i<300&&pendingContour!=null;i++)await Task.Delay(10);
                    var drawn=contourPlot.View;
                    test(drawn!=null&&drawn.Grid==grid&&drawn.Paths==1&&drawn.Segments.Count==4&&drawn.Level==6,
                        "Native button computes exact plane with original file exclusively locked.");
                    test(drawn.Segments.SelectMany(z=>new[]{z.First,z.Last}).All(p=>Math.Abs(p.X+3*p.Y-.75)<8e-16)&&
                        drawn.Grid.Time.Samples[0]==1797264000,
                        "Known irregular plane follows physical UTC and metres, not array indexing.");
                    test(contourStatus.Text.Contains("shown level 6 degC")&&contourStatus.Text.Contains("1 paths / 4 segments")&&
                        contourStatus.Text.Contains("not a new measurement"),"Visible unit, path count and interpolation warning.");
                    records["plane"]=ContourProof(drawn);

                    using(var image=new Bitmap(contourPlot.Width,contourPlot.Height))
                    {
                        contourPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                        var frame=contourPlot.Painted;
                        test(frame!=null&&frame.Box.Width>=140&&frame.Box.Height>=65,"Actual GDI frame allocated for contour.");
                        var line=drawn.Segments[2];
                        var p=frame.Pixel(line.First);var q=frame.Pixel(line.Last);
                        var mid=new Point((int)Math.Round((p.X+q.X)/2f),(int)Math.Round((p.Y+q.Y)/2f));
                        test(FindColor(image,new Rectangle(mid.X-3,mid.Y-3,7,7),contourPlot.TraceInk,2,1),
                            "Actual GDI pixels draw the independently validated line.");
                        HistoryTestMessage(contourPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(mid));
                        test(a.Science.Contour.Selected==2&&contourIndex.Value==3&&contourCursor.Text.Contains("original rows")&&
                            contourCursor.Text.Contains("Interpolated endpoints")&&contourCursor.Text.Contains("UTC Unix"),
                            "Real mouse selection exposes original corner provenance, not a reported raw value.");
                        HistoryTestMessage(contourPlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                        test(contourIndex.Value==2,"Keyboard moves to the prior actual segment.");
                        HistoryTestMessage(contourPlot.Handle,0x0100,new IntPtr((int)Keys.End),new IntPtr(1));
                        test(contourIndex.Value==4,"End selects the final existing segment.");
                        contourIndex.Value=1;
                        test(a.Science.Contour.Selected==0&&contourCursor.Text.Contains("A=0, B=2, C=6, D=8 degC"),
                            "Numeric segment selection lists four exact raw corners.");
                    }
                    threePixels=TestContour3DPlane(drawn,test3);
                    threeCases["plane"]=drawn.Segments.Count;
                }

                var keep=contourPlot.View;
                test(await OpenProject(bFile,null,false),"Open independent second document.");
                var b=Active;resultPages.SelectedTab=contourPage;
                test(contourPlot.View==null&&contourLevel.Text==""&&!contourIndex.Enabled,"No frozen grid, level or geometry transferred between tabs.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=contourPage;
                test(contourPlot.View==keep&&contourIndex.Value==1&&contourLevel.Text=="6","Restore the first tab's exact contour and level draft.");
                contourLevel.Text="4";var running=GenerateContour();documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;await running;
                test(contourPlot.View==keep&&b.Science.Contour.View==null,"Tab round-trip cannot revive an unfinished generation.");
                running=GenerateContour();resultPages.SelectedTab=heatPage;resultPages.SelectedTab=contourPage;await running;
                test(contourPlot.View==keep,"Changing result page cancels the old generation.");
                running=GenerateContour();contourLevel.Text="3";await running;
                test(contourPlot.View==keep&&contourLevel.Text=="3","A subsequent level edit invalidates an earlier result.");
                running=GenerateContour();contourCancel.PerformClick();await running;
                test(contourPlot.View==keep&&contourStatus.Text.Contains("canceled"),"Explicit cancel retains the prior shown level.");
                running=GenerateContour();source.AppendText(Environment.NewLine+"# synthetic edit fencing the contour");await running;
                test(contourPlot.View==keep,"Project revision change cannot attach a stale result.");
                contourLevel.Text="1e-999";await GenerateContour();
                test(contourPlot.View==keep&&contourStatus.Text.Contains("underflow to zero"),"Nonzero underflow is not treated as level zero.");
                contourLevel.Text="200";await GenerateContour();
                test(contourPlot.View!=keep&&contourPlot.View.Level==200&&contourPlot.View.Segments.Count==0&&
                    contourStatus.Text.Contains("0 paths")&&!contourIndex.Enabled,"Valid out-of-range query returns an explicit empty line set.");
                records["outside"]=ContourProof(contourPlot.View);

                foreach(string name in new[]{"checker","exact","vertex","plateau","mask","limit","over","singleton"})
                {
                    string last=name=="limit"?"19":name=="over"?"20":name=="singleton"?"4":name=="vertex"?"6":"5";
                    await LoadContourFixture(at(name),last,name=="mask"?"0":null,name=="mask"?"100":null,name=="mask"?"7":null);
                    if(name=="over"||name=="singleton")
                    {
                        test(a.Science.View!=null&&a.Science.View.Path==at(name)&&!heatContour.Enabled&&
                            a.Science.Contour.View==null&&!contour3D.Enabled,"Original importer works but bounded contour honestly unavailable: "+name);
                        continue;
                    }
                    test(heatContour.Enabled&&contourPlot.View==null&&contourLevel.Text=="","A new source resets prior geometry/level before any application: "+name);
                    heatContour.PerformClick();
                    contourLevel.Text=name=="checker"||name=="mask"?"2":name=="plateau"?"5":name=="limit"?"0.5":"0";
                    await GenerateContour();
                    var view=contourPlot.View;test(view!=null&&view.Grid.Source.Path==at(name),"Actual successful fresh snapshot: "+name);
                    records[name]=ContourProof(view);
                    if(name=="checker")
                        test(view.Paths==2&&view.Segments.Count==2&&view.Plateau==0,"Fixed-diagonal saddle produces two deterministic paths.");
                    if(name=="exact")
                        test(view.Paths==1&&view.Segments.Count==1&&view.Segments[0].First.A==0&&view.Segments[0].Last.A==3,
                            "Exact diagonal emitted once from two supporting triangles.");
                    if(name=="vertex")
                        test(view.Paths==2&&view.Segments.Count==2&&view.Segments.All(z=>z.First.A==z.First.B&&z.Last.A==z.Last.B),
                            "Exact shared vertex is a path break, not a guess about connectivity.");
                    if(name=="plateau")
                        test(view.Paths==0&&view.Plateau==2&&view.Segments.Count==0&&contourCursor.Text.Contains("no unique"),
                            "Equal-level plateau does not fabricate an outline.");
                    if(name=="mask")
                    {
                        test(view.Eligible==2&&view.Masked==4&&view.Paths==2&&view.Segments.Count==4&&
                            view.Segments.All(z=>z.Column==0||z.Column==5),"Mask explicit interpolated and suspect corners in otherwise valid grid.");
                        using(var image=new Bitmap(contourPlot.Width,contourPlot.Height))
                        {
                            contourPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                            var frame=contourPlot.Painted;
                            var area=Rectangle.Round(frame.Quad(0,3));
                            int x0=area.Left+area.Width/2,y0=area.Top+area.Height/2;
                            test(frame.Pick(new Point(x0,y0))<0&&
                                !FindColor(image,new Rectangle(x0-3,y0-3,7,7),contourPlot.TraceInk,1,1),
                                "Masked region has no painted connector or selectable fake line.");
                            var inside=Rectangle.Inflate(area,-4,-4);
                            var colors=new Dictionary<int,int>();
                            for(int yy=inside.Top;yy<inside.Bottom;yy++)
                            for(int xx=inside.Left;xx<inside.Right;xx++)
                            {
                                int rgba=image.GetPixel(xx,yy).ToArgb();int n;
                                colors.TryGetValue(rgba,out n);colors[rgba]=n+1;
                            }
                            var significant=colors.Where(z=>z.Value>20).Select(z=>Color.FromArgb(z.Key)).ToArray();
                            test(significant.Any(x=>significant.Any(y=>Math.Abs(x.R-y.R)+Math.Abs(x.G-y.G)+Math.Abs(x.B-y.B)>60)),
                                "Masked GDI pixels have visibly contrasting hatch and background: "+inside+" · "+
                                String.Join(", ",colors.OrderByDescending(z=>z.Value).Take(8).Select(z=>z.Key.ToString("X8")+":"+z.Value)));
                        }
                    }
                    if(name=="limit")
                        test(view.NX*view.NY==8192&&view.Segments.Count==15330&&view.Paths>1&&contourIndex.Maximum==15330,
                            "8192 sources and every one of the 15330 checkerboard contour segments remain available.");
                    if(name=="checker"||name=="mask"||name=="plateau"||name=="limit")
                    {
                        TestContour3DCase(name,view,test3);
                        threeCases[name]=view.Segments.Count;
                    }
                }
                records["contour3d"]=new {status="pass",assertions=three,cases=threeCases,pixel_counts=threePixels,groups=new[]{
                    "physical-single-level","camera-and-zoom","frozen-and-provenance","ad-saddle","masked-and-empty","bounded-grid"}};
                await LoadContourFixture(plane,"6");heatContour.PerformClick();contourLevel.Text="6";
                var closing=GenerateContour();test(TryCloseTab(a,d=>Departure.Discard),"Close owner while generating a contour.");
                await closing;resultPages.SelectedTab=contourPage;
                test(Active==b&&contourPlot.View==null&&b.Science.Contour.View==null,"Late result after closing cannot bleed into another tab.");
                status=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,failure??("PASS native fiber contour assertions: "+count+"\n"+
                    new JavaScriptSerializer{MaxJsonLength=12*1024*1024}.Serialize(records)));}catch{status=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=status;Close();
            }
        };
    }
}

