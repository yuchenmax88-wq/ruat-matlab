using System;
using System.Drawing;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task<bool> WriteNarrowTest(string file,bool vector)
    {
        using(var r=new FiberPngRequest(Active,FreezeFiberPng(Active),vector))return await SaveFiberPng(r,file);
    }

    private void SetNarrowTestWindow(string from,string to,int bins)
    {scienceStart.Text=from;scienceEnd.Text=to;scienceBins.Value=bins;}

    internal void SelfTestNarrowFigure(string temperature,string utc,string extremes,string left,string right,string folder,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(sender,eventArgs)=>{
            int checks=0,exit=2;string error=null;
            Func<string,string> at=name=>Path.Combine(folder,name);
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);checks++;};
            try
            {
                resultPages.SelectedTab=sciencePage;
                test(!sciencePng.Visible&&!scienceSvg.Visible,"No successful CSV, no export buttons.");
                test(await OpenProject(left,null,false),"Could not open isolated project A.");
                var a=Active;SetNarrowTestWindow("0","8",8);
                await LoadScienceFile(temperature);
                var snapshot=a.Science.View;
                test(snapshot!=null&&snapshot.Legacy==null&&sciencePng.Enabled&&scienceSvg.Enabled&&!scienceMode.Visible,
                    "Narrow CSV exports are shown but the legacy 3D action is not.");
                test(sciencePlot.Focus(),"Plot must accept real keyboard selection.");
                HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(sciencePlot.NarrowPoint==1&&scienceCursor.Text.Contains("0.2")&&scienceCursor.Text.Contains("21 degC"),
                    "Select actual T10 source point t=0.2/value=21.");
                test(await WriteNarrowTest(at("numeric.svg"),true)&&await WriteNarrowTest(at("numeric.png"),false)&&
                    a.Science.View==snapshot,"Both exports must use the frozen displayed trace.");
                using(var bmp=new Bitmap(at("numeric.png")))
                {
                    test(bmp.Width==2400&&bmp.Height==1600,"PNG dimensions must match actual rendered pixels.");
                    test(FindColor(bmp,new Rectangle(1062,864,28,27),Color.FromArgb(158,39,34),5),
                        "Actual mixed-gap extrema marker should be painted at the independent computed position.");
                    test(FindColor(bmp,new Rectangle(1130,345,75,73),Color.FromArgb(240,223,222),100,2),
                        "Actual gap bin shaded, without replacing missing with zero.");
                    test(FindColor(bmp,new Rectangle(607,970,40,73),Color.FromArgb(18,88,144),6),
                        "Complete adjacent sample locations show an actual line.");
                }
                scienceChannel.SelectedIndex=1;
                test(sciencePlot.NarrowPoint==-1&&!a.Science.View.Utc&&await WriteNarrowTest(at("channel-two.svg"),true),
                    "Changing channels must reset selection and export exactly T20.");
                scienceChannel.SelectedIndex=0;

                var replace=at("exists.svg");File.WriteAllText(replace,"existing");
                test(!await WriteNarrowTest(replace,true)&&File.ReadAllText(replace)=="existing",
                    "An existing destination must not be overwritten.");
                test(!await WriteNarrowTest(temperature,true)&&!await WriteNarrowTest(at("NUL.png"),false),
                    "CSV and device targets are not valid exports.");
                var race=at("race.png");var pending=WriteNarrowTest(race,false);
                File.WriteAllText(race,"created later");
                test(!await pending&&File.ReadAllText(race)=="created later","Concurrent target creation wins.");
                var canceled=at("canceled.png");pending=WriteNarrowTest(canceled,false);
                test(!sciencePng.Enabled&&!scienceSvg.Enabled&&scienceCancel.Enabled,"Frames share a single cancelable export job.");
                scienceCancel.PerformClick();
                test(!await pending&&!File.Exists(canceled),"Cancellation must leave no image.");
                var stalePoint=at("stale-point.svg");pending=WriteNarrowTest(stalePoint,true);
                HistoryTestMessage(sciencePlot.Handle,0x0100,new IntPtr((int)Keys.Right),new IntPtr(1));
                test(!await pending&&!File.Exists(stalePoint),"A changed selected sample must cancel the frozen request.");
                var staleChannel=at("stale-channel.png");pending=WriteNarrowTest(staleChannel,false);
                scienceChannel.SelectedIndex=1;scienceChannel.SelectedIndex=0;
                test(!await pending&&!File.Exists(staleChannel),"Switching channels away and back cannot revalidate output.");
                var staleEdit=at("stale-edit.svg");pending=WriteNarrowTest(staleEdit,true);
                long revision=a.Revision;source.AppendText(Environment.NewLine+"# synthetic image revision");
                test(a.Revision!=revision&&!await pending&&!File.Exists(staleEdit),"A real edit cancels results for the earlier revision.");

                test(await OpenProject(right,null,false),"Open isolated project B.");
                var b=Active;
                test(!sciencePng.Visible&&!scienceSvg.Visible&&a.Science.View==snapshot,"Project B must not use A's narrow snapshot.");
                documentTabs.SelectedTab=a.Page;
                var staleTab=at("stale-tab.png");pending=WriteNarrowTest(staleTab,false);
                documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                test(!await pending&&!File.Exists(staleTab),"Switching away and back must cancel.");
                var staleRead=at("stale-read.svg");pending=WriteNarrowTest(staleRead,true);
                SetNarrowTestWindow("2026-12-15T08:00:00+08:00","2026-12-15T00:00:01Z",8);
                await LoadScienceFile(utc);
                test(!await pending&&!File.Exists(staleRead)&&a.Science.View.Utc&&a.Science.View!=snapshot,
                    "A real reading invalidates the previous file export and creates a UTC snapshot.");
                test(await WriteNarrowTest(at("utc.svg"),true)&&await WriteNarrowTest(at("utc.png"),false),"UTC and tiny values should export in both formats.");
                using(var bmp=new Bitmap(at("utc.png")))test(bmp.Width==2400&&bmp.Height==1600,"Actual UTC PNG reopened.");
                var closed=at("stale-close.svg");pending=WriteNarrowTest(closed,true);
                test(TryCloseTab(a,d=>Departure.Discard)&&Active==b&&!await pending&&!File.Exists(closed),"Closing author tab cancels the narrow export.");

                resultPages.SelectedTab=sciencePage;
                SetNarrowTestWindow("0","4",4);
                await LoadScienceFile(extremes);
                test(b.Science.View!=null&&b.Science.View.Series[0].Unit=="V","Accepted independent extremes fixture.");
                test(await WriteNarrowTest(at("extreme.svg"),true)&&await WriteNarrowTest(at("extreme.png"),false),
                    "Extreme finite values must render without dropping or overflowing.");
                scienceChannel.SelectedIndex=1;
                test(sciencePlot.Trace.Points[0].Mark==ScienceMark.Envelope&&sciencePlot.Trace.Points[0].Data.Time==0&&
                    await WriteNarrowTest(at("tied.svg"),true),"Equal extrema at distinct times do not invent a second point.");
                scienceChannel.SelectedIndex=0;
                SetNarrowTestWindow("4","8",4);await LoadScienceFile(extremes);
                test(sciencePlot.Trace.Points.Count==0&&await WriteNarrowTest(at("empty.svg"),true),
                    "An explicit empty window exports honestly with axes, no zero readings, and no data marks.");
                var file=at("冻结无须重读.csv");File.Copy(temperature,file,false);
                SetNarrowTestWindow("0","8",8);await LoadScienceFile(file);File.Move(file,at("暂移原始样例.csv"));
                test(await WriteNarrowTest(at("frozen.svg"),true),"Export uses the parsed snapshot after the owned fixture is moved.");
                SetNarrowTestWindow("0","8",256);await LoadScienceFile(temperature);
                test(Directory.GetFiles(folder,".ruat-*.tmp").Length==0,"Do not leave intermediate files.");
                test(b.Science.View.Bins==256&&await WriteNarrowTest(at("bounded.svg"),true),"The budget allows all 256 buckets and counts.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,error??("PASS native narrow PNG/SVG checks: "+checks));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
