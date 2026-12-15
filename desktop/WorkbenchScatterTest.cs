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
    private async Task<ScatterSpec> TestScatterPicker(string file,Action<bool,string> test)
    {
        using(var dlg=new ScatterDialog(false,file,InspectMappedColumns){Opacity=0})
        {
            dlg.Show(this);
            var fields=dlg.Controls.OfType<TableLayoutPanel>().Single();
            var x=(ComboBox)fields.Controls["xy-x-column"];
            var y=(ComboBox)fields.Controls["xy-y-column"];
            var xUnit=(TextBox)fields.Controls["xy-x-unit"];
            var yUnit=(TextBox)fields.Controls["xy-y-unit"];
            var plot=fields.Controls.OfType<FlowLayoutPanel>().Single().Controls["xy-apply"];
            test(!plot.Enabled&&!x.Enabled,"Do not infer an X/Y binding before inspecting the file.");
            await dlg.Inspect();
            test(x.Items.Cast<string>().SequenceEqual(new[]{"1 · 编号 note","2 · 感应, X","3 · 输出 \"Y\""})&&x.SelectedIndex==-1&&y.SelectedIndex==-1,
                "Inspect actual UTF-8 decoded physical headers, including commas and doubled quote.");
            x.SelectedIndex=1;y.SelectedIndex=1;xUnit.Text="m";yUnit.Text="V";
            test(!plot.Enabled,"One physical column cannot be both axes.");
            y.SelectedIndex=2;yUnit.Clear();
            test(!plot.Enabled,"Both independent axis units require an explicit entry.");
            yUnit.Text="V";
            test(plot.Enabled,"Distinct X and Y with explicit separate units enable preview.");
            ((Button)plot).PerformClick();dlg.Hide();
            test(dlg.Spec!=null&&dlg.Spec.X==2&&dlg.Spec.Y==3&&dlg.Spec.XUnit=="m"&&dlg.Spec.YUnit=="V",
                "Use actual native dialog mapping.");
            return dlg.Spec;
        }
    }

    private async Task<ScatterSpec> TestScatterSpec(string file,string delimiter="comma",bool header=true)
    {
        var columns=await InspectMappedColumns(file,delimiter,header,CancellationToken.None);
        return new ScatterSpec(delimiter,header,1,2,"1","V",columns);
    }

    private static object ScatterEvidence(ScatterSnapshot view)
    {
        return new {rows=view.Rows,missing_x_only=view.MissingX,missing_y_only=view.MissingY,missing_both=view.MissingBoth,
            x=new {column=view.Spec.X,name=view.Spec.XName,unit=view.Spec.XUnit},
            y=new {column=view.Spec.Y,name=view.Spec.YName,unit=view.Spec.YUnit},
            pairs=view.Pairs.Select(p=>new {row=p.Row,x=NarrowPlotExport.Bits(p.X),y=NarrowPlotExport.Bits(p.Y)}).ToArray()};
    }

    private async Task SaveScatterPair(DocumentTab doc,string target,Action<bool,string> test)
    {
        foreach(bool vector in new[]{false,true})
        {
            var image=FreezeFiberPng(doc,true);
            test(image.Scatter!=null&&image.Scatter.View==doc.Science.Scatter.View&&
                image.Scatter.Frame.Selection==doc.Science.Scatter.Selected,"Export captures this real chart and physical row selection.");
            using(var request=new FiberPngRequest(doc,image,vector))
            {
                string path=target+(vector?".svg":".png");
                test(await SaveFiberPng(request,path)&&File.Exists(path),"Native save must write the matching XY figure.");
            }
        }
    }

    private void InspectPolarWindow(Action<PolarScatterDialog> inspect)
    {
        Exception failure=null;
        bool inspected=false;
        BeginInvoke(new Action(()=>{
            var dialog=Application.OpenForms.OfType<PolarScatterDialog>().SingleOrDefault();
            try
            {
                if(dialog==null)throw new InvalidDataException("The Polar view button did not open its native dialog.");
                inspect(dialog);inspected=true;
            }
            catch(Exception error){failure=error;}
            finally{if(dialog!=null)dialog.Close();}
        }));
        scatterPolar.PerformClick();
        if(failure!=null)throw new InvalidDataException("Native polar assertions did not pass.",failure);
        if(!inspected)throw new InvalidDataException("No native polar window was inspected.");
    }

    private async Task<object> TestPolar(string folder,Action<bool,string> check)
    {
        int assertions=0;
        var groups=new List<string>();
        Action<bool,string> test=(ok,msg)=>{check(ok,msg);assertions++;};
        Func<string,string[],string> fixture=(name,lines)=>{
            string path=Path.Combine(folder,name+".csv");
            using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None))
            using(var output=new StreamWriter(file,new System.Text.UTF8Encoding(false)))
                foreach(string line in lines)output.WriteLine(line);
            return path;
        };
        Func<string,string,Task> load=async(path,unit)=>{
            var cols=await InspectMappedColumns(path,"comma",true,CancellationToken.None);
            await LoadScatter(path,new ScatterSpec("comma",true,1,2,unit,"V",cols));
        };
        test(scatterPolar.Enabled,"Polar native entry is enabled only for frozen data.");
        test(scatterPlot.View.Spec.XUnit!="deg"&&scatterPlot.View.Spec.XUnit!="rad","The existing dimensionless fixture has no explicit angle.");
        InspectPolarWindow(w=>test(w.Model==null&&w.Plot==null&&w.Info.Text.Contains("deg or rad"),"Do not infer an angle unit from values."));
        string rad=fixture("polar-radians",new[]{"phase,magnitude","0,3","1.5707963267948966,3","6.283185307179586,3"});
        await load(rad,"rad");
        InspectPolarWindow(w=>{
            test(w.Model!=null&&!w.Model.Degrees&&w.Info.Text.Contains("phase [rad]")&&w.Info.Text.Contains("magnitude [V]"),
                "Explicit radian declaration and radius unit reach native axes.");
            var center=new PointF(50,50);
            test(w.Model.Source.Pairs[1].X==Math.PI/2&&w.Model.At(1,center,10)==new PointF(50,40)&&
                w.Model.At(0,center,10)==w.Model.At(2,center,10),"Radian inputs are kept in their recorded scale, not converted twice.");
        });
        groups.Add("explicit-units");

        string deg=fixture("polar-degrees",new[]{"phase,magnitude","0,2","90,1","180,2","270,1","360,2","-90,1",",2","180,","720,2","30,-0"});
        await load(deg,"deg");
        var doc=Active;var view=doc.Science.Scatter.View;
        test(view.Spec.XUnit=="deg"&&view.Pairs.Count==8&&view.Rows==10&&view.MissingX==1&&view.MissingY==1&&view.MissingBoth==0,
            "Real CLI projection keeps only original complete pairs and frozen missing counts.");
        var rows=view.Pairs.Select(p=>p.Row).ToArray();
        test(rows.SequenceEqual(new[]{2,3,4,5,6,7,10,11})&&view.Pairs[4].X==360&&BitConverter.DoubleToInt64Bits(view.Pairs[7].Y)==Int64.MinValue,
            "Polar source preserves physical row, unwrapped degree value and signed zero.");
        HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
        string oldCursor=scatterCursor.Text;
        int oldSelected=doc.Science.Scatter.Selected;
        using(var locked=new FileStream(deg,FileMode.Open,FileAccess.Read,FileShare.None))
        InspectPolarWindow(w=>{
            test(w.Visible&&w.Plot!=null&&w.Source==view&&w.Model.Source==view,"Real modal only accepts a previously frozen snapshot.");
            test(!w.Controls.OfType<FlowLayoutPanel>().SelectMany(c=>c.Controls.OfType<Button>()).Any(b=>b.Text.Contains("PNG")||b.Text.Contains("SVG")),
                "Polar has no export control or implicit XY export.");
            test(w.Info.Text.Contains("phase [deg]")&&w.Info.Text.Contains("magnitude [V]")&&w.Info.Text.Contains("Outer ring radius = 2 V")&&
                w.Info.Text.Contains("2 missing rows omitted"),"State units, linear scale and missing rows on the actual figure.");
            using(var image=new Bitmap(w.Plot.Width,w.Plot.Height))
            {
                w.Plot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                var c=w.Plot.Center;float r=w.Plot.PlotRadius;
                Func<int,PointF> p=i=>w.Model.At(i,c,r);
                test(r>80&&p(0)==new PointF(c.X+r,c.Y)&&p(1)==new PointF(c.X,c.Y-r/2)&&
                    p(2)==new PointF(c.X-r,c.Y)&&p(3)==new PointF(c.X,c.Y+r/2),"Actual projection uses 0 right, 90 up and equal aspect, no radius rescale by axis.");
                test(p(0)==p(4)&&p(0)==p(6)&&p(3)==p(5)&&p(7)==c,"Whole turns coincide, negative angle wraps and zero is the center.");
                groups.Add("orientation-and-wrap");
                foreach(int i in new[]{0,1,2,3,7})
                {
                    var q=p(i);
                    var box=Rectangle.Round(new RectangleF(q.X-4,q.Y-4,8,8));
                    test(FindColor(image,box,w.Plot.MarkerInk,8,1),"GDI paints the real point at source row "+rows[i]+".");
                }
                var noPair=Rectangle.Round(new RectangleF(c.X-r/4-3,c.Y-r/4-3,6,6));
                test(!FindColor(image,noPair,w.Plot.MarkerInk,0,1),"Missing rows and connection paths do not fabricate points.");
                var q0=p(0);
                var click=new Point((int)Math.Round(q0.X),(int)Math.Round(q0.Y));
                var pointer=SurfacePointer(click);
                HistoryTestMessage(w.Plot.Handle,0x0201,new IntPtr(1),pointer);
                test(w.Readout.Text.Contains("Source row 2")&&w.Readout.Text.Contains("angle 0 deg")&&w.Readout.Text.Contains("rows within pick radius: 3"),
                    "Real click chooses the first of three overlapping source rows.");
                HistoryTestMessage(w.Plot.Handle,0x0201,new IntPtr(1),pointer);
                test(w.Readout.Text.Contains("Source row 6")&&w.Readout.Text.Contains("angle 360 deg"),"Repeat click recovers the exact second angle, not reduced angle.");
                HistoryTestMessage(w.Plot.Handle,0x0201,new IntPtr(1),pointer);
                test(w.Readout.Text.Contains("Source row 10")&&w.Readout.Text.Contains("angle 720 deg"),"Third overlapping physical source row is still reachable.");
                HistoryTestMessage(w.Plot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(w.Readout.Text.Contains("Source row 11")&&w.Readout.Text.Contains("radius -0 V"),"Arrow key advances to exact signed zero on the next source row.");
                HistoryTestMessage(w.Plot.Handle,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
                test(w.Readout.Text.Contains("Source row 2"),"Home returns the first retained row.");
            }
            groups.Add("source-row-exact-pick");groups.Add("frozen-without-source");
        });
        test(scatterPlot.View==view&&doc.Science.Scatter.Selected==oldSelected&&scatterCursor.Text==oldCursor&&scatterPng.Enabled&&scatterSvg.Enabled,
            "Closing polar leaves XY rendering, point selection and export intact.");
        var export=FreezeFiberPng(doc,true);
        test(export.Scatter.View==view&&export.Scatter.Frame.Selection==oldSelected&&export.Scatter.View.Spec.XName=="phase",
            "XY export capture is unchanged and uses original pairs, not their polar projection.");
        groups.Add("xy-unchanged");

        string invalid=fixture("polar-negative",new[]{"phase,magnitude","0,2","10,-1","0,0"});
        await load(invalid,"deg");
        InspectPolarWindow(w=>test(w.Model==null&&w.Plot==null&&w.Info.Text.Contains("Negative radius at source row 3"),
            "Reject the entire polar view for a negative radius and report the original row."));
        invalid=fixture("polar-bounds",new[]{"phase,magnitude","360000001,1"});
        await load(invalid,"deg");
        InspectPolarWindow(w=>test(w.Model==null&&w.Plot==null&&w.Info.Text.Contains("source row 2")&&w.Info.Text.Contains("1,000,000 turns"),
            "Reject angles outside the supported reduction range without computing a misleading marker."));
        string empty=fixture("polar-missing",new[]{"phase,magnitude",",3","3,",","});
        await load(empty,"rad");
        InspectPolarWindow(w=>test(w.Model!=null&&w.Plot!=null&&w.Source.Pairs.Count==0&&w.Model.Radius==0&&w.Info.Text.Contains("3 missing rows omitted"),
            "A fully missing source produces no polar observations and no invented radius scale."));
        groups.Add("negative-and-missing");
        return new {status="pass",assertions=assertions,groups=groups.ToArray(),rows=rows};
    }

    internal void SelfTestScatter(string folder,string aPath,string bPath,string result)
    {
        Opacity=0;ShowInTaskbar=false;ClientSize=new Size(1320,850);
        Shown+=async(s,e)=>{
            int count=0,exit=2;string failure=null;
            var records=new Dictionary<string,object>(StringComparer.Ordinal);
            var at=new Func<string,string>(name=>Path.Combine(folder,name));
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);count++;};
            try
            {
                test(await OpenProject(aPath,null,false),"Open the first synthetic graph.");
                var a=Active;resultPages.SelectedTab=scatterPage;
                test(scatterOpen.Enabled&&!scatterReload.Enabled&&scatterPlot.View==null&&!scatterPng.Enabled&&!scatterSvg.Enabled&&!scatterPolar.Enabled,"Real scatter tab starts empty.");
                var spec=await TestScatterPicker(at("配对 & XY.csv"),test);
                await LoadScatter(at("配对 & XY.csv"),spec);
                var mixed=a.Science.Scatter.View;
                test(mixed!=null&&mixed.Pairs.Count==7&&mixed.Rows==10&&mixed.MissingX==1&&mixed.MissingY==1&&mixed.MissingBoth==1,
                    "Actual pair and disjoint missing counts cover all original source data rows.");
                test(mixed.Pairs.Select(p=>p.Row).SequenceEqual(new[]{2,3,4,5,9,10,11})&&
                    mixed.Pairs[0].X==2&&mixed.Pairs[1].X==-1&&mixed.Pairs[2].X==2&&mixed.Pairs[3].X==2,
                    "Do not impose time ordering or collapse duplicate X values.");
                test(BitConverter.DoubleToInt64Bits(mixed.Pairs[5].X)==Int64.MinValue&&mixed.Pairs[6].X==Double.Epsilon&&mixed.Pairs[6].Y==-2e-35,
                    "Retain signed zero and real subnormal/very small readings.");
                test(scatterStatus.Text.Contains("7 complete pairs of 10")&&scatterStatus.Text.Contains("PNG and SVG")&&scatterPng.Enabled&&scatterSvg.Enabled,
                    "The real page states data coverage and enables both actual figure exports.");
                records["mixed"]=ScatterEvidence(mixed);
                using(var image=new Bitmap(scatterPlot.Width,scatterPlot.Height))
                {
                    scatterPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    var rect=scatterPlot.PlotBounds;
                    test(rect.Width>300&&rect.Height>=43,"Actual WinForms paint has its own axis rectangle: "+rect+" control "+scatterPlot.Size);
                    var physical=mixed.Point(mixed.Pairs[1],rect);
                    test(physical.X==rect.Left&&Math.Abs(physical.Y-(rect.Bottom-12*rect.Height/15d))<.001,
                        "Linear axis maps independent X=-1 m, Y=7 V physical observation.");
                    var inside=mixed.Point(mixed.Pairs[5],rect);
                    var painted=Rectangle.Round(new RectangleF(inside.X-5,inside.Y-5,10,10));
                    test(FindColor(image,painted,scatterPlot.MarkerInk,8,1),"Paint must put the marker at the projected physical coordinate.");
                    var gap=mixed.Point(new ScatterPair(0,.5,8.5),rect);
                    test(!FindColor(image,Rectangle.Round(new RectangleF(gap.X-5,gap.Y-5,10,10)),scatterPlot.MarkerInk,1,1),
                        "No colored connection is drawn between two observed pairs.");
                    var p=mixed.Point(mixed.Pairs[0],rect);
                    var click=new Point((int)Math.Round(p.X),(int)Math.Round(p.Y));
                    HistoryTestMessage(scatterPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(click));
                    test(scatterCursor.Text.Contains("Source row 2")&&scatterCursor.Text.Contains("coincident rows at this coordinate: 2"),
                        "Real click identifies the first coincident source row and count.");
                    HistoryTestMessage(scatterPlot.Handle,0x0201,new IntPtr(1),SurfacePointer(click));
                    test(scatterCursor.Text.Contains("Source row 5"),"Clicking the same visible position cycles the other real observation.");
                    HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                    test(scatterCursor.Text.Contains("Source row 9"),"Keyboard moves to the next actually retained row.");
                }
                HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                test(scatterCursor.Text.Contains("Source row 5"),"Freeze the second physical row at the coincident coordinate.");
                using(var lockSource=new FileStream(at("配对 & XY.csv"),FileMode.Open,FileAccess.Read,FileShare.None))
                    await SaveScatterPair(a,at("mixed"),test);
                string saved=at("mixed.svg");byte[] before=File.ReadAllBytes(saved);
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                    test(!await SaveFiberPng(request,saved)&&File.ReadAllBytes(saved).SequenceEqual(before),
                        "Existing export bytes cannot be overwritten.");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("stale-coincident.svg");
                    HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
                    test(scatterCursor.Text.Contains("Source row 2")&&!await SaveFiberPng(request,path)&&!File.Exists(path),
                        "A different source row is not the same selection, even if the numeric position coincides.");
                }
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true)))
                {
                    var path=at("changed-point.png");var rendering=SaveFiberPng(request,path);
                    HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                    HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                    test(!await rendering&&!File.Exists(path),"Change and restore selection must still cancel an in-flight PNG.");
                }
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("explicit-cancel.svg");var rendering=SaveFiberPng(request,path);
                    scatterCancel.PerformClick();
                    test(!await rendering&&!File.Exists(path),"Native Cancel leaves no XY figure file.");
                }
                for(int i=0;i<4;i++)HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(scatterCursor.Text.Contains("Source row 9"),"Preserve the previous keyboard position for tab restore.");
                test(await OpenProject(bPath,null,false),"Open the other synthetic graph.");
                var b=Active;
                test(b.Science.Scatter.View==null&&scatterPlot.View==null,"An unrelated tab never sees the first table.");
                documentTabs.SelectedTab=a.Page;resultPages.SelectedTab=scatterPage;
                test(scatterPlot.View==mixed&&scatterCursor.Text.Contains("Source row 9"),"Returning to the owner restores its selection.");
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("inactive.svg");var rendering=SaveFiberPng(request,path);
                    documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                    test(!await rendering&&!File.Exists(path),"An active-tab round trip must not resume a stale figure save.");
                }
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("hidden-page.svg");var rendering=SaveFiberPng(request,path);
                    resultPages.SelectedTab=sciencePage;resultPages.SelectedTab=scatterPage;
                    test(!await rendering&&!File.Exists(path),"Exiting the XY viewport cancels pending publication.");
                }
                var late=LoadScatter(at("配对 & XY.csv"),spec);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;await late;
                test(a.Science.Scatter.View==mixed&&b.Science.Scatter.View==null,"Switching away and back cannot revalidate a pending data request.");
                var pane=LoadScatter(at("配对 & XY.csv"),spec);
                resultPages.SelectedTab=sciencePage;resultPages.SelectedTab=scatterPage;await pane;
                test(a.Science.Scatter.View==mixed,"Leaving the XY results pane cancels a pending snapshot.");
                var cancel=LoadScatter(at("配对 & XY.csv"),spec);
                scatterCancel.PerformClick();await cancel;
                test(a.Science.Scatter.View==mixed&&scatterStatus.Text.Contains("canceled"),"Native Cancel leaves the last frozen plot intact.");
                var edit=LoadScatter(at("配对 & XY.csv"),spec);
                source.AppendText(Environment.NewLine+"# edit in isolated scatter fixture");await edit;
                test(a.Science.Scatter.View==mixed,"Editing the owner revision cannot receive a late result.");

                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("changed-revision.svg");var rendering=SaveFiberPng(request,path);
                    source.AppendText(Environment.NewLine+"# edited while rendering XY");
                    test(!await rendering&&!File.Exists(path),"Model draft revision invalidates pending XY output.");
                }
                using(var request=new FiberPngRequest(a,FreezeFiberPng(a,true),true))
                {
                    var path=at("reloading.svg");var rendering=SaveFiberPng(request,path);
                    await LoadScatter(at("changed.csv"),spec);
                    test(!await rendering&&!File.Exists(path),"Reading a new source invalidates the previous save, even when the new file is rejected.");
                }
                test(scatterPlot.View==mixed&&scatterStatus.Text.Contains("layout changed"),"A changed physical column order invalidates a stale mapping.");
                foreach(var pair in new[]{new[]{"bad","expected finite"},new[]{"underflow","underflows"},new[]{"width","field count"},
                    new[]{"quote","quoting"},new[]{"over-pairs","4096 complete pairs"},new[]{"over-rows","100000 source data rows"}})
                {
                    string f=at(pair[0]+".csv");var mapping=await TestScatterSpec(f);
                    await LoadScatter(f,mapping);
                    test(scatterPlot.View==mixed&&scatterStatus.Text.Contains(pair[1]),
                        "Invalid "+pair[0]+" must report the actual diagnostic and preserve the old frozen pair set: "+scatterStatus.Text);
                }
                var badUnit=new ScatterSpec("comma",true,2,3,"notarealunit","V",spec.Layout);
                await LoadScatter(at("配对 & XY.csv"),badUnit);
                test(scatterPlot.View==mixed&&scatterStatus.Text.Contains("recognized units"),
                    "Unknown units are rejected by the Rust engine.");
                await LoadScatter(at("over-bytes.csv"),spec);
                test(scatterPlot.View==mixed&&scatterStatus.Text.Contains("16 MiB"),"Reject input larger than the explicit byte limit.");

                var constantFile=at("constant.tsv");
                await LoadScatter(constantFile,await TestScatterSpec(constantFile,"tab",false));
                var constant=scatterPlot.View;
                test(constant!=null&&constant.Pairs.Count==3&&constant.Pairs[0].Row==1&&constant.Spec.XName=="Column 1",
                    "No-header TSV retains its first physical data line.");
                using(var image=new Bitmap(scatterPlot.Width,scatterPlot.Height))
                {
                    scatterPlot.DrawToBitmap(image,new Rectangle(Point.Empty,image.Size));
                    var r=scatterPlot.PlotBounds;var p=constant.Point(constant.Pairs[0],r);
                    test(p.X==r.Left+r.Width/2f&&p.Y==r.Top+r.Height/2f&&
                        FindColor(image,Rectangle.Round(new RectangleF(p.X-5,p.Y-5,10,10)),scatterPlot.MarkerInk,8,1),
                        "Both constant axes center a genuine observation and paint it.");
                }
                records["constant"]=ScatterEvidence(constant);
                await SaveScatterPair(a,at("constant"),test);
                foreach(string mode in new[]{"empty","extreme","limit"})
                {
                    string f=at(mode+".csv");await LoadScatter(f,await TestScatterSpec(f,mode=="extreme"?"semicolon":"comma"));
                    var v=scatterPlot.View;
                    test(v!=null&&v.Path==f,"Actual "+mode+" data replaces only this tab's current snapshot.");
                    using(var bitmap=new Bitmap(scatterPlot.Width,scatterPlot.Height))
                    {
                        scatterPlot.DrawToBitmap(bitmap,new Rectangle(Point.Empty,bitmap.Size));
                        var r=scatterPlot.PlotBounds;
                        if(mode=="extreme"){
                            var p=v.Point(v.Pairs[2],r);
                            test(v.Pairs.Count==3&&v.XLow==-Double.MaxValue&&v.XHigh==Double.MaxValue&&
                                v.YLow==-Double.MaxValue&&v.YHigh==Double.MaxValue&&
                                p.X==r.Left+r.Width/2f&&p.Y==r.Top+r.Height/2f,
                                "Opposite largest finite endpoints must not overflow the viewport or shift zero.");
                        }else if(mode=="empty"){
                            test(v.Pairs.Count==0&&v.Rows==3&&!r.IsEmpty&&v.MissingBoth==1,
                                "No complete coordinate pairs means no plotted fictional zero.");
                        }else{
                            test(v.Pairs.Count==4096&&v.Pairs[4095].Row==4097&&!r.IsEmpty,
                                "All 4096 complete observations are kept and the viewport paints at the exact limit.");
                        }
                    }
                    records[mode]=ScatterEvidence(v);
                    if(mode=="extreme")
                    {
                        HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.End),new IntPtr(1));
                        test(scatterCursor.Text.Contains("Source row 4"),"Select zero between opposite maximum finite endpoints.");
                    }
                    else if(mode=="limit")
                    {
                        HistoryTestMessage(scatterPlot.Handle,0x0100,new IntPtr((int)Keys.End),new IntPtr(1));
                        test(scatterCursor.Text.Contains("Source row 4097"),"Select the last physical source row at the cap.");
                    }
                    await SaveScatterPair(a,at(mode),test);
                }
                records["polar"]=await TestPolar(folder,test);
                var closing=LoadScatter(at("配对 & XY.csv"),spec);
                test(TryCloseTab(a,d=>Departure.Discard),"Close an isolated tab with a pending request.");
                await closing;
                test(Active==b&&scatterPlot.View==null&&b.Science.Scatter.View==null,"Closing the owner cannot attach a plot to another tab.");
                test(await OpenProject(aPath,null,false),"Reopen the same isolated model with a fresh tab identity.");
                var again=Active;resultPages.SelectedTab=scatterPage;
                await LoadScatter(at("配对 & XY.csv"),spec);
                using(var request=new FiberPngRequest(again,FreezeFiberPng(again,true),true))
                {
                    var path=at("closed.svg");var rendering=SaveFiberPng(request,path);
                    test(TryCloseTab(again,d=>Departure.Discard)&&!await rendering&&!File.Exists(path),
                        "Closing the owner cancels pending XY export rather than publishing under another tab.");
                }
                test(Active==b&&scatterPlot.View==null&&!Directory.GetFiles(folder,".ruat-*.tmp").Any(),
                    "No stale plot or uncommitted figure file remains after cancellation.");
                exit=0;
            }
            catch(Exception error){failure=error.ToString();}
            finally
            {
                try{WriteHistoryEvidence(result,failure??("PASS native XY scatter assertions: "+count+"\n"+new JavaScriptSerializer().Serialize(records)));}
                catch{exit=2;}
                foreach(var tab in documents)tab.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
