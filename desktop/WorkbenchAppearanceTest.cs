using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private static double Contrast(Color a,Color b)
    {
        Func<double,double> linear=x=>x<=0.04045?x/12.92:Math.Pow((x+0.055)/1.055,2.4);
        Func<Color,double> luminance=c=>0.2126*linear(c.R/255.0)+0.7152*linear(c.G/255.0)+0.0722*linear(c.B/255.0);
        double x1=luminance(a)+0.05,x2=luminance(b)+0.05;
        return Math.Max(x1,x2)/Math.Min(x1,x2);
    }

    internal void SelfTestAppearance(string mode,string evidence,string first,string second,string dest)
    {
        ShowInTaskbar=false;Opacity=0;appearanceMenu.Opacity=0;
        Shown+=async(s,e)=>{
            int exit=2,checks=0;string problem=null;
            Action<bool,string> test=(ok,why)=>{
                if(!ok)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                test(appearanceStore.Enabled&&layoutStore.Enabled,"Isolated stores did not initialize.");
                var file=appearanceStore.Location;
                string firstHash=DraftStore.Digest(File.ReadAllText(first)),secondHash=DraftStore.Digest(File.ReadAllText(second));
                var culture=CultureInfo.CurrentCulture;
                var uiCulture=CultureInfo.CurrentUICulture;
                var forced=new WorkbenchPalette(true,true);
                test(forced.HighContrast&&!forced.Dark&&forced.Surface==SystemColors.Window&&forced.Text==SystemColors.WindowText&&
                    forced.Keyword==forced.Text&&forced.Selection==SystemColors.Highlight,
                    "High contrast must override dark without touching the saved preference.");
                foreach(bool dark in new[]{false,true})
                {
                    var p=new WorkbenchPalette(dark,false);
                    test(Contrast(p.Surface,p.Text)>=4.5&&Contrast(p.Surface,p.Keyword)>=4.5&&
                        Contrast(p.Surface,p.Comment)>=4.5&&Contrast(p.Surface,p.Caution)>=4.5&&
                        Contrast(p.Surface,p.Outline)>=3.0&&Contrast(p.Surface,p.Plot)>=3.0&&Contrast(p.Shell,p.Text)>=4.5,
                        "Custom editor, plot, and text colors must retain readable contrast.");
                }
                switch(mode)
                {
                    case "write":
                    {
                        test(!File.Exists(file)&&!appearance.Chinese&&!appearance.Dark&&open.Text=="Open…"&&state.Text.Contains("Open"),
                            "Fresh launch created preferences or did not default to English/light.");
                        treeLayoutItem.PerformClick();
                        var layoutBefore=File.ReadAllBytes(layoutStore.Location);
                        test(await OpenProject(first,null,false),"First native project did not open.");
                        var a=Active;
                        await RunProject(null);
                        var view=a.View; int selected=channels.SelectedIndex;
                        var heading=wave.Heading;
                        test(view!=null&&selected>=0&&heading.Contains("[V]"),"First project waveform/units missing.");
                        test(await OpenProject(second,null,false),"Second native project did not open.");
                        var b=Active;
                        var nativeHandle=b.Editor.Handle;var ime=b.Editor.ImeMode;
                        var b0=b.Editor.Text;
                        b.Editor.Select(b0.Length,0);
                        ReplaceForCompletion(nativeHandle,0x00c2,new IntPtr(1),"\r\n# 中文𠮷 勿翻译\r\n");
                        b.Editor.Select(b0.Length+6,3);
                        string bText=b.Editor.Text;
                        int caret=b.Editor.SelectionStart,length=b.Editor.SelectionLength;
                        long revision=b.Revision;
                        var snippet=b.Editor.SelectedText;
                        test(b.Dirty&&b.Editor.CanUndo&&bText.Contains("中文𠮷 勿翻译"),"Native edit did not create a Unicode/CRLF undo operation.");
                        test(ProcessCmdKeyMessage(Keys.Control|Keys.Shift|Keys.T)&&appearanceMenu.Visible,
                            "Keyboard opens the native appearance menu.");
                        appearanceMenu.Close();
                        chineseItem.PerformClick();darkItem.PerformClick();
                        test(appearance.Chinese&&appearance.Dark&&chineseItem.Checked&&darkItem.Checked&&open.Text=="打开…"&&
                            debugPage.Text=="实时调试"&&workspaceVars.Columns[0].Text=="名称"&&layoutButton.Text=="布局"&&
                            bindingList.Columns[1].Text=="精确修订"&&Text=="RUAT 工作台 · "+Path.GetFileName(second),"Real Chinese shell is not synchronized.");
                        test(b==Active&&documentTabs.TabPages.Count==2&&b.Revision==revision&&b.Editor.Handle==nativeHandle&&
                            b.Editor.SelectionStart==caret&&b.Editor.SelectionLength==length&&b.Editor.SelectedText==snippet&&
                            b.Editor.Text==bText&&b.Editor.CanUndo&&b.Editor.ImeMode==ime,"Appearance reset the source handle, caret/selection, undo or IME mode.");
                        test(b.Editor.BackColor==palette.Surface&&b.Editor.ForeColor==palette.Text&&wave.BackColor==palette.Surface&&
                            workspaceValues.BackgroundColor==palette.Surface&&b.Page.BackColor==palette.Shell&&
                            palette.Dark==!SystemInformation.HighContrast,"Theme did not reach native editor, grid or plot surfaces.");
                        test(File.Exists(file)&&appearanceWarning==null&&File.ReadAllText(file)==appearance.Encode()&&
                            Convert.ToBase64String(File.ReadAllBytes(layoutStore.Location))==Convert.ToBase64String(layoutBefore)&&
                            projectSplit.Panel1Collapsed,"Appearance changed independent dock layout or failed to persist.");
                        var expected=appearance;
                        var alternative=new AppearancePreference(false,false);
                        var readers=Task.Run(()=>{
                            for(int i=0;i<65;i++)
                            {
                                string warning;
                                var current=appearanceStore.Load(out warning).Encode();
                                if(warning!=null||(current!=expected.Encode()&&current!=alternative.Encode()))
                                    throw new IOException("Concurrent preferences read failed: "+warning);
                                Thread.Sleep(1);
                            }
                        });
                        for(int i=0;i<16;i++)
                        {
                            var warning=appearanceStore.Save(i%2==0?alternative:expected);
                            if(warning!=null)throw new IOException(warning);
                        }
                        await readers;
                        test(File.ReadAllText(file)==expected.Encode()&&
                            Directory.GetFiles(Path.GetDirectoryName(file),".appearance-*.tmp").Length==0,
                            "Concurrent reads must see only fully valid preferences, with no temp left.");
                        b.Editor.Undo();
                        test(b.Editor.Text==b0&&!b.Dirty&&b.Revision>revision,"Native Undo after switching language/theme failed.");
                        documentTabs.SelectedTab=a.Page;
                        test(a==Active&&a.View==view&&channels.SelectedIndex==selected&&wave.Heading.Contains("[V]")&&
                            wave.Heading.Contains("采样点"),"Switching appearance changed recorded samples, units or ownership.");
                        test(tree.Nodes.Count==1&&tree.Nodes[0].Text==Path.GetFileName(first)&&
                            tree.Nodes[0].Nodes[0].Text=="模型：ruat-graph 1","Project names and model identifiers are not localization keys.");
                        resultPages.SelectedTab=syntaxPage;
                        RenderQueuedSyntax();
                        syntaxView.Select(0,10);
                        if(!palette.HighContrast)
                            test(syntaxView.SelectionColor==palette.Keyword,"Syntax preview uses its readable active palette.");
                        a.Editor.Select(0,0);
                        ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"# 源码保留\r\n");
                        // The emitted compiler detail is intentionally invariant.
                        await CheckActiveDraft();
                        test(a.SourceCheck!=null&&a.SourceCheck.Accepted&&a.Editor.Text.Contains("源码保留"),"Chinese presentation changed source grammar or draft validation.");
                        a.Editor.Undo();
                        test(!a.Dirty,"Undo did not restore file before Save As.");
                        a.Editor.Select(a.Editor.TextLength,0);
                        ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"\r\nwire absent y\r\n");
                        await CheckActiveDraft();
                        var invalid=a.SourceCheck;
                        test(invalid!=null&&!invalid.Accepted&&!String.IsNullOrEmpty(invalid.Code)&&invalid.Line.HasValue&&invalid.Column.HasValue,
                            "Native Chinese shell did not retain the actual Rust error position and code.");
                        englishItem.PerformClick();await CheckActiveDraft();
                        var same=a.SourceCheck;
                        test(same.Code==invalid.Code&&same.Message==invalid.Message&&same.Line==invalid.Line&&same.Column==invalid.Column&&
                            draftCheckText.Text.Contains(same.Message),"English/Chinese switches must never translate diagnostic identities or source positions.");
                        chineseItem.PerformClick();
                        test(a.SourceCheck==same,"Changing appearance invalidated an unchanged draft check.");
                        a.Editor.Undo();
                        test(!a.Dirty&&a.SourceCheck==null,"An actual source revision must invalidate the old check.");
                        await SaveProject(dest,false);
                        test(File.Exists(dest)&&a.Path==dest&&a.Editor.Text==a.Initial&&a.Editor.Text.Contains("ruat-graph 1")&&
                            a.Console.Contains("ruat-graph 1"),"Real save/reopen under Chinese dark mode did not preserve the model format.");
                        break;
                    }
                    case "read":
                        test(appearance.Chinese&&appearance.Dark&&open.Text=="打开…"&&wave.Heading.Contains("暂无结果")&&
                            appearanceWarning==null&&appearanceButton.Text=="外观"&&projectSplit.Panel1Collapsed,
                            "Independent process failed to restore appearance and separately saved layout.");
                        break;
                    case "reset":
                        test(appearance.Chinese&&appearance.Dark,"Reset did not start from persisted non-default values.");
                        resetAppearanceItem.PerformClick();
                        test(!appearance.Chinese&&!appearance.Dark&&open.Text=="Open…"&&projectSplit.Panel1Collapsed&&
                            File.ReadAllText(file)==AppearancePreference.Default.Encode()&&appearanceWarning==null,
                            "Appearance reset should persist English/light without changing layout.");
                        break;
                    case "read-default":
                        test(!appearance.Chinese&&!appearance.Dark&&appearanceWarning==null&&projectSplit.Panel1Collapsed,
                            "Independent process failed to restore the explicit reset.");
                        break;
                    case "invalid":
                    {
                        var bytes=Convert.ToBase64String(File.ReadAllBytes(file));
                        test(!appearance.Chinese&&!appearance.Dark&&appearanceWarning!=null&&appearanceButton.Text.EndsWith(" !")&&
                            Convert.ToBase64String(File.ReadAllBytes(file))==bytes,"Invalid preferences must be retained visibly without auto-repair.");
                        break;
                    }
                    case "redirected":
                        test(appearanceWarning!=null&&!appearance.Dark&&!appearance.Chinese,
                            "A redirected preference root must not be loaded.");
                        darkItem.PerformClick();
                        test(appearance.Dark&&appearanceSaveFailed&&appearanceWarning!=null,
                            "A redirected preference root must not be written.");
                        break;
                    case "blocked":
                        test(Directory.Exists(file)&&appearanceWarning!=null&&!appearance.Dark,
                            "An obstructing directory must not break app startup.");
                        darkItem.PerformClick();
                        test(appearance.Dark&&appearanceSaveFailed&&appearanceWarning!=null&&Directory.Exists(file)&&
                            Directory.GetFiles(Path.GetDirectoryName(file),".appearance-*.tmp").Length==0&&
                            appearanceMessage.Text.StartsWith("Applied, not saved",StringComparison.Ordinal),
                            "A write failure should keep the in-memory preference and underlying directory.");
                        break;
                    default:throw new InvalidDataException("Unknown appearance test mode.");
                }
                test(culture==CultureInfo.CurrentCulture&&uiCulture==CultureInfo.CurrentUICulture,
                    "The app must never change parser or ambient Windows culture.");
                test(DraftStore.Digest(File.ReadAllText(first))==firstHash&&DraftStore.Digest(File.ReadAllText(second))==secondHash,
                    "Original test sources must remain identical.");
                exit=0;
            }
            catch(Exception ex){problem=ex.ToString();}
            finally
            {
                try
                {
                    using(var handle=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(handle,engine.Utf8))
                        writer.WriteLine(problem??("PASS native appearance "+mode+" assertions: "+checks));
                }
                catch {exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }

    private bool ProcessCmdKeyMessage(Keys key)
    {
        var message=new Message();
        return ProcessCmdKey(ref message,key);
    }
}
