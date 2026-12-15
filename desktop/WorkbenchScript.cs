using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private const int ScriptSourceBytes=128*1024, ScriptReplyBytes=256*1024;
    private readonly Button cancelScript=new Button();
    private ScriptRun pendingScript;

    private sealed class ScriptRun : IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly long Revision;
        internal readonly string Source;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();
        internal ScriptRun(DocumentTab doc,string source)
        {Owner=doc;Revision=doc.Revision;Source=source;}
        public void Dispose(){Stop.Dispose();}
    }

    private string ScriptKind
    {
        get {return Caption("RUAT script subset (.m), not MATLAB","RUAT 自有脚本子集（.m），不是 MATLAB");}
    }

    private void InstallScriptButton(FlowLayoutPanel row)
    {
        cancelScript.Name="CancelScriptRun";
        ButtonLabel(cancelScript,"Cancel script run");
        cancelScript.Width=118;
        cancelScript.Visible=false;
        cancelScript.Click+=(o,e)=>CancelScriptRun(Active,true);
        row.Controls.Add(cancelScript);
    }

    private void ShowScriptControls(DocumentTab doc)
    {
        cancelScript.Text=Caption("Cancel script run","取消运行脚本");
        cancelScript.Enabled=cancelScript.Visible=pendingScript!=null&&pendingScript.Owner==doc&&
            !pendingScript.Stop.IsCancellationRequested;
    }

    private static bool ScriptPath(string path)
    {
        return String.Equals(Path.GetExtension(path),".m",StringComparison.OrdinalIgnoreCase);
    }

    private static string LocalScriptPath(string path,bool reading)
    {
        path=Path.GetFullPath(path);
        if(!ScriptPath(path)||path.StartsWith(@"\\",StringComparison.Ordinal))
            throw new InvalidDataException("Choose a standalone .m file on a local drive.");
        var type=new DriveInfo(Path.GetPathRoot(path)).DriveType;
        if(type!=DriveType.Fixed&&type!=DriveType.Removable&&type!=DriveType.Ram)
            throw new InvalidDataException("Scripts require a local drive.");
        string dir=Path.GetDirectoryName(path);
        for(var p=new DirectoryInfo(dir);p!=null;p=p.Parent)
        {
            if(!p.Exists||(p.Attributes&FileAttributes.ReparsePoint)!=0)
                throw new InvalidDataException("Script paths must use existing, unredirected local directories.");
        }
        if(reading&&(File.GetAttributes(path)&(FileAttributes.Directory|FileAttributes.ReparsePoint))!=0)
            throw new InvalidDataException("Script source must be a plain file.");
        return path;
    }

    private int CheckScriptText(string text)
    {
        if(text==null||text.IndexOf('\0')>=0)throw new InvalidDataException("RUAT scripts may not contain NUL.");
        int count=engine.Utf8.GetByteCount(text);
        if(count>ScriptSourceBytes)throw new InvalidDataException("RUAT script exceeds 128 KiB of UTF-8.");
        return count;
    }

    private string ReadScript(string path)
    {
        var bytes=new byte[ScriptSourceBytes+1];
        int count=0;
        using(var file=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read))
        {
            while(count<bytes.Length)
            {
                int n=file.Read(bytes,count,bytes.Length-count);
                if(n==0)break;
                count+=n;
            }
        }
        if(count>ScriptSourceBytes)throw new InvalidDataException("RUAT script exceeds 128 KiB of UTF-8.");
        string raw=engine.Utf8.GetString(bytes,0,count);
        CheckScriptText(raw);
        return raw;
    }

    private async Task OpenScript(string input)
    {
        string path=LocalScriptPath(input,true);
        string key=DraftStore.Key(path,null);
        foreach(var doc in documents)
        {
            if(doc.DraftKey!=key)continue;
            documentTabs.SelectedTab=doc.Page;
            return;
        }
        CheckDocumentBudget(null,0);
        string text=await Task.Run(()=>ReadScript(path));
        if(Disposing||IsDisposed)return;
        int bytes=CheckScriptText(text);
        CheckDocumentBudget(null,bytes);
        ApplyOpenedDocument(null,path,null,text,text,null,null,key,DraftStore.Digest(text),bytes,true);
    }

    private string ScriptText(DocumentTab doc)
    {
        // Unedited copies retain the exact valid UTF-8, including a BOM and
        // original line endings even if the native edit box displays them differently.
        return doc.Dirty?doc.Editor.Text:doc.Snapshot;
    }

    private async Task SaveScriptDialog()
    {
        using(var dialog=new SaveFileDialog
        {
            Filter=Caption("RUAT standalone script (*.m)|*.m","RUAT 独立脚本 (*.m)|*.m"),
            DefaultExt="m",AddExtension=true,OverwritePrompt=false,
            Title=Caption("Save Script As (new .m only)","另存脚本（仅新 .m）"),
            FileName=Path.GetFileNameWithoutExtension(Active.Path)+"-copy.m"
        })
        {
            if(dialog.ShowDialog(this)==DialogResult.OK)await SaveScriptAs(dialog.FileName);
        }
    }

    private async Task SaveScriptAs(string input)
    {
        var doc=Active;
        if(!doc.IsScript||!documents.Contains(doc))throw new InvalidOperationException("No active RUAT script.");
        string path=LocalScriptPath(input,false);
        if(documents.Exists(d=>String.Equals(d.Path,path,StringComparison.OrdinalIgnoreCase)))
            throw new InvalidOperationException("Choose a new path; a tab already uses this script name.");
        long revision=doc.Revision;
        string text=ScriptText(doc);
        int bytes=CheckScriptText(text);
        CheckDocumentBudget(doc,bytes);
        var oldOwn=doc.OwnedDraft;
        var oldRecovery=doc.RecoveredDraft;
        string oldKey=doc.DraftKey;
        var reply=await engine.Request(new[]{"session-script-save",path},text);
        if(reply.Code!=0)throw new InvalidDataException(reply.Text.Trim());
        var receipt=JsonView.Parse(reply.Text);
        if(!receipt.ContainsKey("schema")||!(receipt["schema"] is int)||(int)receipt["schema"]!=1||
            !receipt.ContainsKey("status")||!Object.Equals(receipt["status"],"script_saved")||
            !receipt.ContainsKey("bytes")||!(receipt["bytes"] is int)||(int)receipt["bytes"]!=bytes)
            throw new InvalidDataException("Unexpected script save receipt. The original was not changed.");
        if(!ScriptSaveOwner(doc,revision,oldKey))return;
        string observed=await Task.Run(()=>ReadScript(LocalScriptPath(path,true)));
        if(!ScriptSaveOwner(doc,revision,oldKey))return;
        if(!String.Equals(observed,text,StringComparison.Ordinal))
            throw new InvalidDataException("Script copy did not reopen with the saved bytes. Original tab kept.");
        ApplyOpenedDocument(doc,path,null,observed,observed,null,null,DraftStore.Key(path,null),
            DraftStore.Digest(observed),bytes,true);
        ScriptNote(doc,Caption("Script copy saved and reopened without running: ","脚本副本已保存并重新打开，未运行：")+
            Path.GetFileName(path),ScriptKind);
        var warning=RemoveCopies(oldKey,oldOwn,oldRecovery);
        if(warning!=null)RecoveryNote(doc,warning);
    }

    private bool ScriptSaveOwner(DocumentTab doc,long revision,string key)
    {
        return !Disposing&&!IsDisposed&&doc==Active&&doc.IsScript&&OpenRevision(doc,revision)&&doc.DraftKey==key;
    }

    private void ScriptNote(DocumentTab doc,string status,string text)
    {
        doc.Status=status;doc.Console=text;
        if(doc==Active&&!Disposing&&!IsDisposed){state.Text=status;output.Text=text;}
    }

    private void CancelScriptRun(DocumentTab doc,bool announce)
    {
        var ticket=pendingScript;
        if(ticket==null||ticket.Owner!=doc||ticket.Stop.IsCancellationRequested)return;
        ticket.Stop.Cancel();
        if(announce&&!Disposing&&!IsDisposed&&OpenRevision(doc,ticket.Revision))
            ScriptNote(doc,Caption("Script run cancelled. No results were applied.","脚本运行已取消，未接收结果。"),ScriptKind);
        if(!Disposing&&!IsDisposed)ShowScriptControls(Active);
    }

    private bool CurrentScript(ScriptRun ticket)
    {
        return !Disposing&&!IsDisposed&&pendingScript==ticket&&!ticket.Stop.IsCancellationRequested&&
            Active==ticket.Owner&&ticket.Owner.IsScript&&OpenRevision(ticket.Owner,ticket.Revision);
    }

    private static void ReadScriptReply(DriverResult reply)
    {
        if(reply.Text==null||reply.Text.Length>ScriptReplyBytes)
            throw new InvalidDataException("RUAT script reply exceeded the native display budget.");
        var map=JsonView.Parse(reply.Text);
        if(reply.Code!=0)
        {
            object details;
            if(map.TryGetValue("message",out details)&&details is string)
                throw new InvalidDataException((string)details);
            throw new InvalidDataException("The script engine did not finish; no partial variables were applied.");
        }
        object schema,status,layout,variables;
        if(!map.TryGetValue("schema",out schema)||!(schema is int)||((int)schema!=1&&(int)schema!=2)||
            !map.TryGetValue("status",out status)||!Object.Equals(status,"computed")||
            !map.TryGetValue("layout",out layout)||!Object.Equals(layout,"row-major")||
            !map.TryGetValue("variables",out variables)||!(variables is IDictionary<string,object>))
            throw new InvalidDataException("Unexpected script result. Use the matching Workbench and CLI.");
    }

    private async Task<DriverResult> RunScript()
    {
        var doc=Active;
        if(!doc.IsScript||pendingScript!=null||!documents.Contains(doc))return null;
        string text=ScriptText(doc);
        CheckScriptText(text);
        var ticket=new ScriptRun(doc,text);
        pendingScript=ticket;
        ScriptNote(doc,Caption("Running this script tab only…","仅运行当前脚本标签…"),ScriptKind);
        RevealResultDock();
        resultPages.SelectedTab=diagnosticsPage;
        ShowScriptControls(doc);
        try
        {
            var reply=await engine.Request(new[]{"session-script-run"},ticket.Source,ticket.Stop.Token);
            if(!CurrentScript(ticket))return null;
            ReadScriptReply(reply);
            ScriptNote(doc,Caption("Script computed (not independently validated).","脚本已计算（未独立验证）。"),reply.Text);
            return reply;
        }
        catch(Exception e)
        {
            if(CurrentScript(ticket))
                ScriptNote(doc,Caption("Script not completed.","脚本未完成。"),e.GetBaseException().Message);
            return null;
        }
        finally
        {
            if(pendingScript==ticket)pendingScript=null;
            ticket.Dispose();
            if(!Disposing&&!IsDisposed)ShowScriptControls(Active);
        }
    }
}
