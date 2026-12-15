using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task AwaitDraftCheckUi()
    {
        for(int i=0;i<100&&busy;i++)await Task.Delay(100);
        if(busy)throw new TimeoutException("Native draft-check request did not finish.");
    }

    internal void SelfTestDraftCheck(string first,string second,string evidence)
    {
        ShowInTaskbar=false; Opacity=0;
        Shown+=async (sender,args)=>
        {
            int exit=2,checks=0;
            string failure=null;
            Action<bool,string> test=(condition,why)=>{
                if(!condition)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                var aOriginal=File.ReadAllBytes(first);
                var bOriginal=File.ReadAllBytes(second);
                await OpenProject(first,null,false);
                var a=Active;
                await OpenProject(second,null,false);
                var b=Active;
                var cleanB=await RunProject(null);
                var bRun=b.RunReport;
                test(GraphValue(cleanB)==5.0&&bRun!=null,"Expected an independent waveform on B.");
                documentTabs.SelectedTab=a.Page;
                var aSnapshot=a.Snapshot;
                var original=a.Editor.Text;
                test(original.Contains("\r\n")&&original.Contains("\u7535")&&original.Contains("\ud842\udfb7"),
                    "Native editor must retain CRLF, CJK and the supplementary Unicode scalar.");
                ReplaceForTabTest(a,"wire a b","wire a a.9");
                string badA=a.Editor.Text;
                var keyMessage=new Message();
                test(a.Dirty&&a.Editor.CanUndo&&!run.Enabled&&checkDraftButton.Enabled,
                    "Native undo retained and dirty draft only allows read-only check.");
                test(ProcessCmdKey(ref keyMessage,Keys.F7)&&busy&&resultPages.SelectedTab==draftCheckPage,
                    "F7 really starts the native check command.");
                await AwaitDraftCheckUi();
                var issue=CurrentDraftCheck(a);
                test(issue!=null&&issue.Line==7&&issue.Column==9&&issue.Message.Contains("invalid input")&&
                    draftCheckLocation.Text=="Line 7, column 9","The authoritative receiver token position must reach the native panel.");
                test(jumpToDraftButton.Enabled&&ProcessCmdKey(ref keyMessage,Keys.F8)&&
                    a.Editor.SelectionStart==badA.IndexOf("a.9",StringComparison.Ordinal)&&a.Editor.SelectionLength==0,
                    "F8 puts the Windows caret at the actual second endpoint across Unicode and CRLF. Text length "+badA.Length+
                    "; actual caret "+a.Editor.SelectionStart+"; expected "+badA.IndexOf("a.9",StringComparison.Ordinal));
                test(a.Editor.Text==badA&&a.Editor.CanUndo&&a.Dirty&&a.View==null&&a.Snapshot==aSnapshot&&b.RunReport==bRun,
                    "Checking and jumping change no source, undo, snapshot or simulation result.");
                int position;
                test(TrySourceCaret(" \ud842\udfb7!x",1,3,out position)&&position==3&&
                    !TrySourceCaret("a",1,5,out position)&&!TrySourceCaret("a\n",2,1,out position),
                    "Scalar columns become UTF-16 indices, and unsupported positions are not clamped.");

                checkDraftButton.PerformClick();
                documentTabs.SelectedTab=b.Page;
                test(Active==b&&!jumpToDraftButton.Enabled&&draftCheckText.Text.Contains("No check"),
                    "Switching during A check immediately clears A's displayed location.");
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(a)!=null&&CurrentDraftCheck(b)==null&&Active==b&&preview==b.View&&
                    b.RunReport==bRun&&!jumpToDraftButton.Enabled,
                    "An in-flight valid completion goes only to originating A without stealing focus.");
                documentTabs.SelectedTab=a.Page;
                test(draftCheckLocation.Text=="Line 7, column 9"&&jumpToDraftButton.Enabled,
                    "Returning to A restores only its own check.");
                checkDraftButton.PerformClick();
                long startingRevision=a.Revision;
                ReplaceForTabTest(a,"a.9","a.8");
                undoTabButton.PerformClick();
                test(a.Revision>startingRevision&&a.Editor.Text==badA,
                    "Editing then undoing restores identical source but changes its revision.");
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(a)==null&&!jumpToDraftButton.Enabled&&draftCheckText.Text.Contains("No check"),
                    "Even a byte-identical edit/undo invalidates late results.");
                a.Editor.Text=original.Replace("wire a b","wire a b unexpected");
                checkDraftButton.PerformClick();
                await AwaitDraftCheckUi();
                issue=CurrentDraftCheck(a);
                test(issue!=null&&issue.Line==7&&!issue.Column.HasValue&&
                    draftCheckLocation.Text=="Line 7 (column unavailable)",
                    "A line-only parser error never gets a fictitious column.");
                jumpToDraftButton.PerformClick();
                test(a.Editor.SelectionStart==a.Editor.Text.IndexOf("\u2003wire",StringComparison.Ordinal),
                    "Line-only navigation moves to the physical line start.");
                a.Editor.Text=original.Replace("wire a b","");
                checkDraftButton.PerformClick();
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(a)!=null&&CurrentDraftCheck(a).Message.Contains("unconnected input")&&
                    !jumpToDraftButton.Enabled&&draftCheckLocation.Text=="No exact source position",
                    "Global diagnostics remain readable without pretending to navigate.");

                documentTabs.SelectedTab=b.Page;
                var originalB=b.Editor.Text;
                test(originalB.Contains("\n")&&!originalB.Contains("\r"),"Native editor retained pure LF source.");
                ReplaceForTabTest(b,"wire a b","wire missing b");
                checkDraftButton.PerformClick();
                await AwaitDraftCheckUi();
                issue=CurrentDraftCheck(b);
                test(issue!=null&&issue.Line==5&&issue.Column==6&&issue.Message.Contains("unknown block")&&a.Dirty,
                    "LF graph source gets a different line and exact sender column, independent of A.");
                jumpToDraftButton.PerformClick();
                test(b.Editor.SelectionStart==b.Editor.Text.IndexOf("missing",StringComparison.Ordinal)&&b.Editor.CanUndo,
                    "LF token jump preserves native undo.");
                undoTabButton.PerformClick();
                test(b.Editor.Text==originalB&&!b.Dirty&&CurrentDraftCheck(b)==null,
                    "Undo hides the fixed diagnostic immediately.");
                checkDraftButton.PerformClick();
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(b).Accepted&&draftCheckText.Text.Contains("Nothing was saved or simulated")&&b.View==null,
                    "Clean check does not start simulation; run remains explicit.");

                documentTabs.SelectedTab=a.Page;
                a.Editor.Text=original.Replace("constant V 2","constant V 8");
                var output=Path.Combine(Path.GetDirectoryName(evidence),"checked-copy.ruaw");
                checkDraftButton.PerformClick();
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(a).Accepted&&a.Dirty&&!run.Enabled&&!File.Exists(output),
                    "Accepted dirty source is still unsaved and not runnable.");
                Guid id=a.Id;
                await SaveProject(output,false);
                test(Active==a&&a.Id==id&&!a.Dirty&&CurrentDraftCheck(a)==null&&File.Exists(output),
                    "Successful Save As starts a new revision and clears the old check.");
                test(GraphValue(await RunProject(null))==8.0,"Explicit Save As and Run compute the edited source.");
                checkDraftButton.PerformClick();
                test(TryCloseTab(a,doc=>Departure.Cancel)&&Active==b,"An in-flight clean check never blocks closing its tab.");
                await AwaitDraftCheckUi();
                test(CurrentDraftCheck(a)==null&&CurrentDraftCheck(b).Accepted&&Active==b&&!jumpToDraftButton.Enabled,
                    "Closed-tab completion is discarded and leaves B unchanged.");
                test(aOriginal.SequenceEqual(File.ReadAllBytes(first))&&bOriginal.SequenceEqual(File.ReadAllBytes(second)),
                    "Original source bytes were not changed.");
                exit=0;
            }
            catch(Exception ex){failure=ex.ToString();}
            finally
            {
                try
                {
                    using(var stream=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(stream,engine.Utf8))
                        writer.WriteLine(failure??("PASS native draft-check assertions: "+checks));
                }
                catch {exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }
}
