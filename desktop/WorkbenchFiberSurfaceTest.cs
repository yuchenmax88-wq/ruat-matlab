using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private static IntPtr SurfacePointer(Point p)
    {
        return new IntPtr((p.X&0xffff)|((p.Y&0xffff)<<16));
    }

    private static object SurfaceEvidence(FiberSurfaceVertex v)
    {
        return new {row=v.Series.SourceRow,column=v.Cell.Observation.Column,distance_m=v.Series.Distance,
            time_s=v.Cell.Observation.Time,unit=v.Series.Unit,original=v.Cell.Original,projected=v.Cell.Value,
            origin=v.Cell.Kind.ToString().ToLowerInvariant(),left_s=v.Cell.Left,right_s=v.Cell.Right};
    }


    private void SurfaceStyleClick(int vertex,FiberSurfaceFrame frame)
    {
        var p=frame.Points[vertex].Pixel;
        var click=new Point((int)Math.Round(p.X),(int)Math.Round(p.Y));
        HistoryTestMessage(scienceSurface.Handle,0x0201,new IntPtr(1),SurfacePointer(click));
        HistoryTestMessage(scienceSurface.Handle,0x0202,IntPtr.Zero,SurfacePointer(click));
    }

    private FiberSurfaceFrame TestPaintPreview(FiberDrawMode mode,Action<bool,string> test)
    {
        using(var picture=new Bitmap(scienceSurface.Width,scienceSurface.Height))
        {
            scienceSurface.DrawToBitmap(picture,new Rectangle(Point.Empty,picture.Size));
            var frame=scienceSurface.Frame;
            test(frame!=null&&frame.Mode==mode&&FindColor(picture,frame.Plot,palette.Plot,18,1),
                "Actual paint for "+mode+" contains source geometry, not just axis strokes.");
            return frame;
        }
    }

    private void TestPreviewRotation(FiberDrawMode mode,int vertex,FiberSurfaceFrame before,Action<bool,string> test)
    {
        var camera=Active.Science.Camera;
        var old=before.Points[vertex].Pixel;
        var hwnd=scienceSurface.Handle;
        HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
        HistoryTestMessage(hwnd,0x020A,new IntPtr(120<<16),SurfacePointer(new Point(before.Plot.Left+4,before.Plot.Top+4)));
        var frame=TestPaintPreview(mode,test);
        test(camera.Azimuth!=-0.62&&camera.Zoom>1&&frame.Points[vertex].Pixel!=old&&frame.Scene==before.Scene,
            "The native camera moves geometry, never the underlying source.");
        HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
        test(camera.Azimuth==-0.62&&camera.Zoom==1,"Home resets only the camera.");
    }

    private async Task<object[]> TestSurfaceStyles(DocumentTab owner,string wide,string folder,Action<bool,string> global)
    {
        int checks=0;
        Action<bool,string> test=(ok,name)=>{global(ok,name);checks++;};
        var cfg=owner.Science;var original=cfg.View;var camera=cfg.Camera;var scene=scienceSurface.Scene;
        int remembered=cfg.Channel,when=cfg.Observation;
        int row=original.Series.FindIndex(r=>r.SourceRow==20);
        int hot=scene.Index(original.Series.FindIndex(r=>r.SourceRow==30),2);
        string target=Path.Combine(folder,"preview-must-not-export.svg");

        using(var lockSource=new FileStream(wide,FileMode.Open,FileAccess.Read,FileShare.None))
        {
            scienceChannel.SelectedIndex=row;
            using(var old=new FiberPngRequest(owner,FreezeFiberPng(owner),true))
            {
                var exportTask=SaveFiberPng(old,target);
                scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Curve;
                test(!await exportTask&&!File.Exists(target)&&!await SaveFiberPng(old,target),
                    "Native curve picker cancels obsolete in-progress surface PNG/SVG requests and refuses replay.");
            }
            test(cfg.View==original&&cfg.Camera==camera&&scienceSurface.Scene==scene&&!sciencePng.Enabled&&!scienceSvg.Enabled&&
                scienceStatus.Text.Contains("Preview only"),"Curve uses the frozen source without re-read and shares the scene/camera.");
            var curve=TestPaintPreview(FiberDrawMode.Curve,test);
            test(curve.Edges.Count==1&&curve.BackToFront.Count==4&&
                curve.Edges[0].A==scene.Index(row,2)&&curve.Edges[0].B==scene.Index(row,3),
                "Row 20 has a single continuous observed edge; no span across its opt-in estimate.");
            int end=curve.Edges[0].B;
            SurfaceStyleClick(end,curve);
            test(cfg.Channel==row&&cfg.Observation==3&&scienceCursor.Text.Contains("row 20 col 5")&&
                scienceCursor.Text.Contains("37 degC"),"Curve endpoint pick uses the true physical row, column, value and unit.");
            TestPreviewRotation(FiberDrawMode.Curve,end,curve,test);
            var curveProof=new {checks,selectedRow=20,segments=curve.Edges.Count,
                pairs=curve.Edges.Select(x=>new[]{scene.Vertices[x.A].Cell.Observation.Column,scene.Vertices[x.B].Cell.Observation.Column}).ToArray(),
                picked=SurfaceEvidence(scene.Vertices[end])};
            checks=0;

            scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Scatter;
            var scatter=TestPaintPreview(FiberDrawMode.Scatter,test);
            bool frozen=false;
            try{FreezeFiberPng(owner);}catch(InvalidOperationException){frozen=true;}
            test(frozen&&!scienceSvg.Enabled&&!sciencePng.Enabled&&scatter.Scene==scene&&scatter.Edges.Count==0&&
                scatter.BackToFront.Count==236,"Scatter is a preview of individual source cells only, not a surface or a silent export.");
            test(scatter.BackToFront.Count(i=>scene.Vertices[i].Cell.Kind==LegacyCellKind.Missing)==scene.Missing&&
                scatter.BackToFront.Where(i=>scene.Vertices[i].Cell.Kind==LegacyCellKind.Missing).All(i=>
                    scene.Vertices[i].Cell.Original==null&&scene.Vertices[i].Cell.Value==null&&scene.Vertices[i].Z==-1),
                "Missing scatter markers are anchored on the floor and never a numeric reading.");
            SurfaceStyleClick(hot,scatter);
            test(cfg.Channel==scene.Vertices[hot].Sensor&&cfg.Observation==2&&scienceCursor.Text.Contains("400 degC"),
                "Scatter can pick a suspect raw cell with its original provenance.");
            TestPreviewRotation(FiberDrawMode.Scatter,hot,scatter,test);
            var scatterProof=new {checks,observed=scene.Observed,suspect=scene.Suspect,estimated=scene.Estimated,missing=scene.Missing,
                picked=SurfaceEvidence(scene.Vertices[hot])};
            checks=0;

            scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Wireframe;
            var mesh=TestPaintPreview(FiberDrawMode.Wireframe,test);
            var expected=new HashSet<Tuple<int,int>>();
            for(int r=0;r+1<scene.SensorCount;r++)
            for(int col=0;col+1<scene.ObservationCount;col++)
            {
                int a=scene.Index(r,col),b=a+1,c=scene.Index(r+1,col),d=c+1;
                if(new[]{a,b,c,d}.Any(i=>scene.Vertices[i].Cell.Kind!=LegacyCellKind.Observed))continue;
                foreach(var p in new[]{Tuple.Create(a,b),Tuple.Create(a,c),Tuple.Create(b,d),Tuple.Create(c,d)})
                    expected.Add(p);
            }
            test(mesh.Edges.Count==381&&mesh.Edges.All(e=>expected.Remove(Tuple.Create(e.A,e.B)))&&expected.Count==0&&
                mesh.BackToFront.All(i=>scene.Vertices[i].Cell.Kind==LegacyCellKind.Observed),
                "All 381 visible grid borders are verified once; no diagonal, masked cells or duplicate edge.");
            test(!mesh.BackToFront.Contains(hot)&&mesh.Scene==scene&&!sciencePng.Enabled&&!scienceSvg.Enabled,
                "A suspect vertex is not part of the wire mesh, and the same frozen scene remains active.");
            int chosen=mesh.BackToFront.First(i=>{
                var p=Point.Round(mesh.Points[i].Pixel);
                return mesh.Pick(p)==i;
            });
            SurfaceStyleClick(chosen,mesh);
            var v=scene.Vertices[chosen];
            test(cfg.Channel==v.Sensor&&cfg.Observation==v.Observation&&scienceCursor.Text.Contains("row "+v.Series.SourceRow),
                "Native wireframe picks an exposed original observed node.");
            TestPreviewRotation(FiberDrawMode.Wireframe,chosen,mesh,test);
            scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Surface;
            using(var modalCapture=new FiberPngRequest(owner,FreezeFiberPng(owner),true))
            {
                test(MatchesFiberPng(modalCapture),"Fresh old-surface capture initially fits the current viewport.");
                scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Wireframe;
                scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Surface;
                test(!MatchesFiberPng(modalCapture),"Returning to Surface cannot revive a captured pre-switch export.");
            }
            int invalidated=0;
            InvalidateEventHandler watch=(s,e)=>invalidated++;
            scienceSurface.Invalidated+=watch;
            try{scienceFiberStyle.SelectedIndex=(int)FiberDrawMode.Wireframe;}
            finally{scienceSurface.Invalidated-=watch;}
            test(invalidated>0&&scienceSurface.Frame==null&&scienceSurface.Mode==FiberDrawMode.Wireframe,
                "Native mode change queued a new paint and discarded the previous geometry frame before any bitmap request.");
            string raw=source.Text;
            source.AppendText(Environment.NewLine+"# test invalidates a preview selection");
            test(cfg.SurfaceStyle==FiberDrawMode.Surface&&scienceSurface.Mode==FiberDrawMode.Surface&&
                sciencePng.Enabled&&scienceSvg.Enabled&&cfg.View==original&&cfg.Camera==camera,
                "Source edit destroys the extra mode and returns to only the old surface exporter.");
            source.Text=raw;
            scienceChannel.SelectedIndex=remembered;scienceObservation.SelectedIndex=when;
            var wireProof=new {checks,edges=mesh.Edges.Count,completeQuads=scene.Faces.Count/2,diagonal="none",
                pairs=mesh.Edges.Select(x=>new[]{scene.Vertices[x.A].Series.SourceRow,scene.Vertices[x.A].Cell.Observation.Column,
                    scene.Vertices[x.B].Series.SourceRow,scene.Vertices[x.B].Cell.Observation.Column}).ToArray(),picked=SurfaceEvidence(v)};
            return new object[]{curveProof,scatterProof,wireProof};
        }
    }


    internal void SelfTestFiberSurface(string wide,string overBudget,string modelA,string modelB,string evidence,string imagePath)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            var picks=new List<object>();object[] modes=null;object surfaceSummary=null;int oldChecks=0;
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);checks++;};
            try
            {
                var originals=new Dictionary<string,string>();
                foreach(string file in new[]{wide,overBudget,modelA,modelB})
                    originals[file]=Convert.ToBase64String(SourceHash(file));
                var projected=new LegacyFiberOptions("10","68","+08:00","degC","0","100","6");
                resultPages.SelectedTab=sciencePage;
                test(await OpenProject(modelA,null,false),"First model tab did not open.");
                var a=Active;
                await LoadScienceFile(wide,projected);
                var view=a.Science.View;
                test(view!=null&&view.Legacy!=null&&scienceMode.Enabled&&sciencePlot.Visible&&!scienceSurface.Visible,
                    "The verified snapshot must be eligible without replacing the default 2D plot.");
                int originalSplit=resultSplit.SplitterDistance,originalPreference=layoutPreference.Top;
                scienceMode.PerformClick();
                test(a.Science.SurfaceMode&&scienceSurface.Visible&&!sciencePlot.Visible&&scienceSurface.Scene.Source==view&&
                    scienceStatus.Text.Contains("Physical rows 10–68")&&resultSplit.SplitterDistance<originalSplit&&
                    layoutPreference.Top==originalPreference,
                    "The actual 3D toggle should show the identical frozen snapshot, not regenerate input.");
                var scene=scienceSurface.Scene;
                var camera=a.Science.Camera;
                test(scene.Vertices.Length==236&&scene.Faces.Count==316&&scene.Observed==229&&scene.Suspect==1&&
                    scene.Estimated==1&&scene.Missing==5,"Incorrect independent mesh topology or origin tally.");
                foreach(var face in scene.Faces)
                {
                    var u=scene.Vertices[face.A];var v=scene.Vertices[face.B];var w=scene.Vertices[face.C];
                    int lowSensor=Math.Min(u.Sensor,Math.Min(v.Sensor,w.Sensor));
                    int highSensor=Math.Max(u.Sensor,Math.Max(v.Sensor,w.Sensor));
                    int lowTime=Math.Min(u.Observation,Math.Min(v.Observation,w.Observation));
                    int highTime=Math.Max(u.Observation,Math.Max(v.Observation,w.Observation));
                    if(highSensor!=lowSensor+1||highTime!=lowTime+1||
                        scene.Vertices[scene.Index(lowSensor,lowTime)].Cell.Kind!=LegacyCellKind.Observed||
                        scene.Vertices[scene.Index(lowSensor,highTime)].Cell.Kind!=LegacyCellKind.Observed||
                        scene.Vertices[scene.Index(highSensor,lowTime)].Cell.Kind!=LegacyCellKind.Observed||
                        scene.Vertices[scene.Index(highSensor,highTime)].Cell.Kind!=LegacyCellKind.Observed)
                        throw new InvalidDataException("A drawn 3D face crosses a missing, suspect, estimated, or nonadjacent cell.");
                }
                test(scene.Vertices[scene.Index(0,0)].X==-1&&scene.Vertices[scene.Index(0,3)].X==1&&
                    Math.Abs(scene.Vertices[scene.Index(0,1)].X-(-3.0/7.0))<1e-14&&
                    Math.Abs(scene.Vertices[scene.Index(0,2)].X-(3.0/7.0))<1e-14&&
                    scene.Vertices[scene.Index(0,0)].Y==-1&&scene.Vertices[scene.Index(58,0)].Y==1&&
                    scene.MinDistance==16&&scene.MaxDistance==45&&scene.MaxValue==400,
                    "Native geometry must reflect actual irregular elapsed seconds, meters, and readings, not array indices.");
                test(scienceSurface.TimeHeading.Contains("2026-12-14 15:59:58.000000Z")&&
                    scienceSurface.RangeHeading.Contains("16 … 45 m")&&scienceSurface.RangeHeading.Contains("[degC]"),
                    "Native axes must include actual UTC basis and physical units.");
                using(var bitmap=new Bitmap(scienceSurface.Width,scienceSurface.Height))
                {
                    scienceSurface.DrawToBitmap(bitmap,new Rectangle(0,0,bitmap.Width,bitmap.Height));
                    var plot=scienceSurface.Frame.Plot;
                    int blended=0;
                    var bg=palette.Surface;var fg=palette.Plot;
                    Func<int,int,int> blend=(a0,b0)=>(a0*191+b0*64+127)/255;
                    int red=blend(bg.R,fg.R),green=blend(bg.G,fg.G),blue=blend(bg.B,fg.B);
                    for(int y=plot.Top+2;y<plot.Bottom-3&&blended<12;y++)
                    for(int x=plot.Left+1;x<plot.Right-2&&blended<12;x++)
                    {
                        var pixel=bitmap.GetPixel(x,y);
                        if(Math.Abs(pixel.R-red)<=2&&Math.Abs(pixel.G-green)<=2&&Math.Abs(pixel.B-blue)<=2)blended++;
                    }
                    // Test evidence only, not a product export path.
                    if(!File.Exists(imagePath))bitmap.Save(imagePath,System.Drawing.Imaging.ImageFormat.Png);
                    test(blended>=12,"Expected the actual painted depth-sorted surface fill, not just an axis frame. "+
                        bitmap.Width+"x"+bitmap.Height+", fill pixels="+blended.ToString(CultureInfo.InvariantCulture));
                }
                int hotRow=view.Series.FindIndex(sensor=>sensor.SourceRow==30);
                int hot=scene.Index(hotRow,2);
                var hotPoint=scienceSurface.Frame.Points[hot].Pixel;
                var click=new Point((int)Math.Round(hotPoint.X),(int)Math.Round(hotPoint.Y));
                test(scienceSurface.Frame.Plot.Contains(click)&&!scienceSurface.Frame.Occluded(hot),
                    "The independently known protruding suspect sample should be visible.");
                var hwnd=scienceSurface.Handle;
                HistoryTestMessage(hwnd,0x0201,new IntPtr(1),SurfacePointer(click));
                HistoryTestMessage(hwnd,0x0202,IntPtr.Zero,SurfacePointer(click));
                test(a.Science.Channel==hotRow&&a.Science.Observation==2&&scienceChannel.SelectedIndex==hotRow&&
                    scienceObservation.SelectedIndex==2&&scienceCursor.Text.Contains("row 30 col 4")&&
                    scienceCursor.Text.Contains("raw outside threshold 400 degC"),
                    "Clicking a real painted point must pick its exact cell and synchronized selectors.");
                picks.Add(SurfaceEvidence(scene.Vertices[hot]));
                int estimated=view.Series.FindIndex(sensor=>sensor.SourceRow==20);
                scienceChannel.SelectedIndex=estimated;scienceObservation.SelectedIndex=1;
                var fill=scene.Vertices[scene.Index(estimated,1)];
                test(fill.Cell.Original==null&&fill.Cell.Value==32&&fill.Cell.Left.HasValue&&fill.Cell.Right.HasValue&&
                    scienceCursor.Text.Contains("original missing, linear estimate 32 degC")&&scienceCursor.Text.Contains("16:00:03.000000Z"),
                    "The selected explicit estimate needs its actual anchors and absent original.");
                picks.Add(SurfaceEvidence(fill));
                int missing=view.Series.FindIndex(sensor=>sensor.SourceRow==40);
                scienceChannel.SelectedIndex=missing;scienceObservation.SelectedIndex=0;
                var noHeight=scene.Vertices[scene.Index(missing,0)];
                test(noHeight.Z==-1&&noHeight.Cell.Value==null&&noHeight.Cell.Original==null&&
                    scienceCursor.Text.Contains("missing original reading"),"A floor marker must never acquire a temperature.");
                picks.Add(SurfaceEvidence(noHeight));
                int beforeStyles=checks;
                modes=await TestSurfaceStyles(a,wide,Path.GetDirectoryName(evidence),test);
                oldChecks=checks-beforeStyles;

                // Switching geometry intentionally invalidates the paint cache.
                // Repaint the restored default view before reading actual screen coordinates.
                using(var restored=new Bitmap(scienceSurface.Width,scienceSurface.Height))
                    scienceSurface.DrawToBitmap(restored,new Rectangle(Point.Empty,restored.Size));
                test(scienceSurface.Frame!=null&&scienceSurface.Frame.Scene==scene&&scienceSurface.Frame.Mode==FiberDrawMode.Surface,
                    "The restored surface has a freshly painted frame with the original frozen scene.");
                var oldPixel=scienceSurface.Frame.Points[hot].Pixel;
                Point middle=new Point(scienceSurface.Frame.Plot.Left+scienceSurface.Frame.Plot.Width/2,
                    scienceSurface.Frame.Plot.Top+scienceSurface.Frame.Plot.Height/2);
                Point drag=new Point(middle.X+25,middle.Y-13);
                HistoryTestMessage(hwnd,0x0201,new IntPtr(1),SurfacePointer(middle));
                HistoryTestMessage(hwnd,0x0200,new IntPtr(1),SurfacePointer(drag));
                HistoryTestMessage(hwnd,0x0202,IntPtr.Zero,SurfacePointer(drag));
                test(Math.Abs(camera.Azimuth-(-0.62+25*0.012))<1e-12&&Math.Abs(camera.Elevation-(0.54+13*0.012))<1e-12&&
                    a.Science.Channel==missing&&a.Science.View==view,
                    "Drag must rotate the camera without picking a different source point or recalculating the snapshot.");
                HistoryTestMessage(hwnd,0x020A,new IntPtr(120<<16),SurfacePointer(middle));
                test(camera.Zoom>1.1,"The native mouse wheel must zoom.");
                using(var transformed=new Bitmap(scienceSurface.Width,scienceSurface.Height))
                {
                    scienceSurface.DrawToBitmap(transformed,new Rectangle(0,0,transformed.Width,transformed.Height));
                    var after=scienceSurface.Frame.Points[hot].Pixel;
                    test(Math.Abs(after.X-oldPixel.X)>2&&scene.Vertices[hot].Cell.Original==400,
                        "Rotation/zoom must change actual painted coordinates, not the data value.");
                }
                test(scienceSurface.Focus(),"3D viewport should accept keyboard focus.");
                HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Home),new IntPtr(1));
                test(camera.Azimuth==-0.62&&camera.Elevation==0.54&&camera.Zoom==1&&
                    scienceSurface.Scene.Source==view,"Home resets only the camera on the same data.");
                HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                double savedAngle=camera.Azimuth;
                test(savedAngle!=-0.62,"The native arrow-key rotation must be real.");
                scienceMode.PerformClick();
                test(!a.Science.SurfaceMode&&sciencePlot.Visible&&sciencePlot.Trace.Missing==4&&
                    scienceCursor.Text.Contains("missing original reading")&&resultSplit.SplitterDistance==originalSplit&&
                    layoutPreference.Top==originalPreference,"Returning to 2D keeps the same chosen physical row and observation.");
                scienceMode.PerformClick();
                test(a.Science.SurfaceMode&&scienceSurface.Scene.Source==view&&camera.Azimuth==savedAngle,
                    "Re-entering 3D restores the per-document camera.");
                test(await OpenProject(modelB,null,false),"Second native model tab did not open.");
                var b=Active;
                test(scienceSurface.Scene==null&&!scienceSurface.Visible&&b.Science.View==null,
                    "A different tab must not show the first tab's surface or allow stale picking.");
                await LoadScienceFile(overBudget,new LegacyFiberOptions("4","20","source","degC","","",""));
                test(b.Science.View!=null&&b.Science.View.Legacy!=null&&b.Science.View.Rows==512&&b.Science.View.Series.Count==17&&
                    !scienceMode.Enabled&&sciencePlot.Visible&&scienceSurface.Scene==null&&scienceStatus.Text.Contains("8192"),
                    "An 8704-cell snapshot remains valid in 2D without allocating a partial or misleading 3D mesh.");

                documentTabs.SelectedTab=a.Page;
                test(a.Science.View==view&&scienceSurface.Scene.Source==view&&a.Science.Camera.Azimuth==savedAngle,
                    "Switching back restores only A's frozen surface and camera.");
                var pending=LoadScienceFile(wide,new LegacyFiberOptions("40","40","+08:00","degC","","",""));
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                await pending;
                test(a.Science.View==view&&scienceSurface.Scene.Source==view&&a.Science.Camera.Azimuth==savedAngle,
                    "A read canceled by a tab switch must not replace the visible surface.");
                await LoadScienceFile(wide,new LegacyFiberOptions("40","40","+08:00","degC","","",""));
                test(a.Science.View!=view&&scienceSurface.Scene.Source==a.Science.View&&scienceSurface.Scene.Faces.Count==0&&
                    scienceSurface.Scene.Missing==4&&!scienceSurface.Scene.HasValues&&scienceSurface.RangeHeading.Contains("none"),
                    "A new entirely missing source grid shows floor markers and no fabricated readings or faces.");
                test(TryCloseTab(a,d=>Departure.Cancel)&&Active==b&&scienceSurface.Scene==null&&sciencePlot.Visible,
                    "Closing the 3D owner must discard its scene without replacing the other tab's 2D snapshot.");
                await LoadScienceFile(overBudget,new LegacyFiberOptions("4","19","source","degC","","",""));
                test(scienceMode.Enabled&&b.Science.View.Rows*b.Science.View.Series.Count==FiberSurfaceScene.MaxCells,
                    "The exact 8192-cell limit must still be accepted, rather than arbitrarily sampled.");
                scienceMode.PerformClick();
                using(var maxPlot=new Bitmap(scienceSurface.Width,scienceSurface.Height))
                {
                    scienceSurface.DrawToBitmap(maxPlot,new Rectangle(0,0,maxPlot.Width,maxPlot.Height));
                    test(scienceSurface.Frame.Points.Length==8192&&scienceSurface.Scene.Faces.Count==15330&&
                        scienceSurface.Frame.BackToFront.Count==8192+15330,
                        "At the declared limit the actual 3D paint must keep the bounded full grid and all eligible faces.");
                }
                foreach(var file in originals)
                    test(Convert.ToBase64String(SourceHash(file.Key))==file.Value,"A source file was changed.");
                surfaceSummary=new {checks=checks-oldChecks,vertices=scene.Vertices.Length,faces=scene.Faces.Count,diagonal="BC",
                    limitCells=scienceSurface.Frame.Points.Length,limitFaces=scienceSurface.Scene.Faces.Count,overCells=8704};
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try
                {
                    var serializer=new JavaScriptSerializer();
                    WriteHistoryEvidence(evidence,error??("PASS native fiber surface assertions: "+checks+"\n"+serializer.Serialize(picks)+
                        "\n"+serializer.Serialize(modes==null?null:new {surface=surfaceSummary,curve=modes[0],scatter=modes[1],wireframe=modes[2]})));
                }
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
