using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitForSyntaxView()
    {
        for(int i=0;i<25&&syntaxTimer.Enabled;i++)await Task.Delay(60);
        if(syntaxTimer.Enabled)throw new TimeoutException("Syntax preview did not update.");
    }

    private static int At(string raw,string token)
    {
        int n=raw.IndexOf(token,StringComparison.Ordinal);
        if(n<0)throw new InvalidDataException("Missing syntax fixture: "+token);
        return n;
    }

    internal void SelfTestSourceTools(string first,string second,string unsupported,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;completionMenu.Opacity=0;
        Shown+=async (sender,args)=>{
            int result=2,checks=0; string error=null;
            Action<bool,string> test=(ok,message)=>{
                if(!ok)throw new InvalidDataException(message);
                checks++;
            };
            try
            {
                var inputA=File.ReadAllBytes(first);
                var inputB=File.ReadAllBytes(second);
                await OpenProject(first,null,false);var a=Active;
                await OpenProject(second,null,false);var b=Active;
                test(GraphValue(await RunProject(null))==10.0,"Independent B output preserved for switch test.");
                documentTabs.SelectedTab=a.Page;
                string raw=a.Editor.Text;
                test(raw.Contains("\r\n")&&raw.Contains("\u7535")&&raw.Contains("\ud842\udfb7"),"Expected Unicode CRLF source.");
                a.Editor.Select(9,2);
                resultPages.SelectedTab=syntaxPage;
                await WaitForSyntaxView();
                test(syntaxView.ReadOnly&&syntaxView.Text.Replace("\r\n","\n").TrimStart('\uFEFF')==raw.Replace("\r\n","\n").TrimStart('\uFEFF')&&
                    a.Editor.Text==raw&&a.Editor.SelectionStart==9&&a.Editor.SelectionLength==2&&!a.Editor.CanUndo,
                    "Color render preserves native source, Unicode, selection and undo.");
                if(!SystemInformation.HighContrast)
                {
                    syntaxView.Select(At(syntaxView.Text,"time 0.1"),4);
                    test(syntaxView.SelectionColor==KeywordColor,"Known statement gets the lexical keyword color.");
                    syntaxView.Select(At(syntaxView.Text,"# "),2);
                    test(syntaxView.SelectionColor==CommentColor,"Graph comment uses the distinct comment color.");
                }

                ReplaceForTabTest(a,"wire triple y","wi");
                string prefix=a.Editor.Text;
                int at=At(prefix,"\r\nwi\r\n")+4;
                a.Editor.Select(at,0);
                completeAtCaret.PerformClick();
                test(completionMenu.Visible&&visibleOffer!=null&&completionMenu.Items.Count==1&&
                    completionMenu.Items[0].Text=="wire","Real popup contains only the current statement match.");
                ((ToolStripMenuItem)completionMenu.Items[0]).PerformClick();
                test(a.Editor.Text==prefix.Replace("\r\nwi\r\n","\r\nwire \r\n")&&a.Editor.CanUndo&&
                    a.Editor.SelectionStart==at+3&&a.Editor.SelectionLength==0,
                    "Popup choice uses one native edit at the exact caret, preserving CRLF.");
                undoTabButton.PerformClick();
                test(a.Editor.Text==prefix,"Native Undo restores the partial statement.");
                a.Editor.Select(at,0);
                test(OpenCompletion(a),"Popup reopens at unchanged prefix.");
                var dismissed=visibleOffer;
                var message=new Message();
                test(!HandleSourceToolKey(Keys.Control|Keys.Space),"Windows Chinese IME Ctrl+Space is not intercepted.");
                test(ProcessCmdKey(ref message,Keys.Escape)&&!completionMenu.Visible&&a.Editor.Text==prefix,
                    "Escape dismisses without an edit.");
                test(!ApplyCompletion(dismissed,"wire")&&a.Editor.Text==prefix,
                    "A dismissed popup cannot deliver its old choice after Escape.");
                a.Editor.Focus();
                test(ProcessCmdKey(ref message,Keys.Control|Keys.J)&&completionMenu.Visible,
                    "Ctrl+J opens the actual native popup when the source has focus.");
                var previousCaret=visibleOffer;
                a.Editor.Select(at-1,0);
                test(!ApplyCompletion(previousCaret,"wire")&&a.Editor.Text==prefix,
                    "Moving the native caret invalidates the displayed choice without changing source bytes.");
                a.Editor.Select(at,0);
                test(OpenCompletion(a),"Popup was open before changing tabs.");
                var stale=visibleOffer;
                documentTabs.SelectedTab=b.Page;
                await WaitForSyntaxView();
                test(!completionMenu.Visible&&!ApplyCompletion(stale,"wire")&&a.Editor.Text==prefix&&
                    b.Editor.Text.Contains("gain V 5")&&syntaxView.Text.Contains("gain V 5")&&!syntaxView.Text.Contains("\u7535"),
                    "A popup or delayed preview cannot cross into B.");
                documentTabs.SelectedTab=a.Page;
                a.Editor.Select(at,0);
                test(OpenCompletion(a),"Popup was open before changing source revision.");
                stale=visibleOffer;
                ReplaceForTabTest(a,"\r\nwi\r\n","\r\nw\r\n");
                undoTabButton.PerformClick();
                a.Editor.Select(at,0);
                test(a.Editor.Text==prefix&&!ApplyCompletion(stale,"wire")&&!completionMenu.Visible,
                    "Edit and Undo invalidate an older choice even with identical bytes and caret.");
                a.Editor.Select(2,0);
                test(FindCompletion(a)==null,"Header completion is intentionally unsupported.");
                a.Editor.Select(At(prefix,"# ")+2,0);
                test(FindCompletion(a)==null,"No completion inside a comment.");
                a.Editor.Select(At(prefix,"block triple gain")+10,0);
                test(FindCompletion(a)==null,"No completion inside arguments or a partly selected token.");
                a.Editor.Select(at-1,1);
                test(FindCompletion(a)==null,"A nonempty selection is never silently overwritten.");
                a.Editor.Select(at-1,0);
                test(FindCompletion(a)==null,"A caret partway through a word never changes its suffix.");
                a.Editor.Select(prefix.Length,0);
                test(FindCompletion(a)!=null&&FindCompletion(a).Choices.Count==5&&
                    FindCompletion(a).Choices.All(word=>GraphCommands.Contains(word)),"Blank statement offers precisely the supported graph heads.");

                await OpenProject(unsupported,null,false); var c=Active;
                await WaitForSyntaxView();
                test(!c.IsGraph&&FindCompletion(c)==null&&syntaxView.Text.Length==0&&!completeAtCaret.Enabled,
                    "Locked equation remains unsupported by lexical tools.");
                documentTabs.SelectedTab=a.Page;
                a.Editor.Text="ruat-graph 1\r\n#"+new string('x',SyntaxLimit)+"\r\n";
                a.Editor.Select(a.Editor.TextLength,0);
                test(FindCompletion(a)==null&&syntaxView.Text.Length==0&&syntaxStatus.Text.Contains("64 Ki"),
                    "Oversized input fails closed without holding a stale preview.");
                a.Editor.Text=prefix;
                a.Editor.Select(at,0);
                if(!OpenCompletion(a))throw new InvalidOperationException("Expected completion after restoring the supported draft.");
                ((ToolStripMenuItem)completionMenu.Items[0]).PerformClick();
                ReplaceForTabTest(a,"\r\nwire \r\n","\r\nwire triple y\r\n");
                string saved=Path.Combine(Path.GetDirectoryName(evidence),"completed.ruaw");
                await SaveProject(saved,false);
                test(!a.Dirty&&a.Editor.Text.Replace("\r\n","\n")==raw.Replace("\r\n","\n")&&
                    GraphValue(await RunProject(null))==6.0&&File.Exists(saved),
                    "Completed source still saves/reopens and computes the original graph.");
                test(inputA.SequenceEqual(File.ReadAllBytes(first))&&inputB.SequenceEqual(File.ReadAllBytes(second)),
                    "Completion and coloring never changed the original input files.");
                result=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try
                {
                    using(var stream=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(stream,engine.Utf8))
                        writer.WriteLine(error??("PASS native source-tool assertions: "+checks));
                }
                catch {result=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=result;Close();
            }
        };
    }
}

