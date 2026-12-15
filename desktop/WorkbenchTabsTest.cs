using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    // Test only: target this form's own edit control, with undo enabled.
    // This never uses the user's clipboard, SendKeys or a foreground window.
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)]
    private static extern IntPtr EditReplace(IntPtr handle,int message,IntPtr undo,string text);

    private static void ReplaceForTabTest(DocumentTab doc,string oldText,string newText)
    {
        int start=doc.Editor.Text.IndexOf(oldText,StringComparison.Ordinal);
        if(start<0)throw new InvalidDataException("Missing synthetic fixture text: "+oldText);
        doc.Editor.Select(start,oldText.Length);
        EditReplace(doc.Editor.Handle,0x00c2,new IntPtr(1),newText);
    }

    internal void SelfTestTabs(string first,string second,string destination)
    {
        ShowInTaskbar=false; Opacity=0;
        Shown+=async (sender,args)=>
        {
            int code=2, checks=0;
            string detail=null;
            Action<bool,string> check=(condition,why)=>{
                if(!condition)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                check(drafts.Enabled&&Directory.Exists(destination),"Expected isolated draft and artifacts roots.");
                first=Path.GetFullPath(first);
                second=Path.GetFullPath(second);
                byte[] originalA=File.ReadAllBytes(first), originalB=File.ReadAllBytes(second);
                await OpenProject(first,null,false);
                var a=Active;
                var initial=await RunProject(null);
                check(GraphValue(initial)==6.0&&a.RunReport!=null,"A has native 6 V result.");
                await OpenProject(second,null,false);
                var b=Active;
                check(documents.Count==2&&a.Id!=b.Id&&a.Path!=b.Path&&a.DraftKey!=b.DraftKey,
                    "Two same-named files have independent pages, identity and recovery scope.");
                check(a.Page.Text!=b.Page.Text&&a.Page.ToolTipText==first&&b.Page.ToolTipText==second,
                    "Same-named source tabs display different folders and full path tooltips.");
                check(preview==null&&bindings.Nodes.Count==0,"B does not show A's preview or resolved parameters.");
                check(GraphValue(await RunProject(null))==10.0,"B has its own native 10 V result.");
                await OpenProject(first,null,false);
                check(Active==a&&documents.Count==2&&preview==a.View&&GraphValue(a.RunReport)==6.0,
                    "Reopening the same source selects, rather than reloads, its existing tab.");
                ReplaceForTabTest(a,"gain V 3","gain V 4");
                check(a.Dirty&&a.Editor.CanUndo&&undoTabButton.Enabled&&a.View==null&&b.View!=null,
                    "Editing A invalidates A only and records native undo.");
                documentTabs.SelectedTab=b.Page;
                ReplaceForTabTest(b,"gain V 5","gain V 6");
                check(b.Dirty&&b.Editor.CanUndo&&b.View==null&&a.Dirty,"B edit leaves A untouched.");
                for(int i=0;i<30&&(a.OwnedDraft==null||b.OwnedDraft==null);i++)await Task.Delay(100);
                check(a.OwnedDraft!=null&&b.OwnedDraft!=null&&a.OwnedDraft.Id!=b.OwnedDraft.Id,
                    "Both autosaves fire, including the inactive tab.");
                check(drafts.Read(a.DraftKey,a.OwnedDraft).Contains("gain V 4")&&
                    drafts.Read(b.DraftKey,b.OwnedDraft).Contains("gain V 6"),"Draft content never crosses tabs.");
                documentTabs.SelectedTab=a.Page;
                undoTabButton.PerformClick();
                check(!a.Dirty&&a.Editor.Text==a.Initial&&a.View==null&&b.Dirty&&b.Editor.Text.Contains("gain V 6"),
                    "A's native undo restores only A and does not resurrect an old result.");
                check(a.OwnedDraft==null&&drafts.Read(b.DraftKey,b.OwnedDraft)==b.Editor.Text,
                    "A undo clears only A's own autosave.");

                busy=true; allowTabDuringRequest=true; RefreshControls();
                try
                {
                    // Real Rust request, not a mock. Edit and undo before its
                    // await continuation, then switch; revision differs even
                    // though the edited source is now byte-identical again.
                    var outdated=RunProject(null);
                    long runningRevision=a.Revision;
                    ReplaceForTabTest(a,"gain V 3","gain V 4");
                    undoTabButton.PerformClick();
                    check(a.Revision>runningRevision&&!a.Dirty,"Edit/undo changed the in-flight revision.");
                    documentTabs.SelectedTab=b.Page;
                    await outdated;
                    check(Active==b&&a.View==null&&b.View==null,"Stale actual engine completion stays hidden.");
                    documentTabs.SelectedTab=a.Page;
                    var valid=RunProject(null);
                    documentTabs.SelectedTab=b.Page;
                    await valid;
                    check(Active==b&&a.View!=null&&preview==null&&b.View==null,
                        "Valid background completion attaches only to its original document.");
                }
                finally { busy=false; allowTabDuringRequest=false; RefreshControls(); }

                documentTabs.SelectedTab=a.Page;
                check(preview==a.View&&GraphValue(a.RunReport)==6.0,"Switch restores the originating view.");
                ReplaceForTabTest(a,"gain V 3","gain V 4");
                check(PersistDraft(a,true),"A recovery scope is writable.");
                var aDraft=a.OwnedDraft; var bDraft=b.OwnedDraft;
                check(!TryCloseTab(b,d=>Departure.Cancel)&&documents.Count==2&&
                    drafts.Read(b.DraftKey,bDraft)==b.Editor.Text,"Cancel preserves tab B and its copy.");
                check(!CloseAllDocuments(d=>d==a?Departure.Discard:Departure.Cancel)&&
                    drafts.Read(a.DraftKey,aDraft)==a.Editor.Text&&drafts.Read(b.DraftKey,bDraft)==b.Editor.Text,
                    "Window-close cancellation never deletes the first tab's draft.");
                string aKey=a.DraftKey,bKey=b.DraftKey,bText=b.Editor.Text;
                check(TryCloseTab(b,d=>Departure.Keep)&&documents.Count==1&&
                    drafts.Read(bKey,b.OwnedDraft)==bText&&Active==a,"Keep-and-close keeps B's separate recovery.");
                string copy=Path.Combine(destination,"saved A.ruaw");
                Guid id=a.Id;
                await SaveProject(copy,false);
                check(Active==a&&a.Id==id&&a.Path==copy&&!a.Dirty&&a.DraftKey!=aKey&&documents.Count==1,
                    "Save As rebinds the same tab identity without cloning it.");
                check(drafts.List(aKey,Guid.Empty).Entries.Count==0&&drafts.List(bKey,Guid.Empty).Entries.Count==1,
                    "Save clears only A's old owned draft, not B's kept draft.");
                check(GraphValue(await RunProject(null))==8.0,"Saved A reopens and computes the edited value.");
                var frozen=File.ReadAllBytes(copy);
                ReplaceForTabTest(a,"gain V 4","gain V 7");
                check(PersistDraft(a,true)&&TryCloseTab(a,d=>Departure.Discard)&&documents.Count==0&&current==null,
                    "Discard closes only the intended final tab.");
                check(System.Linq.Enumerable.SequenceEqual(originalA,File.ReadAllBytes(first))&&
                    System.Linq.Enumerable.SequenceEqual(originalB,File.ReadAllBytes(second))&&
                    System.Linq.Enumerable.SequenceEqual(frozen,File.ReadAllBytes(copy)),
                    "No original or saved model was overwritten by edits/recovery.");
                await OpenProject(second,null,false);
                var retiring=Active;
                check(!retiring.Dirty&&retiring.Editor.Text==retiring.Initial,
                    "Kept recovery is discoverable but never silently applied on ordinary open.");
                busy=true; allowTabDuringRequest=true; RefreshControls();
                try
                {
                    var finishing=RunProject(null);
                    check(TryCloseTab(retiring,d=>Departure.Cancel)&&current==null,
                        "A clean tab can close while its real computation is in flight.");
                    await finishing;
                    check(retiring.View==null&&preview==null&&current==null,
                        "A closed tab's late computation never repaints another document.");
                }
                finally { busy=false; allowTabDuringRequest=false; RefreshControls(); }
                code=0;
            }
            catch(Exception error){detail=error.ToString();}
            finally
            {
                string file=Path.Combine(destination,"tab-evidence.txt");
                try
                {
                    using(var stream=new FileStream(file,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(stream,engine.Utf8))
                        writer.WriteLine(detail??("PASS native workbench tab assertions: "+checks));
                }
                catch { code=2; }
                // Hidden harness only: never prompt or touch an external draft.
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=code;
                Close();
            }
        };
    }
}

