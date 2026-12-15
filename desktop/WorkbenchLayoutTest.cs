using System;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    internal void SelfTestLayout(string mode,string evidence,string first,string second)
    {
        ShowInTaskbar=false;Opacity=0;layoutMenu.Opacity=0;
        Shown+=async(s,e)=>{
            int exit=2,checks=0;string problem=null;
            Action<bool,string> test=(ok,why)=>{
                if(!ok)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                test(layoutReady&&layoutStore.Enabled,"Isolated layout store did not initialize.");
                var file=layoutStore.Location;
                var work=new Rectangle(-1600,50,800,510);
                var fitted=FitBounds(new Rectangle(99999,-99999,1240,820),work);
                test(work.Contains(fitted)&&fitted.Width==800&&fitted.Height==510,
                    "A small, negative-coordinate monitor contains the fitted window without saved screen coordinates.");
                switch(mode)
                {
                    case "write":
                        test(!File.Exists(file)&&!projectSplit.Panel1Collapsed&&!resultSplit.Panel2Collapsed,
                            "Opening a fresh workbench does not create a preference file.");
                        projectSplit.SplitterDistance=(int)Math.Round(Span(projectSplit)*.32);
                        resultSplit.SplitterDistance=(int)Math.Round(Span(resultSplit)*.66);
                        saveLayoutItem.PerformClick();
                        test(File.Exists(file)&&layoutWarning==null&&Math.Abs(layoutPreference.Left-320)<=2&&
                            Math.Abs(layoutPreference.Top-660)<=2,"Real Save layout persists split proportions.");
                        var firstLayout=layoutPreference;
                        var alternate=new LayoutPreference(false,true,360,530);
                        var concurrent=Task.Run(()=>{
                            int seen=0;
                            for(int read=0;read<65;read++)
                            {
                                string note;
                                var snapshot=layoutStore.Load(out note).Encode();
                                if(note!=null||(snapshot!=firstLayout.Encode()&&snapshot!=alternate.Encode()))
                                    throw new InvalidDataException("Concurrent layout read: "+(note??snapshot));
                                seen++;
                                Thread.Sleep(1);
                            }
                            return seen;
                        });
                        for(int r=0;r<16;r++)
                        {
                            string warning=layoutStore.Save(r%2==0?alternate:firstLayout);
                            if(warning!=null)throw new IOException(warning);
                        }
                        test(await concurrent==65&&File.ReadAllText(file)==firstLayout.Encode(),
                            "A concurrent reader sees only complete old or complete new layout files.");
                        treeLayoutItem.PerformClick();
                        resultLayoutItem.PerformClick();
                        test(projectSplit.Panel1Collapsed&&resultSplit.Panel2Collapsed&&layoutWarning==null,
                            "Both fixed docks can be hidden by their native menu commands.");
                        var stored=LayoutPreference.Decode(File.ReadAllText(file));
                        test(!stored.Tree&&!stored.Results&&Math.Abs(stored.Left-320)<=2&&Math.Abs(stored.Top-660)<=2,
                            "Atomic replacement retains both ratios when panes are hidden.");
                        test(Directory.GetFiles(Path.GetDirectoryName(file),".layout-*.tmp").Length==0,
                            "No temporary preferences left after successful replacement.");
                        break;
                    case "restore":
                        byte[] before=File.ReadAllBytes(file);
                        test(projectSplit.Panel1Collapsed&&resultSplit.Panel2Collapsed&&layoutWarning==null&&
                            Math.Abs(layoutPreference.Left-320)<=2&&Math.Abs(layoutPreference.Top-660)<=2,
                            "A fresh process restored both hidden docks and exact saved normalized splits.");
                        await OpenProject(first,null,false);
                        var a=Active;
                        test(GraphValue(await RunProject(null))==6.0&&resultSplit.Panel2Collapsed,
                            "Running A while results are hidden computes the original signal without changing the layout.");
                        await OpenProject(second,null,false);
                        var b=Active;
                        test(GraphValue(await RunProject(null))==10.0&&b.View!=a.View,"B retains its own result.");
                        var msg=new Message();
                        test(ProcessCmdKey(ref msg,Keys.F6)&&!resultSplit.Panel2Collapsed&&resultPages.SelectedTab==workspacePage,
                            "Real F6 reveals the workspace dock when hidden.");
                        test(before.SequenceEqual(File.ReadAllBytes(file))&&layoutPreference.Results==false&&
                            Math.Abs(MeasuredRatio(resultSplit,0,LayoutPreference.TopMin,LayoutPreference.TopMax)-660)<=2,
                            "Explicit viewing restores the split position for this session without rewriting preferences.");
                        test(ProcessCmdKey(ref msg,Keys.Control|Keys.Tab)&&Active==a&&preview==a.View&&GraphValue(a.RunReport)==6.0,
                            "Ctrl+Tab retains native per-tab result isolation when the dock returns.");
                        test(ProcessCmdKey(ref msg,Keys.Control|Keys.W)&&Active==b&&preview==b.View,
                            "Ctrl+W closes the intended clean tab, not the result dock or other document.");
                        layoutRevealed=false;ApplyLayoutPreference();
                        var storedHidden=File.ReadAllBytes(file);
                        test(resultSplit.Panel2Collapsed&&ProcessCmdKey(ref msg,Keys.F7),
                            "The real F7 command remains available while the dock is hidden.");
                        await AwaitDraftCheckUi();
                        test(!resultSplit.Panel2Collapsed&&resultPages.SelectedTab==draftCheckPage&&
                            CurrentDraftCheck(b).Accepted&&preview==b.View&&storedHidden.SequenceEqual(File.ReadAllBytes(file)),
                            "F7 reveals only the needed pane without changing saved preferences or its simulation result.");
                        break;
                    case "reset":
                        test(projectSplit.Panel1Collapsed&&resultSplit.Panel2Collapsed,"Reset is exercised after another independent restore.");
                        resetLayoutItem.PerformClick();
                        test(!projectSplit.Panel1Collapsed&&!resultSplit.Panel2Collapsed&&layoutWarning==null&&
                            File.ReadAllText(file)==LayoutPreference.Default.Encode(),"Explicit reset reopens and atomically saves defaults.");
                        break;
                    case "default":
                        test(!projectSplit.Panel1Collapsed&&!resultSplit.Panel2Collapsed&&layoutWarning==null&&
                            layoutPreference.Left==LayoutPreference.Default.Left&&layoutPreference.Top==LayoutPreference.Default.Top,
                            "A new process restored the reset geometry and visibility.");
                        break;
                    case "invalid":
                        test(!projectSplit.Panel1Collapsed&&!resultSplit.Panel2Collapsed&&layoutWarning!=null&&
                            layoutWarning.StartsWith("Defaults used",StringComparison.Ordinal)&&
                            layoutPreference==LayoutPreference.Default,
                            "Invalid layout data falls back to defaults with a warning.");
                        break;
                    case "blocked":
                        test(Directory.Exists(file)&&!projectSplit.Panel1Collapsed,"An obstructed destination doesn't prevent the app opening.");
                        treeLayoutItem.PerformClick();
                        test(projectSplit.Panel1Collapsed&&layoutWarning!=null&&layoutWarning.Contains("not saved")&&Directory.Exists(file)&&
                            Directory.GetFiles(Path.GetDirectoryName(file),".layout-*.tmp").Length==0,
                            "Write failure kept the obstructing directory, cleaned the owned temp, and left a working in-memory layout.");
                        break;
                    default:throw new InvalidDataException("Unknown layout test mode.");
                }
                exit=0;
            }
            catch(Exception ex){problem=ex.ToString();}
            finally
            {
                try
                {
                    using(var handle=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(handle,engine.Utf8))
                        writer.WriteLine(problem??("PASS native layout "+mode+" assertions: "+checks));
                }
                catch {exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}

