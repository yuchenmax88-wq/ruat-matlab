using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitForScriptUi()
    {
        for(int attempt=0;attempt<500;attempt++)
        {
            if(!busy&&pendingScript==null)return;
            await Task.Delay(20);
        }
        throw new TimeoutException("Script UI request did not settle.");
    }

    private static double[] ScriptArray(string report,string name)
    {
        var value=JsonView.Map(JsonView.Map(JsonView.Parse(report)["variables"])[name]);
        return JsonView.List(value["data"]).Cast<object>().Select(x=>Convert.ToDouble(x,CultureInfo.InvariantCulture)).ToArray();
    }

    private static string ScriptTestRoot(string folder)
    {
        string temp=Path.GetFullPath(Path.GetTempPath()).TrimEnd('\\');
        string full=Path.GetFullPath(folder).TrimEnd('\\');
        if(!full.StartsWith(temp+"\\r05s-",StringComparison.OrdinalIgnoreCase)||
            !String.Equals(Path.GetDirectoryName(full),temp,StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("The smoke test needs its own r05s-* local temporary directory.");
        for(var p=new DirectoryInfo(full);p!=null;p=p.Parent)
            if(!p.Exists||(p.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new InvalidOperationException("The script test path must use real directories.");
        return full;
    }

    internal void SelfTestScript(string mode,string root)
    {
        ShowInTaskbar=false;Opacity=0;completionMenu.Opacity=0;
        Shown+=async (o,e)=>{
            int code=2,count=0;
            Action<bool,string> test=(ok,msg)=>{if(!ok)throw new InvalidDataException(msg);count++;};
            try
            {
                string dir=ScriptTestRoot(root);
                if(mode!="exercise"&&mode!="reopen")throw new InvalidDataException("Unknown script test mode.");
                string first=Path.Combine(dir,"First.m"), second=Path.Combine(dir,"Second.m");
                string copy=Path.Combine(dir,"Edited.m"), invalid=Path.Combine(dir,"InvalidCopy.m");
                var report=new Dictionary<string,object>();
                if(mode=="exercise")
                {
                    byte[] originalA=File.ReadAllBytes(LocalScriptPath(first,true));
                    byte[] originalB=File.ReadAllBytes(LocalScriptPath(second,true));
                    await OpenWorkbenchInput(first);
                    var a=Active;
                    test(a.IsScript&&!a.IsGraph&&a.Inspection==null&&a.Console==ScriptKind&&!a.Dirty,"Opening A is not computing or creating a fake engineering envelope.");
                    await OpenWorkbenchInput(second);
                    var b=Active;
                    test(b!=a&&b.Id!=a.Id&&b.IsScript&&b.Console==ScriptKind&&!b.Dirty,"Opening B starts a distinct, unevaluated script tab.");
                    test(!checkDraftButton.Enabled&&!workspaceList.Enabled&&!workspaceEvaluate.Enabled&&!loadGains.Enabled&&
                        !debugStart.Enabled&&!export.Enabled&&!inspectBindings.Enabled&&!HandleWorkspaceKey(Keys.F6)&&run.Enabled,
                        "No graph, matrix, saved workspace or engineering export entry leaks into an independent script.");
                    await SaveScriptAs(invalid);
                    test(b.Path==invalid&&!b.Dirty&&b.Console==ScriptKind&&originalB.SequenceEqual(File.ReadAllBytes(invalid)),
                        "An invalid B draft saves byte-for-byte as a new file without evaluation, including BOM/CRLF.");
                    run.PerformClick();
                    await WaitForScriptUi();
                    test(b.Console.Contains("line 2")&&!b.Console.Contains("\"computed\"")&&a.Console==ScriptKind,
                        "Only explicit B run reports line 2; no partially assigned value reached either tab.");
                    report["bad"]=b.Console;
                    documentTabs.SelectedTab=a.Page;
                    ReplaceForTabTest(a,"500 1000 2000","500 1100 2000");
                    test(a.Dirty&&a.Editor.CanUndoSource&&run.Enabled&&a.Console==ScriptKind,"A multi-line edit enables an explicit run but does not run.");
                    undoTabButton.PerformClick();
                    test(!a.Dirty&&a.Editor.CanRedoSource&&!b.Editor.CanRedoSource,"Native Undo and Redo belong only to A.");
                    redoTabButton.PerformClick();
                    test(a.Dirty&&a.Editor.Text.Contains("500 1100 2000"),"Native Redo restores the edited script.");
                    run.PerformClick();
                    await WaitForScriptUi();
                    test(a.Dirty&&a.Console.Contains("\"status\":\"computed\"")&&
                        ScriptArray(a.Console,"tau").SequenceEqual(new[]{500*1e-6,500*2e-6,1100*1e-6,1100*2e-6,2000*1e-6,2000*2e-6}),
                        "The actual Run button evaluates the frozen unsaved A source in a fresh workspace.");
                    test(b.Console.Contains("line 2")&&output.Text.Contains("\"tau\"")&&a.View==null&&a.RunReport==null,
                        "Native script output appears in the result view alone; B retains its own error.");
                    report["dirty_run"]=a.Console;
                    string frozen=a.Editor.Text;
                    run.PerformClick();
                    test(pendingScript!=null&&!pendingScript.Stop.IsCancellationRequested,"A run is pending when changing tabs.");
                    documentTabs.SelectedTab=b.Page;
                    documentTabs.SelectedTab=a.Page;
                    await WaitForScriptUi();
                    test(a.Console==ScriptKind&&b.Console.Contains("line 2")&&a.Editor.Text==frozen,
                        "Switch away and back cancels the exact request; no former output reappears.");
                    run.PerformClick();
                    test(pendingScript!=null&&cancelScript.Enabled,"An explicit Cancel control is available while running.");
                    cancelScript.PerformClick();
                    await WaitForScriptUi();
                    test(a.Console==ScriptKind&&a.Status.IndexOf("cancel",StringComparison.OrdinalIgnoreCase)>=0,
                        "The native Cancel button prevents late output publication.");
                    run.PerformClick();
                    test(pendingScript!=null,"A run is pending before edit.");
                    ReplaceForTabTest(a,"500 1100 2000","500 1200 2000");
                    undoTabButton.PerformClick();
                    await WaitForScriptUi();
                    test(a.Console==ScriptKind&&a.Editor.Text==frozen,"Edit then Undo does not restore a stale result.");
                    test(PersistDraft(a,true)&&TryCloseTab(a,d=>Departure.Keep),"An explicit Keep persists only the isolated private script draft.");
                    await OpenWorkbenchInput(first);
                    a=Active;
                    var recovered=drafts.List(a.DraftKey,a.DraftId).Entries.Single();
                    test(!a.Dirty&&a.Console==ScriptKind&&a.Editor.Text.Contains("500 1000 2000"),"Ordinary reopen does not apply or run a private draft.");
                    ApplyDraft(recovered,drafts.Read(a.DraftKey,recovered));
                    test(a.Dirty&&a.Console==ScriptKind&&a.Editor.Text==frozen&&a.Status.Contains("Not executed"),
                        "Explicitly recovered source is unevaluated.");
                    ReplaceForTabTest(a,"500 1100 2000","500 1300 2000");
                    bool collided=false;
                    try{await SaveScriptAs(invalid);}catch(InvalidOperationException){collided=true;}
                    test(collided&&a.Dirty&&a.Editor.Text.Contains("1300"),"Open existing target never changes working source or the saved copy.");
                    string existing=Path.Combine(dir,"Existing.m");
                    bool existingRejected=false;
                    try{await SaveScriptAs(existing);}catch(InvalidDataException){existingRejected=true;}
                    test(existingRejected&&File.ReadAllText(existing)=="% sentinel\n","Backend no-overwrite protects an existing path not open in any tab.");
                    ReplaceForTabTest(a,"500 1300 2000","500 1100 2000");
                    var huge="%"+new string('x',ScriptSourceBytes)+"\nA=999;";
                    ReplaceForTabTest(a,a.Editor.Text,huge);
                    bool runBlocked=false,saveBlocked=false;
                    try{await RunScript();}catch(InvalidDataException){runBlocked=true;}
                    try{await SaveScriptAs(copy);}catch(InvalidDataException){saveBlocked=true;}
                    test(runBlocked&&saveBlocked&&a.Editor.Text==huge&&!File.Exists(copy),
                        "An over-limit editor paste is kept verbatim but never run or partially saved.");
                    undoTabButton.PerformClick();
                    test(a.Editor.Text==frozen,"The oversized native paste can be undone without losing the valid draft.");
                    await SaveScriptAs(copy);
                    test(a.Path==copy&&!a.Dirty&&a.Console==ScriptKind&&!a.Editor.CanUndoSource&&
                        a.Status.Contains("without running")&&File.ReadAllText(copy).Contains("500 1100 2000"),
                        "Save As publishes and reopens exact edited script text without evaluating it.");
                    run.PerformClick();
                    await WaitForScriptUi();
                    test(a.Console==Convert.ToString(report["dirty_run"],CultureInfo.InvariantCulture),"Explicit repeat gets an identical fresh exact result.");
                    report["saved_run"]=a.Console;
                    foreach(string name in new[]{"Nul.m","NonUtf.m","Oversized.m"})
                    {
                        bool rejected=false;
                        try{await OpenWorkbenchInput(Path.Combine(dir,name));}
                        catch(InvalidDataException){rejected=true;}
                        catch(System.Text.DecoderFallbackException){rejected=true;}
                        test(rejected&&documents.Count==2&&Active==a&&a.Console==Convert.ToString(report["saved_run"]),
                            "Invalid input cannot open a tab or affect its neighbor: "+name);
                    }
                    await OpenWorkbenchInput(Path.Combine(dir,"Model.graph"));
                    test(!Active.IsScript&&Active.IsGraph&&!Active.Dirty&&checkDraftButton.Enabled&&run.Enabled,
                        "Ordinary model route coexists with two script tabs, with model tools restored.");
                    test(originalA.SequenceEqual(File.ReadAllBytes(first))&&originalB.SequenceEqual(File.ReadAllBytes(second))&&
                        originalB.SequenceEqual(File.ReadAllBytes(invalid)),"All original .m bytes and the unevaluated copy remain unchanged.");
                }
                else
                {
                    await OpenWorkbenchInput(copy);
                    var a=Active;
                    test(a.IsScript&&!a.Dirty&&a.Console==ScriptKind&&!a.Editor.CanUndoSource,
                        "New Workbench process opens the saved copy without replaying history or running.");
                    run.PerformClick();
                    await WaitForScriptUi();
                    test(ScriptArray(a.Console,"tau").SequenceEqual(new[]{500*1e-6,500*2e-6,1100*1e-6,1100*2e-6,2000*1e-6,2000*2e-6}),
                        "Independent process explicitly recalculates the saved matrix values.");
                    report["reopened_run"]=a.Console;
                }
                report["assertions"]=count;
                string json=new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(report);
                using(var f=new FileStream(Path.Combine(dir,mode+".json"),FileMode.CreateNew,FileAccess.Write))
                using(var writer=new StreamWriter(f,engine.Utf8))writer.WriteLine(json);
                code=0;
            }
            catch(Exception ex){Console.Error.WriteLine("RUAT script assertions passed before failure: "+count);Console.Error.WriteLine(ex);}
            finally
            {
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=code;
                Close();
            }
        };
    }
}
