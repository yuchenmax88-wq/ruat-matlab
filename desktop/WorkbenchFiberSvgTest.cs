using System;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task<bool> SaveVectorTestPath(string path)
    {
        using(var request=new FiberPngRequest(Active,FreezeFiberPng(Active),true))
            return await SaveFiberPng(request,path);
    }

    internal void SelfTestFiberSvg(string wide,string dense,string left,string right,string folder,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            Func<string,string> at=name=>Path.Combine(folder,name);
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);checks++;};
            try
            {
                resultPages.SelectedTab=sciencePage;
                test(!scienceSvg.Enabled&&!scienceSvg.Visible,"Vector output requires an actual legacy snapshot.");
                test(await OpenProject(left,null,false),"Open first synthetic project.");
                var a=Active;
                var options=new LegacyFiberOptions("10","68","+08:00","degC","0","100","6");
                await LoadScienceFile(wide,options);
                var frozen=a.Science.View;
                test(scienceSvg.Enabled&&scienceSvg.Visible&&sciencePng.Enabled&&frozen!=null,"Real legacy UI did not offer both exports.");
                int row20=frozen.Series.FindIndex(d=>d.SourceRow==20),row30=frozen.Series.FindIndex(d=>d.SourceRow==30);
                scienceChannel.SelectedIndex=row20;scienceObservation.SelectedIndex=1;
                var two=at("二维 (检查).svg");
                test(await SaveVectorTestPath(two)&&scienceStatus.Text.Contains("Saved SVG")&&a.Science.View==frozen,
                    "Actual workbench failed to export the frozen 2D curve.");

                scienceMode.PerformClick();scienceChannel.SelectedIndex=row30;scienceObservation.SelectedIndex=2;
                var native=scienceSurface.Handle;
                HistoryTestMessage(native,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                HistoryTestMessage(native,0x020A,new IntPtr(120<<16),IntPtr.Zero);
                var three=at("三维 & 曲面.svg");
                test(scienceSurface.Scene.Faces.Count==316&&a.Science.Camera.Zoom>1&&await SaveVectorTestPath(three),
                    "Rotated/zoomed 3D vector export did not use the true frozen native scene.");

                var exists=at("exists.svg");File.WriteAllText(exists,"sentinel");
                test(!await SaveVectorTestPath(exists)&&File.ReadAllText(exists)=="sentinel","SVG cannot overwrite a preexisting target.");
                test(!await SaveVectorTestPath(wide)&&!await SaveVectorTestPath(at("wrong.png"))&&
                    !await SaveVectorTestPath(at("CON.svg")),"Wrong extensions, original CSV, and device names must be rejected.");
                var race=at("race.svg");var pending=SaveVectorTestPath(race);
                File.WriteAllText(race,"later creator");
                test(!await pending&&File.ReadAllText(race)=="later creator","The late competing target creator must win.");
                var cancel=at("cancel.svg");pending=SaveVectorTestPath(cancel);
                test(!scienceSvg.Enabled&&!sciencePng.Enabled&&scienceCancel.Enabled,"Both formats share a single bounded export job.");
                scienceCancel.PerformClick();
                test(!await pending&&!File.Exists(cancel),"Explicit cancel may not publish an SVG.");
                var rotate=at("stale-camera.svg");pending=SaveVectorTestPath(rotate);
                HistoryTestMessage(native,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                test(!await pending&&!File.Exists(rotate),"Camera change invalidates the export.");
                var choose=at("stale-selection.svg");pending=SaveVectorTestPath(choose);
                scienceObservation.SelectedIndex=0;scienceObservation.SelectedIndex=2;
                test(!await pending&&!File.Exists(choose),"Switching a source selection away and back invalidates the export.");
                var edit=at("stale-edit.svg");pending=SaveVectorTestPath(edit);
                long revision=a.Revision;source.AppendText(Environment.NewLine+"# isolated SVG test");
                test(a.Revision!=revision&&!await pending&&!File.Exists(edit),"A real draft edit invalidates pending SVG.");
                var page=at("stale-page.svg");pending=SaveVectorTestPath(page);
                foreach(TabPage tab in resultPages.TabPages)if(tab!=sciencePage){resultPages.SelectedTab=tab;break;}
                resultPages.SelectedTab=sciencePage;
                test(!await pending&&!File.Exists(page),"Switching result pane away and back invalidates the pending export.");
                test(await OpenProject(right,null,false),"Open isolated second project.");
                var b=Active;
                test(!scienceSvg.Enabled&&!scienceSvg.Visible,"Second tab must not show A's export action.");
                documentTabs.SelectedTab=a.Page;
                var tabPath=at("stale-tab.svg");pending=SaveVectorTestPath(tabPath);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                test(!await pending&&!File.Exists(tabPath),"Switching tabs must permanently invalidate a pending export.");
                var reload=at("stale-reload.svg");pending=SaveVectorTestPath(reload);
                await LoadScienceFile(wide,new LegacyFiberOptions("10","68","+08:00","degC","","",""));
                test(!await pending&&!File.Exists(reload)&&a.Science.View!=frozen,"Reload must issue a new frozen snapshot, not publish the earlier one.");
                if(ScienceSurfaceActive(a.Science))scienceMode.PerformClick();
                scienceChannel.SelectedIndex=row20;scienceObservation.SelectedIndex=1;
                test(await SaveVectorTestPath(at("no-estimate.svg")),"Default no-estimate baseline must export.");

                var offline=at("不会重读 & 数据.csv");File.Copy(wide,offline,false);
                await LoadScienceFile(offline,new LegacyFiberOptions("40","40","+08:00","degC","","",""));
                File.Move(offline,at("独立移走.csv"));
                scienceObservation.SelectedIndex=0;
                test(await SaveVectorTestPath(at("frozen-gap.svg"))&&a.Science.View.Series[0].Valid==0,
                    "A missing-only frozen trace exports without recreating or reading the moved source.");
                var closed=at("stale-close.svg");pending=SaveVectorTestPath(closed);
                test(TryCloseTab(a,d=>Departure.Discard)&&Active==b&&!await pending&&!File.Exists(closed),
                    "Closing the source tab cannot leave a late SVG.");
                resultPages.SelectedTab=sciencePage;
                await LoadScienceFile(dense,new LegacyFiberOptions("4","20","source","degC","","",""));
                test(!scienceMode.Enabled&&scienceSvg.Enabled&&await SaveVectorTestPath(at("bounded-trace.svg")),
                    "Oversized 3D input can still export its entire supported 2D channel.");
                await LoadScienceFile(dense,new LegacyFiberOptions("4","19","source","degC","","",""));
                scienceMode.PerformClick();
                test(scienceSurface.Scene.Vertices.Length==8192&&await SaveVectorTestPath(at("max-scene.svg")),
                    "The full 8192-point vector painter must work without downsampling.");
                test(Directory.GetFiles(folder,".ruat-svg-*.tmp").Length==0,"No incomplete SVGs may remain.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,error??("PASS native fiber SVG checks: "+checks));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
