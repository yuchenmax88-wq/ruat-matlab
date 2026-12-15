using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    [DllImport("user32.dll",EntryPoint="SendMessageW")]
    private static extern IntPtr HistoryTestMessage(IntPtr hwnd,int message,IntPtr wParam,IntPtr lParam);

    private async Task WaitForSourceDraft(DocumentTab doc)
    {
        for(int i=0;i<50;i++)
        {
            var saved=doc.OwnedDraft;
            if(saved!=null&&drafts.Read(doc.DraftKey,saved)==doc.Editor.Text)return;
            await Task.Delay(50);
        }
        throw new IOException("The live draft timer never flushed the expected source.");
    }

    private void WriteHistoryEvidence(string file,string evidence)
    {
        using(var handle=new FileStream(file,FileMode.CreateNew,FileAccess.Write))
        using(var writer=new StreamWriter(handle,engine.Utf8))
            writer.WriteLine(evidence);
    }

    internal void SelfTestSourceHistory(string mode,string first,string second,string dest,string artifact)
    {
        ShowInTaskbar=false;Opacity=0;completionMenu.Opacity=0;
        Shown+=async(sender,args)=>{
            int exit=2,checks=0;bool crashReady=false;
            string problem=null;
            Action<bool,string> test=(ok,why)=>{
                if(!ok)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                test(drafts.Enabled,"Source history test requires a dedicated draft directory.");
                var originalA=File.ReadAllText(first);var originalB=File.ReadAllText(second);
                test(await OpenProject(first,null,false),"First original did not open.");
                var a=Active;
                test(await OpenProject(second,null,false),"Second original did not open.");
                var b=Active;
                test(a!=b&&a.Id!=b.Id&&!a.Editor.CanUndoSource&&!a.Editor.CanRedoSource&&
                    !b.Editor.CanUndoSource&&!b.Editor.CanRedoSource,"Native history must start fresh for each editor.");
                if(mode=="crash-ready")
                {
                    ReplaceForTabTest(b,"gain V 3","gain V 5");
                    await WaitForSourceDraft(b);
                    undoTabButton.PerformClick();
                    test(b.Editor.CanRedoSource&&!b.Dirty&&b.OwnedDraft==null,"Undo removed only B's draft but preserved ephemeral redo.");
                    documentTabs.SelectedTab=a.Page;
                    ReplaceForTabTest(a,"gain V 3","gain V 4");
                    undoTabButton.PerformClick();
                    redoTabButton.PerformClick();
                    await WaitForSourceDraft(a);
                    test(a.Dirty&&a.Editor.CanUndoSource&&b.Editor.CanRedoSource&&b.Editor.Text==originalB,
                        "A redo committed a recoverable edit; B has only its transient command.");
                    WriteHistoryEvidence(artifact,"READY "+checks+" "+System.Diagnostics.Process.GetCurrentProcess().Id);
                    crashReady=true;
                    await Task.Delay(System.Threading.Timeout.Infinite);
                }
                else if(mode=="crash-restore")
                {
                    test(a.Editor.Text==originalA&&b.Editor.Text==originalB&&!HasUnsaved(a)&&!HasUnsaved(b),
                        "Restart must not silently replace the two original projects.");
                    test(drafts.List(b.DraftKey,b.DraftId).Entries.Count==0&&!b.Editor.CanRedoSource,
                        "The undone B edit must not reappear as a saved draft or as redo.");
                    var copies=drafts.List(a.DraftKey,a.DraftId);
                    test(copies.Entries.Count==1&&copies.Unreadable==0&&copies.Entries[0].BaseDigest==a.BaseDigest,
                        "Restart did not find exactly the expected matching A crash copy.");
                    var entry=copies.Entries[0]; var version=drafts.Read(a.DraftKey,entry);
                    test(version==originalA.Replace("gain V 3","gain V 4"),"Crash copy is not the exact last debounced source.");
                    documentTabs.SelectedTab=a.Page;
                    ApplyDraft(entry,version);
                    test(a.Dirty&&a.Editor.Text==version&&!a.Editor.CanUndoSource&&!a.Editor.CanRedoSource&&!run.Enabled,
                        "Explicit recovery should be an unvalidated source draft, not a recovered undo queue.");
                    await SaveProject(dest,false);
                    test(a.Path==dest&&!a.Dirty&&a.Editor.Text==version&&GraphValue(await RunProject(null))==8.0&&
                        !a.Editor.CanUndoSource&&!a.Editor.CanRedoSource&&drafts.List(DraftStore.Key(first,null),Guid.Empty).Entries.Count==0,
                        "Recovered source did not save/reopen/recompute exactly or left consumed copies.");
                }
                else if(mode=="history")
                {
                    var cleanB=await RunProject(null);
                    test(GraphValue(cleanB)==6.0&&b.View!=null,"Expected B reference-free view did not run.");
                    documentTabs.SelectedTab=a.Page;
                    test(GraphValue(await RunProject(null))==6.0&&a.View!=null,"Expected actual A engine result.");
                    const string sourceComment="# 甲𠮷\r\n";
                    const string changedComment="# 乙𠮷\r\n";
                    ReplaceForTabTest(a,sourceComment,changedComment);
                    string edit=a.Editor.Text;
                    int position=edit.IndexOf("乙",StringComparison.Ordinal);
                    a.Editor.Select(position,3);
                    var hwnd=a.Editor.Handle;
                    var ime=a.Editor.ImeMode;
                    long revision=a.Revision;
                    test(a.Editor.Focus()&&ProcessCmdKeyMessage(Keys.Control|Keys.Z)&&!a.Dirty&&a.Editor.Text==originalA&&
                        a.Revision>revision&&a.Editor.CanRedoSource&&!a.Editor.CanUndoSource&&a.View==null&&b.View!=null,
                        "Ctrl+Z must use native undo, preserve the other tab's view, and invalidate old revisions.");
                    test(ProcessCmdKeyMessage(Keys.Control|Keys.Z)&&a.Editor.Text==originalA&&a.Editor.CanRedoSource,
                        "A second Ctrl+Z must not toggle the first undo back.");
                    HistoryTestMessage(hwnd,0x010d,IntPtr.Zero,IntPtr.Zero);
                    test(a.Editor.ImeComposing&&!redoTabButton.Enabled&&!undoTabButton.Enabled&&
                        !a.Editor.HistoryKey(Keys.Control|Keys.Y)&&!a.Editor.HistoryKey(Keys.Control|Keys.Z)&&
                        !a.Editor.HistoryKey(Keys.Control|Keys.Space),"Composition notifications must leave keyboard and buffer with the native IME.");
                    HistoryTestMessage(hwnd,0x010e,IntPtr.Zero,IntPtr.Zero);
                    test(!a.Editor.ImeComposing&&a.Editor.ImeMode==ime&&a.Editor.CanRedoSource,"Ending composition should re-enable live history if source stayed unchanged.");
                    resultPages.SelectedTab=workspacePage;
                    test(workspaceCommand.Focus(),"The independent command control did not receive focus.");
                    long unfocused=a.Revision;
                    ProcessCmdKeyMessage(Keys.Control|Keys.Y);
                    test(a.Revision==unfocused&&a.Editor.Text==originalA&&a.Editor.CanRedoSource,
                        "A workspace command shortcut must not redo a project source edit.");

                    documentTabs.SelectedTab=b.Page;
                    test(!redoTabButton.Enabled&&b.RunReport==cleanB,"Switching to B must not borrow A's redo.");
                    ReplaceForTabTest(b,"gain V 3","gain V 5");
                    undoTabButton.PerformClick();
                    test(!b.Dirty&&b.Editor.CanRedoSource&&a.Editor.CanRedoSource,"Each tab carries its own native step.");
                    documentTabs.SelectedTab=a.Page;
                    test(redoTabButton.Enabled&&a.Editor.Focus()&&ProcessCmdKeyMessage(Keys.Control|Keys.Y)&&a.Editor.Text==edit&&
                        a.Editor.SelectionStart==position&&a.Editor.SelectionLength==3&&a.Editor.SelectedText=="乙𠮷"&&
                        a.Editor.Handle==hwnd&&a.Editor.ImeMode==ime&&a.Editor.CanUndoSource&&!a.Editor.CanRedoSource&&b.Editor.CanRedoSource,
                        "Ctrl+Y must restore only A's native Unicode/CRLF edit and its exact selection.");
                    long redoRevision=a.Revision;
                    test(ProcessCmdKeyMessage(Keys.Control|Keys.Y)&&a.Revision==redoRevision&&a.Editor.Text==edit,
                        "A second redo has no new effect.");

                    // A clean tab starts a real engine request, then the
                    // same source bytes return via redo and undo before it completes.
                    undoTabButton.PerformClick();
                    busy=true;allowTabDuringRequest=true;RefreshControls();
                    try
                    {
                        var stale=RunProject(null);
                        long pending=a.Revision;
                        redoTabButton.PerformClick();
                        undoTabButton.PerformClick();
                        test(a.Revision>pending&&!a.Dirty&&a.Editor.Text==originalA,"Redo and Undo are real new revisions during a request.");
                        documentTabs.SelectedTab=b.Page;
                        await stale;
                        test(a.View==null&&a.RunReport==null&&a.Editor.CanRedoSource&&Active==b&&b.Editor.CanRedoSource,
                            "Undo back to the same bytes must not revive the old Run result or another tab's history.");
                    }
                    finally{busy=false;allowTabDuringRequest=false;RefreshControls();}

                    redoTabButton.PerformClick();
                    test(b.Dirty&&b.Editor.Text.Contains("gain V 5")&&a.Editor.CanRedoSource,
                        "B redo changes B only.");
                    documentTabs.SelectedTab=a.Page;
                    ReplaceForTabTest(a,"gain V 3","gain V 4");
                    test(a.Dirty&&!a.Editor.CanRedoSource&&a.Editor.Text.Contains(sourceComment),
                        "An intervening edit branches; it must not redo the abandoned comment.");
                    undoTabButton.PerformClick();
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==originalA.Replace("gain V 3","gain V 4"),
                        "The new branch has its own reversible native step.");
                    var checking=CheckActiveDraft();
                    undoTabButton.PerformClick();
                    redoTabButton.PerformClick();
                    await checking;
                    test(a.SourceCheck==null&&a.Dirty,"An in-flight draft check may not return after the same text is redone.");

                    var insertion=a.Editor.TextLength;
                    a.Editor.Select(insertion,0);
                    EditReplace(a.Editor.Handle,0x00c2,new IntPtr(1),"# typing ");
                    HistoryTestMessage(a.Editor.Handle,0x0102,new IntPtr('中'),new IntPtr(1));
                    string typed=a.Editor.Text;
                    test(typed.EndsWith("# typing 中",StringComparison.Ordinal)&&a.Editor.CanUndoSource,"Ordinary native character input joined the source history.");
                    undoTabButton.PerformClick();
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==typed&&a.Editor.CanUndoSource,"Native typed characters must redo exactly.");
                    HistoryTestMessage(a.Editor.Handle,0x0304,IntPtr.Zero,IntPtr.Zero);
                    test(a.Editor.Text!=typed&&a.Editor.CanRedoSource,"WM_UNDO on the source control follows the same native history.");
                    var lostRedo=a.Editor.Text;
                    a.Editor.Select(a.Editor.TextLength,0);
                    HistoryTestMessage(a.Editor.Handle,0x0102,new IntPtr('文'),new IntPtr(1));
                    test(a.Editor.Text==lostRedo+"文"&&!a.Editor.CanRedoSource&&a.Editor.CanUndoSource,
                        "Typing after undo drops only the abandoned future.");
                    undoTabButton.PerformClick();
                    test(a.Editor.Text==lostRedo,"Undoing typed new branch must not resurrect the older branch.");
                    int pair=lostRedo.IndexOf("𠮷",StringComparison.Ordinal);
                    a.Editor.Select(pair,2);
                    HistoryTestMessage(a.Editor.Handle,0x0303,IntPtr.Zero,IntPtr.Zero);
                    test(a.Editor.Text==lostRedo.Remove(pair,2)&&!a.Editor.CanRedoSource,
                        "Native delete-selection starts a new branch without splitting a supplementary character.");
                    undoTabButton.PerformClick();
                    test(a.Editor.Text==lostRedo&&a.Editor.CanRedoSource,"Native undo restores the whole supplementary character.");
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==lostRedo.Remove(pair,2),"Native redo repeats only the new deletion.");
                    undoTabButton.PerformClick();
                    // Complete a real statement prefix via its menu, using
                    // the same EDIT buffer as typing and selection deletion.
                    a.Editor.Select(a.Editor.TextLength,0);
                    EditReplace(a.Editor.Handle,0x00c2,new IntPtr(1),"\r\nwi");
                    a.Editor.Select(a.Editor.TextLength,0);
                    test(OpenCompletion(a)&&visibleOffer!=null,"Graph completion popup did not open in the actual editor.");
                    var oldOffer=visibleOffer;
                    test(ApplyCompletion(oldOffer,"wire"),"Native graph completion was not applied.");
                    string completed=a.Editor.Text;
                    test(completed.EndsWith("wire ",StringComparison.Ordinal),"Native completion must contain the accepted keyword.");
                    undoTabButton.PerformClick();
                    test(a.Editor.Text.EndsWith("wi",StringComparison.Ordinal)&&a.Editor.CanRedoSource&&
                        !ApplyCompletion(oldOffer,"wire"),"Undo restores the prefix, but its old completion is stale.");
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==completed,"Redo preserves the completion result.");
                    // Replace draft source with known-valid fresh bytes, so
                    // incomplete completion test can't affect Save As.
                    a.Editor.Text=originalA;
                    ReplaceForTabTest(a,"gain V 3","gain V 4");
                    undoTabButton.PerformClick();
                    test(a.Editor.CanRedoSource&&!a.Dirty,"A starts Save As with a pending redo.");
                    bool noClobber=false;
                    try{await SaveProject(first,false);}catch(InvalidOperationException){noClobber=true;}catch(InvalidDataException){noClobber=true;}
                    test(noClobber&&a.Path==first&&a.Editor.CanRedoSource,"A refused Save As must not erase the live editor history.");
                    await SaveProject(dest,false);
                    test(a.Path==dest&&!a.Editor.CanRedoSource&&!a.Editor.CanUndoSource&&GraphValue(await RunProject(null))==6.0&&
                        File.ReadAllText(first)==originalA,"Successful Save As/reopen keeps the saved text and clears only its history.");
                    test(TryCloseTab(b,d=>Departure.Discard)&&!documents.Contains(b)&&a.Editor.Text==originalA,"Closing discards the independent dirty tab only after the explicit decision.");
                    test(await OpenProject(second,null,false)&&Active.Id!=b.Id&&!Active.Editor.CanRedoSource&&!Active.Editor.CanUndoSource,
                        "Reopening a closed tab starts with a clean native buffer.");
                }
                else throw new InvalidDataException("Unknown source history test.");
                test(File.ReadAllText(first)==originalA&&File.ReadAllText(second)==originalB,
                    "Neither original engineering source was changed.");
                exit=0;
            }
            catch(Exception ex){problem=ex.ToString();}
            finally
            {
                if(!crashReady)
                {
                    try{WriteHistoryEvidence(artifact,problem??("PASS native source history "+mode+" assertions: "+checks));}
                    catch{exit=2;}
                    foreach(var doc in documents)doc.Dirty=false;
                    Program.ExitCode=exit;Close();
                }
            }
        };
    }
}
