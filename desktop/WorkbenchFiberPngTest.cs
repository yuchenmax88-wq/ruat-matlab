using System;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task<bool> ExportTestPath(string path)
    {
        using(var r=new FiberPngRequest(Active,FreezeFiberPng(Active)))return await SaveFiberPng(r,path);
    }

    private static bool FindColor(Bitmap image,Rectangle rectangle,Color expected,int minimum,int step=1)
    {
        int count=0;
        for(int y=rectangle.Top;y<rectangle.Bottom;y+=step)
        for(int x=rectangle.Left;x<rectangle.Right;x+=step)
        {
            Color p=image.GetPixel(x,y);
            if(Math.Abs(p.R-expected.R)<5&&Math.Abs(p.G-expected.G)<5&&Math.Abs(p.B-expected.B)<5&&++count>=minimum)return true;
        }
        return false;
    }

    internal void SelfTestFiberPng(string wide,string over,string aFile,string bFile,string run,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);checks++;};
            Func<string,string> at=name=>Path.Combine(run,name);
            try
            {
                resultPages.SelectedTab=sciencePage;
                test(!sciencePng.Enabled&&!sciencePng.Visible,"Without a verified legacy snapshot PNG must not appear.");
                test(await OpenProject(aFile,null,false),"Open first synthetic graph.");
                var a=Active;var options=new LegacyFiberOptions("10","68","+08:00","degC","0","100","6");
                await LoadScienceFile(wide,options);var original=a.Science.View;
                test(original!=null&&CanExportFiberPng(a)&&sciencePng.Enabled&&sciencePng.Visible,"Real CSV page exposes the 2D PNG action.");
                int estimate=original.Series.FindIndex(d=>d.SourceRow==20);
                int hot=original.Series.FindIndex(d=>d.SourceRow==30);
                scienceChannel.SelectedIndex=estimate;scienceObservation.SelectedIndex=1;
                var two=at("二维 原始与估计.png");
                test(await ExportTestPath(two)&&File.Exists(two)&&scienceStatus.Text.Contains("Saved PNG"),"Save the actual frozen 2D chart.");
                using(var bmp=new Bitmap(two))
                {
                    test(bmp.Width==2400&&bmp.Height==1600,"2D PNG must reopen at the actual output dimensions.");
                    test(FindColor(bmp,new Rectangle(1065,928,36,36),Color.FromArgb(112,41,136),4),
                        "The exact 32°C estimate at t=2 s must appear as a violet symbol in the full-resolution plot.");
                    test(FindColor(bmp,new Rectangle(1069,500,31,220),Color.FromArgb(158,39,34),8),
                        "The original missing cell must remain visibly marked behind the estimate.");
                }

                scienceMode.PerformClick();scienceChannel.SelectedIndex=hot;scienceObservation.SelectedIndex=2;
                var hwnd=scienceSurface.Handle;
                HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                HistoryTestMessage(hwnd,0x020A,new IntPtr(120<<16),IntPtr.Zero);
                var camera=a.Science.Camera;double azimuth=camera.Azimuth,zoom=camera.Zoom;
                var three=at("三维 热点.png");
                test(azimuth!=-0.62&&zoom>1&&await ExportTestPath(three)&&a.Science.View==original,
                    "The rendered 3D archive must use the active rotated/zoomed frozen view, not rerender different input.");
                using(var bmp=new Bitmap(three))
                {
                    test(bmp.Width==2400&&bmp.Height==1600,"3D PNG must reopen at the actual output dimensions.");
                    var fill=Color.FromArgb(196,213,227);
                    test(FindColor(bmp,new Rectangle(160,327,2040,898),fill,500,4),"PNG needs real mesh fill at this resolution.");
                    var f=new FiberSurfaceFrame(scienceSurface.Scene,new Rectangle(90,310,2220,943),camera);
                    var p=f.Points[f.Scene.Index(hot,2)].Pixel;
                    test(FindColor(bmp,new Rectangle((int)p.X-15,(int)p.Y-15,31,31),Color.FromArgb(158,39,34),6),
                        "The full-resolution 3D screenshot must contain the actual suspect sample at the frozen camera's mapped point.");
                }

                var blocked=at("existing.png");File.WriteAllText(blocked,"untouched");
                test(!await ExportTestPath(blocked)&&File.ReadAllText(blocked)=="untouched","Existing destination must be untouched.");
                test(!await ExportTestPath(wide),"CSV must not be accepted as an output path.");
                test(!await ExportTestPath(at("NUL.png")),"Windows device names must be rejected.");
                test(!await ExportTestPath(at("no-folder\\figure.png")),"Missing output parent must not be created.");
                var race=at("new-race.png");
                var raceTask=ExportTestPath(race);
                File.WriteAllText(race,"parallel creator");
                test(!await raceTask&&File.ReadAllText(race)=="parallel creator","A destination created while drawing must win the race.");

                var manual=at("cancel-button.png");var running=ExportTestPath(manual);
                test(scienceCancel.Enabled&&!sciencePng.Enabled,"Cancel is accessible while PNG work is pending.");
                scienceCancel.PerformClick();
                test(!await running&&!File.Exists(manual),"Cancel must prevent publication.");
                var moved=at("cancel-camera.png");running=ExportTestPath(moved);
                HistoryTestMessage(hwnd,0x0100,new IntPtr((int)Keys.Left),new IntPtr(1));
                test(!await running&&!File.Exists(moved),"Camera change must invalidate the frozen export request.");
                var revised=at("cancel-edit.png");running=ExportTestPath(revised);
                long before=a.Revision;source.AppendText(Environment.NewLine+"# synthetic export revision");
                test(a.Revision!=before&&!await running&&!File.Exists(revised),"Actual draft edit cancels the old render.");
                var selected=at("cancel-choice.png");running=ExportTestPath(selected);
                scienceObservation.SelectedIndex=0;scienceObservation.SelectedIndex=2;
                test(!await running&&!File.Exists(selected),"Changing then restoring the selected source cell cannot revalidate an in-flight PNG.");

                test(await OpenProject(bFile,null,false),"Open independent workbench tab.");
                var b=Active;
                test(!sciencePng.Enabled&&!sciencePng.Visible,"The other tab cannot accidentally export A's snapshot.");
                documentTabs.SelectedTab=a.Page;
                var switched=at("cancel-switch.png");running=ExportTestPath(switched);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                test(!await running&&!File.Exists(switched),"Switch away and back cannot revalidate a pending render.");
                var page=at("cancel-result-page.png");running=ExportTestPath(page);
                foreach(TabPage tab in resultPages.TabPages)if(tab!=sciencePage){resultPages.SelectedTab=tab;break;}
                resultPages.SelectedTab=sciencePage;
                test(!await running&&!File.Exists(page),"Leaving the displayed CSV page must cancel the pending render.");
                var reread=at("cancel-reread.png");running=ExportTestPath(reread);
                await LoadScienceFile(wide,options);
                test(!await running&&!File.Exists(reread)&&a.Science.View!=original,"Reloading creates a new immutable snapshot and cancels the previous export.");

                var frozen=at("原件可离线.csv");File.Copy(wide,frozen,false);
                await LoadScienceFile(frozen,options);
                File.Move(frozen,at("测试移走的原件.csv"));
                var copy=at("frozen.png");
                test(await ExportTestPath(copy)&&File.Exists(copy),"Export must work from memory after the synthetic source was moved.");
                await LoadScienceFile(wide,new LegacyFiberOptions("10","68","+08:00","degC","","",""));
                if(ScienceSurfaceActive(a.Science))scienceMode.PerformClick();
                scienceChannel.SelectedIndex=estimate;scienceObservation.SelectedIndex=1;
                test(await ExportTestPath(at("raw-only.png"))&&scienceCursor.Text.Contains("missing original"),
                    "Default export must keep the empty source cell, not interpolate it.");
                var closing=at("cancel-close-tab.png");running=ExportTestPath(closing);
                test(TryCloseTab(a,d=>Departure.Discard)&&Active==b,"Close the synthetic source tab.");
                test(!await running&&!File.Exists(closing),"Closing the document prevents a late PNG publication.");
                resultPages.SelectedTab=sciencePage;
                await LoadScienceFile(over,new LegacyFiberOptions("4","20","source","degC","","",""));
                test(!scienceMode.Enabled&&sciencePng.Enabled&&b.Science.View.Rows==512,"At 8704 source cells the verified 2D-only PNG stays available.");
                var long2=at("bounded-trace.png");
                test(await ExportTestPath(long2),"The 512-point 2D channel can export without allocating a partial 3D mesh.");
                await LoadScienceFile(over,new LegacyFiberOptions("4","19","source","degC","","",""));
                scienceMode.PerformClick();
                test(scienceSurface.Visible&&scienceSurface.Scene.Vertices.Length==8192,"Enter the exact bounded 3D scene.");
                test(await ExportTestPath(at("max-surface.png")),"The 8192-cell source and up to 16384 faces are exportable without downsampling.");
                test(Directory.GetFiles(run,".ruat-png-*.tmp").Length==0,"Canceled/failed/successful saves must leave no staging files.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,error??("PASS native fiber PNG checks: "+checks));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
