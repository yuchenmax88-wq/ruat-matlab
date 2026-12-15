using System;
using System.Collections.Generic;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private void SelectGainForTest(string id)
    {
        bool found=false;
        foreach(ListViewItem item in gainList.Items)
        {
            item.Selected=((GainRow)item.Tag).Id==id;
            found|=item.Selected;
        }
        if(!found||SelectedGain(Active)==null||SelectedGain(Active).Id!=id)
            throw new InvalidDataException("The native Gain selector did not find "+id);
    }

    private async Task WaitForGainUi()
    {
        for(int i=0;i<250;i++)
        {
            if(!busy&&pendingGain==null)return;
            await Task.Delay(20);
        }
        throw new TimeoutException("The native properties request did not finish.");
    }

    private static void CheckGainOutputs(DocumentTab doc,IDictionary<string,object> result,double y)
    {
        var preview=doc.View;
        if(preview==null)throw new InvalidDataException("The active tab has no recorded waveform.");
        var channels=JsonView.List(preview["channels"]);
        if((string)result["status"]!="unchecked"||channels.Count!=2)
            throw new InvalidDataException("Expected a two-channel unchecked physical example.");
        var expected=new Dictionary<string,double>{{"y",y},{"z",6}};
        foreach(object raw in channels)
        {
            var channel=JsonView.Map(raw);
            var name=(string)channel["name"];
            var values=JsonView.List(channel["values"]);
            if(!expected.ContainsKey(name)||!Object.Equals(channel["unit"],"V")||values.Count!=4)
                throw new InvalidDataException("Unexpected Gain workflow channel schema.");
            foreach(object sample in values)
                if(Convert.ToDouble(sample)!=expected[name])throw new InvalidDataException("Unexpected analytic voltage.");
            expected.Remove(name);
        }
    }

    internal void SelfTestGain(string mode,string first,string second,string locked,string saved,string evidence)
    {
        if(mode=="trace-exercise"||mode=="trace-reopen")
        {
            SelfTestV05Trace(mode,first,second,locked,saved,evidence);
            return;
        }
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;string error=null;
            Action<bool,string> test=(ok,why)=>{if(!ok)throw new InvalidDataException(why);checks++;};
            try
            {
                test(drafts.Enabled,"Expected isolated native Gain draft storage.");
                var origin=engine.Utf8.GetString(File.ReadAllBytes(first));
                var rhs=engine.Utf8.GetString(File.ReadAllBytes(second));
                var lockedBytes=Convert.ToBase64String(File.ReadAllBytes(locked));
                var target="gain V\t3  # 旧值";
                var candidate=origin.Replace(target,"gain V\t4.25  # 旧值");
                test(candidate!=origin&&origin.StartsWith("\uFEFF",StringComparison.Ordinal)&&origin.Contains("𠮷"),
                    "Broken synthetic Gain fixture.");
                if(mode=="exercise")
                {
                    test(await OpenProject(first,null,false),"Original graph did not open.");
                    var a=Active;
                    CheckGainOutputs(a,await RunProject(null),6.0);
                    var originalView=a.View;
                    test(a.Editor.Text==origin&&a.View!=null&&!a.Dirty,"Expected exact original Unicode source and valid 6 V preview.");
                    resultPages.SelectedTab=gainPage;
                    loadGains.PerformClick();
                    await WaitForGainUi();
                    test(a.Gains!=null&&a.Gains.Rows.Count==2&&gainList.Items.Count==2,
                        "Native Inspect Gains must list exactly the compiler's two Gain blocks.");
                    SelectGainForTest("triple");
                    var row=SelectedGain(a);
                    test(row.Literal=="3"&&row.Unit=="1"&&row.Input=="V"&&row.Output=="V"&&
                        row.Line>1&&gainFactor.Text=="3"&&applyGain.Enabled,
                        "The actual Gain value and unit metadata were not presented.");
                    goToGain.PerformClick();
                    int offset=origin.IndexOf("3  # 旧值",StringComparison.Ordinal);
                    test(offset>=0&&a.Editor.SelectionStart==offset&&a.Editor.SelectionLength==1&&
                        a.Editor.SelectedText=="3"&&a.Editor.Text==origin,
                        "Native Go to factor must select the real UTF-16 literal, not its duplicate in a comment.");
                    long unchanged=a.Revision;
                    foreach(var input in new[]{"3","1e309","NaN","1,5","1e-999"})
                    {
                        gainFactor.Text=input;applyGain.PerformClick();await WaitForGainUi();
                        test(a.Editor.Text==origin&&a.Revision==unchanged&&a.View==originalView&&!a.Dirty,
                            "No-op or unsupported factor must not alter the draft, revision or valid view: "+input);
                    }
                    gainFactor.Text="4.25";
                    var wrongCaret=Ui(ApplyGainProperty,true);
                    a.Editor.Select(0,0);
                    await wrongCaret;
                    test(a.Editor.Text==origin&&a.Revision==unchanged&&gainStatus.Text.Contains("selection changed")&&a.View==originalView,
                        "An asynchronous edit must not overwrite a newly moved source selection.");

                    test(await OpenProject(second,null,false),"Independent graph did not open.");
                    var b=Active;
                    test(GraphValue(await RunProject(null))==10.0&&CurrentGains(b)==null&&a.Gains!=null,
                        "Reading a tab cannot apply the originating tab's Gain list or run data to it.");
                    documentTabs.SelectedTab=a.Page;
                    SelectGainForTest("triple");
                    gainFactor.Text="4.25";
                    var oldTab=Ui(ApplyGainProperty,true);
                    documentTabs.SelectedTab=b.Page;documentTabs.SelectedTab=a.Page;
                    await oldTab;
                    test(a.Editor.Text==origin&&a.Revision==unchanged&&b.Editor.Text==rhs&&
                        b.View!=null&&a.Gains!=null&&!a.Dirty,
                        "A switch away and back must still revoke the old verified edit.");
                    SelectGainForTest("triple");
                    gainFactor.Text="4.25";
                    var oldRevision=Ui(ApplyGainProperty,true);
                    a.Editor.Select(a.Editor.TextLength,0);
                    ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"# changed while validating\r\n");
                    a.Editor.UndoSource();
                    await oldRevision;
                    test(a.Editor.Text==origin&&a.Revision>unchanged&&CurrentGains(a)==null&&a.View==null&&!a.Dirty,
                        "An edit/Undo with identical bytes must not restore the superseded Gain validation or run.");

                    a.Editor.Select(a.Editor.TextLength,0);
                    ReplaceForCompletion(a.Editor.Handle,0x00c2,new IntPtr(1),"block triple gain V 3\r\n");
                    await Ui(InspectGainProperties,true);
                    test(CurrentGains(a)==null&&gainStatus.Text.Contains("duplicate block")&&!applyGain.Enabled,
                        "The properties editor must not infer a position or offer edits on a duplicate block.");
                    a.Editor.UndoSource();

                    test(await OpenProject(locked,null,false),"Project with a captured Canvas did not open.");
                    var protectedDoc=Active;
                    await Ui(InspectGainProperties,true);
                    test(protectedDoc.Gains!=null&&!protectedDoc.Gains.Editable&&gainStatus.Text.Contains("attached canvas")&&
                        !applyGain.Enabled&&Convert.ToBase64String(File.ReadAllBytes(locked))==lockedBytes,
                        "Existing Canvas assets are a read-only context for this property editor.");
                    test(TryCloseTab(protectedDoc,d=>Departure.Cancel),"Clean protected tab did not close.");

                    documentTabs.SelectedTab=a.Page;
                    await Ui(InspectGainProperties,true);
                    SelectGainForTest("triple");
                    goToGain.PerformClick();
                    gainFactor.Text="4.25";applyGain.PerformClick();await WaitForGainUi();
                    test(a.Editor.Text==candidate&&a.Editor.SelectionStart==offset&&a.Editor.SelectionLength==4&&
                        a.Editor.SelectedText=="4.25"&&a.Dirty&&a.Editor.CanUndoSource&&CurrentGains(a)==null,
                        "Applying a verified property must replace only the selected literal and adjust the native selection.");
                    test(a.View==null&&b.View!=null&&!run.Enabled&&a.Snapshot.Contains(target)&&a.GainMessage.Contains("Applied"),
                        "Applying the property is one unsaved source edit, not a re-run, model write or other tab edit.");
                    undoTabButton.PerformClick();
                    test(a.Editor.Text==origin&&a.Editor.CanRedoSource&&!a.Dirty&&a.Gains==null,
                        "Undo must restore exact original bytes and must not restore an older parameter page.");
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==candidate&&a.Dirty&&a.Editor.CanUndoSource&&a.Gains==null,
                        "Redo must replay only the native literal replacement.");
                    await WaitForSourceDraft(a);
                    test(a.OwnedDraft!=null&&drafts.Read(a.DraftKey,a.OwnedDraft)==candidate,
                        "The normal recovery timer must persist the exact applied source draft.");
                    await SaveProject(saved,false);
                    test(a.Editor.Text==candidate&&a.Path==saved&&!a.Dirty&&!a.Editor.CanRedoSource&&
                        !a.Editor.CanUndoSource&&a.Gains==null&&File.Exists(saved),
                        "Save As must reopen the new project with no prior source or property revision attached.");
                    CheckGainOutputs(a,await RunProject(null),8.5);
                    test(a.View!=null&&GraphValue(b.RunReport)==10.0,
                        "The edited project's native result is independent and keeps the other tab at 10 V.");
                    test(await OpenProject(first,null,false),"Could not reopen the unchanged original for the draft persistence check.");
                    var toKeep=Active;
                    await Ui(InspectGainProperties,true);
                    SelectGainForTest("triple");
                    gainFactor.Text="4.25";applyGain.PerformClick();await WaitForGainUi();
                    test(toKeep.Dirty&&toKeep.Editor.Text==candidate&&TryCloseTab(toKeep,d=>Departure.Keep),
                        "The property edit must be eligible for the ordinary explicit keep-draft choice.");
                    test(!documents.Contains(toKeep),"The persisted draft must not depend on the old native editor.");
                }
                else if(mode=="reopen")
                {
                    test(await OpenProject(saved,null,false),"Independent process couldn't reopen the saved project.");
                    var a=Active;
                    test(a.Editor.Text==candidate&&!a.Dirty&&!a.Editor.CanRedoSource&&a.Gains==null,
                        "Independent reopen lost exact source or inherited the old history.");
                    CheckGainOutputs(a,await RunProject(null),8.5);
                    resultPages.SelectedTab=gainPage;
                    loadGains.PerformClick();await WaitForGainUi();
                    SelectGainForTest("triple");
                    test(SelectedGain(a).Literal=="4.25"&&gainFactor.Text=="4.25"&&SelectedGain(a).Unit=="1",
                        "The real compiler still sees the exact authored Gain after a restart.");
                    test(await OpenProject(first,null,false),"Original source did not reopen separately from its saved copy.");
                    var restored=Active;
                    var available=drafts.List(restored.DraftKey,restored.DraftId).Entries;
                    test(restored.Editor.Text==origin&&!restored.Dirty&&available.Count==1,
                        "A persisted Gain draft must not silently overwrite the original when reopened.");
                    var item=available[0];
                    ApplyDraft(item,drafts.Read(restored.DraftKey,item));
                    test(restored.Editor.Text==candidate&&restored.Dirty&&!restored.Editor.CanUndoSource&&!restored.Editor.CanRedoSource,
                        "Explicit recovery preserves the one-token source patch, not the transient undo stack.");
                    await Ui(InspectGainProperties,true);
                    SelectGainForTest("triple");
                    test(SelectedGain(restored).Literal=="4.25"&&TryCloseTab(restored,dismiss=>Departure.Discard),
                        "The recovered Gain must be independently inspectable, with explicit test draft cleanup.");
                }
                else throw new InvalidDataException("Unknown Gain native test mode.");
                test(engine.Utf8.GetString(File.ReadAllBytes(first))==origin&&engine.Utf8.GetString(File.ReadAllBytes(second))==rhs&&
                    Convert.ToBase64String(File.ReadAllBytes(locked))==lockedBytes,"An original project or its asset changed.");
                exit=0;
            }
            catch(Exception ex){error=ex.ToString();}
            finally
            {
                try{WriteHistoryEvidence(evidence,error??("PASS native Gain properties "+mode+" assertions: "+checks));}
                catch{exit=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=exit;Close();
            }
        };
    }

    // Two test-only modes behind the existing --self-test-gain entry. Both
    // exercise the real Workbench, companion, keyboard dispatch and controls.
    private static void GuardV05TracePaths(string first,string second,string model,string saved,string evidence)
    {
        string folder=Path.GetDirectoryName(Path.GetFullPath(evidence));
        string temp=Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\')+"\\";
        string prefix=folder.TrimEnd('\\')+"\\";
        if(!prefix.StartsWith(temp,StringComparison.OrdinalIgnoreCase)||
            !Path.GetFileName(folder).StartsWith("ruat-v05-loop-",StringComparison.Ordinal)||
            !String.Equals(Path.GetDirectoryName(folder),temp.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase)||
            new DriveInfo(Path.GetPathRoot(folder)).DriveType!=DriveType.Fixed)
            throw new InvalidDataException("Synthetic V0.5 trace requires a guarded local temp directory.");
        var paths=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach(string input in new[]{first,second,model,saved,evidence})
        {
            string full=Path.GetFullPath(input);
            if(!full.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)||!paths.Add(full))
                throw new InvalidDataException("Every V0.5 trace path must be distinct and inside the test directory.");
            for(string current=full;current!=null;current=Path.GetDirectoryName(current))
            {
                if((File.Exists(current)||Directory.Exists(current))&&
                    (File.GetAttributes(current)&FileAttributes.ReparsePoint)!=0)
                    throw new InvalidDataException("V0.5 trace never accesses a redirected path.");
            }
        }
        if(File.Exists(evidence)||Directory.Exists(evidence))
            throw new InvalidDataException("The test evidence file is new only.");
    }

    private static void CheckV05TraceWave(DocumentTab doc,IDictionary<string,object> result,double y)
    {
        CheckGainOutputs(doc,result,y);
        if(!Object.Equals(result["point_checks"],"unchecked")||
            !Object.Equals(JsonView.Map(result["reference"])["status"],"unchecked")||
            Convert.ToInt32(doc.View["samples"])!=4)
            throw new InvalidDataException("Trace is not the full unchecked four-sample synthetic graph.");
        var time=JsonView.List(doc.View["time_s"]);
        var expect=new[]{0.0,0.1,0.2,0.3};
        if(time.Count!=expect.Length)throw new InvalidDataException("Unexpected trace time shape.");
        for(int i=0;i<expect.Length;i++)
            if(BitConverter.DoubleToInt64Bits(Convert.ToDouble(time[i],System.Globalization.CultureInfo.InvariantCulture))!=
                BitConverter.DoubleToInt64Bits(expect[i]))
                throw new InvalidDataException("Actual F7/F6 workflow lost the original graph timestamps.");
    }

    private async Task V05TraceF7(DocumentTab a,Action<bool,string> test)
    {
        long revision=a.Revision;string snapshot=a.Snapshot,source=a.Editor.Text;
        var graph=a.View;var runReport=a.RunReport;bool dirty=a.Dirty;
        var key=new Message();
        test(a==Active&&ProcessCmdKey(ref key,Keys.F7)&&resultPages.SelectedTab==draftCheckPage,"F7 dispatches on A.");
        await AwaitDraftCheckUi();
        var accepted=CurrentDraftCheck(a);
        test(accepted!=null&&accepted.Accepted&&a.Revision==revision&&Object.ReferenceEquals(a.Snapshot,snapshot)&&
            a.Editor.Text==source&&a.Dirty==dirty&&a.View==graph&&a.RunReport==runReport,
            "F7 validates the same revision without saving, running, or altering results.");
    }

    private async Task V05TraceWorkspace(DocumentTab doc,string expectedAns,Action<bool,string> test)
    {
        var key=new Message();
        test(doc==Active&&ProcessCmdKey(ref key,Keys.F6)&&resultPages.SelectedTab==workspacePage&&workspaceList.Enabled,
            "Original F6 remains the workspace list/matrix interface.");
        workspaceList.PerformClick();await WaitForWorkspaceUi();
        test(doc.WorkspaceVariables!=null&&doc.WorkspaceVariables.Count==2&&
            doc.WorkspaceVariables.Exists(v=>v.Name=="Big"&&v.Shape=="2 x 2"&&v.Unit==null)&&
            doc.WorkspaceVariables.Exists(v=>v.Name=="ans"&&v.Shape=="1 x 1"&&v.Unit==null)&&
            !doc.WorkspaceVariables.Exists(v=>v.Name=="Injected"),
            "F6 shows only the saved attached Big and ans, not the inert history statement.");
        SubmitWorkspaceForTest("show ans");await WaitForWorkspaceUi();
        test(doc.WorkspaceValue!=null&&doc.WorkspaceValue.Cell(0,0)==expectedAns&&
            workspaceValues.Rows.Count==1&&workspaceValues.Columns.Count==1,
            "The real F6 table displays the exact saved ans.");
    }

    private async Task V05TraceScalar(DocumentTab doc,Action<bool,string> test)
    {
        string source=doc.Editor.Text,snapshot=doc.Snapshot;long revision=doc.Revision;
        var currentValue=doc.WorkspaceValue;var runReport=doc.RunReport;var wave=doc.View;
        test(doc==Active&&resultPages.SelectedTab==workspacePage&&workspacePreviewEntry.Enabled&&
            currentValue!=null&&currentValue.Cell(0,0)=="17","Scalar preview begins on the same saved A and ans=17.");
        workspacePreviewEntry.PerformClick();
        test(resultPages.SelectedTab==workspaceScalarPage&&workspaceEvaluate.Enabled&&workspaceScalarResult.ReadOnly,
            "Use the real separate scalar preview page.");
        SubmitScalarWorkspaceForTest("2 * Big(1,1) + ans");
        await WaitForWorkspaceUi();
        var scalar=ScalarWorkspace(doc);
        test(scalar.Value=="19"&&scalar.Bits=="4033000000000000"&&workspaceScalarResult.Text.Contains(" = 19")&&
            workspaceScalarNote.Text.Contains("Nothing was saved"),
            "Explicit preview reads saved inputs, returns exact 19, and states it is read-only.");
        test(doc.Revision==revision&&Object.ReferenceEquals(doc.Snapshot,snapshot)&&doc.Editor.Text==source&&
            !doc.Dirty&&doc.WorkspacePatch==null&&doc.WorkspaceValue==currentValue&&doc.RunReport==runReport&&doc.View==wave,
            "Scalar preview does not change the source, saved snapshot, workspace grid, or waveform.");
        workspacePreviewBack.PerformClick();
        test(resultPages.SelectedTab==workspacePage&&workspaceCommand.Text=="show ans"&&
            workspaceValues.Rows.Count==1&&(string)workspaceValues.Rows[0].Cells[0].Value=="17",
            "Returning to F6 preserves the original inspection.");
        SubmitWorkspaceForTest("show ans");await WaitForWorkspaceUi();
        test(doc.WorkspaceValue!=null&&doc.WorkspaceValue.Cell(0,0)=="17","A fresh original F6 query proves preview did not replace saved ans.");
    }


    private void SelfTestV05Trace(string mode,string first,string second,string model,string saved,string evidence)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async(s,e)=>{
            int checks=0,exit=2;bool evidenceAllowed=false;
            var notes=new List<string>();
            Action<bool,string> test=(pass,description)=>{
                if(!pass)throw new InvalidDataException(description);
                checks++;notes.Add("PASS "+description);
            };
            try
            {
                GuardV05TracePaths(first,second,model,saved,evidence);
                evidenceAllowed=true;
                test(drafts.Enabled,"Isolated V0.5 trace draft store is enabled.");
                var aBytes=Convert.ToBase64String(File.ReadAllBytes(first));
                var bBytes=Convert.ToBase64String(File.ReadAllBytes(second));
                var modelBytes=File.ReadAllBytes(model);
                string origin=engine.Utf8.GetString(modelBytes);
                const string oldFactor="gain V\t3  # 旧值";
                const string newFactor="gain V\t4.25  # 旧值";
                int token=origin.IndexOf(oldFactor,StringComparison.Ordinal);
                test(token>=0&&token==origin.LastIndexOf(oldFactor,StringComparison.Ordinal)&&
                    origin.StartsWith("\uFEFF",StringComparison.Ordinal)&&origin.Contains("𠮷"),"Use one explicit BOM/CRLF synthetic Gain token.");
                string desired=origin.Replace(oldFactor,newFactor);

                if(mode=="trace-exercise")
                {
                    test(!File.Exists(saved)&&!Directory.Exists(saved),"A1 must be a fresh destination.");
                    test(await OpenProject(first,null,false),"Open packed graph A, not the fixture .graph source.");
                    var a=Active;
                    test(a.IsGraph&&a.HasAttachedWorkspace&&!a.HasReference&&
                        a.Path==first&&a.Editor.Text==origin&&!a.Dirty,"A is the one clean graph project with an attached workspace.");
                    CheckV05TraceWave(a,await RunProject(null),6);
                    test(await OpenProject(second,null,false),"Open independent B beside A.");
                    var b=Active;string bSource=b.Editor.Text,bSnapshot=b.Snapshot;
                    long bRevision=b.Revision;
                    test(b!=a&&b.Path==second&&b.Id!=a.Id,"B has an independent real native tab.");
                    CheckV05TraceWave(b,await RunProject(null),10);
                    await V05TraceWorkspace(b,"71",test);
                    var bReport=b.RunReport;var bWave=b.View;var bWorkspace=b.WorkspaceValue;
                    documentTabs.SelectedTab=a.Page;
                    await V05TraceF7(a,test);
                    await V05TraceWorkspace(a,"17",test);
                    await V05TraceScalar(a,test);
                    test(ScalarWorkspace(b).Value==null&&b.RunReport==bReport&&b.WorkspaceValue==bWorkspace,
                        "Preview and original F6 stay isolated from B.");

                    resultPages.SelectedTab=gainPage;loadGains.PerformClick();await WaitForGainUi();
                    SelectGainForTest("triple");
                    test(SelectedGain(a).Literal=="3"&&gainFactor.Text=="3"&&applyGain.Enabled,"Inspect the real editable Gain coefficient.");
                    goToGain.PerformClick();
                    gainFactor.Text="4.25";applyGain.PerformClick();await WaitForGainUi();
                    test(Active==a&&a.Editor.Text==desired&&a.Dirty&&a.Editor.CanUndoSource&&!run.Enabled&&a.View==null&&
                        a.WorkspacePatch==null&&ScalarWorkspace(a).Value==null,"One Gain edit replaces only its literal, fences run, and invalidates the old preview.");
                    await V05TraceF7(a,test);
                    undoTabButton.PerformClick();
                    test(a.Editor.Text==origin&&!a.Dirty&&a.Editor.CanRedoSource&&a.View==null&&ScalarWorkspace(a).Value==null,
                        "One real Undo restores authored bytes, not an obsolete snapshot result.");
                    redoTabButton.PerformClick();
                    test(a.Editor.Text==desired&&a.Dirty&&a.Editor.CanUndoSource&&!run.Enabled,
                        "One real Redo reapplies only the gain edit; still no unsaved run.");
                    await WaitForSourceDraft(a);
                    test(a.OwnedDraft!=null&&drafts.Read(a.DraftKey,a.OwnedDraft)==desired,
                        "Ordinary isolated autosave holds only the intentional model draft.");
                    var aId=a.Id;
                    GuardV05TracePaths(first,second,model,saved,evidence);
                    await SaveProject(saved,false);
                    test(Active==a&&a.Id==aId&&a.Path==saved&&!a.Dirty&&a.Editor.Text==desired&&
                        a.WorkspacePatch==null&&a.OwnedDraft==null&&!a.Editor.CanUndoSource&&!a.Editor.CanRedoSource,
                        "Save As rebinds the same native tab to the new A1 with no stale edit history.");
                    CheckV05TraceWave(a,await RunProject(null),8.5);
                    await V05TraceWorkspace(a,"17",test);
                    test(documents.Contains(b)&&b.Revision==bRevision&&b.Snapshot==bSnapshot&&b.Editor.Text==bSource&&
                        b.RunReport==bReport&&b.View==bWave&&b.WorkspaceValue==bWorkspace&&bWorkspace.Cell(0,0)=="71",
                        "B remains unedited with its own waveform and inspection.");
                }
                else if(mode=="trace-reopen")
                {
                    test(File.Exists(saved)&&await OpenProject(saved,null,false),"Independent process opens the previously published A1.");
                    var a=Active;
                    test(a.Path==saved&&a.IsGraph&&a.HasAttachedWorkspace&&!a.HasReference&&
                        a.Editor.Text==desired&&!a.Dirty&&!a.Editor.CanUndoSource&&!a.Editor.CanRedoSource,
                        "A1 reload has correct source and workspace, no prior history, canvas or reference.");
                    await V05TraceF7(a,test);
                    CheckV05TraceWave(a,await RunProject(null),8.5);
                    await V05TraceWorkspace(a,"17",test);
                    await V05TraceScalar(a,test);
                    resultPages.SelectedTab=gainPage;loadGains.PerformClick();await WaitForGainUi();
                    SelectGainForTest("triple");
                    test(SelectedGain(a).Literal=="4.25"&&gainFactor.Text=="4.25","Reopened A1 reads the authored Gain, not the previous window's state.");
                }
                else throw new InvalidDataException("Invalid V0.5 trace mode.");
                test(Convert.ToBase64String(File.ReadAllBytes(first))==aBytes&&Convert.ToBase64String(File.ReadAllBytes(second))==bBytes&&
                    Convert.ToBase64String(File.ReadAllBytes(model))==Convert.ToBase64String(modelBytes),
                    "Both original .ruaw files and the synthetic model source are byte-identical.");
                notes.Add("PASS native V0.5 trace "+mode+" assertions: "+checks);
                exit=0;
            }
            catch(Exception problem){notes.Add("FAIL "+problem.GetType().Name+": "+problem.GetBaseException().Message);}
            finally
            {
                try
                {
                    if(evidenceAllowed)
                    {
                        GuardV05TracePaths(first,second,model,saved,evidence);
                        using(var file=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                        using(var writer=new StreamWriter(file,engine.Utf8))
                        {
                            writer.WriteLine("Mode: "+mode+"; PID: "+System.Diagnostics.Process.GetCurrentProcess().Id);
                            foreach(string line in notes)writer.WriteLine(line);
                        }
                    }
                }
                catch{exit=2;}
                foreach(var doc in documents){doc.Dirty=false;doc.DraftDue=null;}
                Program.ExitCode=exit;Close();
            }
        };
    }

}
