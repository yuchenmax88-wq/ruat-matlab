using System;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly Timer draftTimer=new Timer { Interval=150 };
    private readonly Button recovery=new Button();
    private readonly Label recoveryState=new Label();

    // Retain the legacy single-document smoke harness accessors. Storage
    // and timer writes below always take an explicit document owner.
    private string draftKey { get { return Active.DraftKey; } }
    private string baseDigest { get { return Active.BaseDigest; } }
    private Guid draftId { get { return Active.DraftId; } }
    private DraftEntry ownedDraft { get { return Active.OwnedDraft; } }

    private Panel RecoveryBar()
    {
        ButtonLabel(recovery,"Recovery…");
        recovery.Width=112;
        recovery.Dock=DockStyle.Left;
        recoveryState.Dock=DockStyle.Fill;
        recoveryState.AutoEllipsis=true;
        recoveryState.Padding=new Padding(6,6,0,0);
        var bar=new Panel { Dock=DockStyle.Bottom,Height=30,Padding=new Padding(6,1,3,1) };
        bar.Controls.Add(recoveryState);
        bar.Controls.Add(recovery);
        recovery.Click+=async (o,e)=>await Ui(ShowRecovery);
        draftTimer.Tick+=(o,e)=>
        {
            var now=DateTime.UtcNow;
            bool pending=false;
            foreach(var doc in documents)
            {
                if(!doc.DraftDue.HasValue)continue;
                if(doc.DraftDue.Value>now){pending=true;continue;}
                doc.DraftDue=null;
                if(doc.DraftScheduledRevision!=doc.Revision)continue;
                PersistDraft(doc,false,true);
                if(doc.DraftDue.HasValue)pending=true;
            }
            if(!pending)draftTimer.Stop();
        };
        return bar;
    }

    private void RecoveryNote(DocumentTab doc,string message)
    {
        doc.RecoveryMessage=message;
        if(doc==Active)recoveryState.Text=message;
    }

    private void SourceChanged(DocumentTab doc)
    {
        if(doc.Path==null)return;
        doc.Revision++;
        CancelScriptRun(doc,false);
        CancelScienceRevision(doc);
        InvalidateDraftCheck(doc);
        doc.Dirty=doc.Editor.Text!=doc.Initial;
        InvalidateWorkspace(doc);
        InvalidateBindings(doc);
        InvalidateGainProperties(doc);
        InvalidateNativeDebug(doc);
        ActiveSourceToolsChanged(doc);
        doc.DraftDue=null;
        doc.DraftRetries=0;
        SetTabTitle(doc);
        ClearDocumentResult(doc);
        doc.Status=doc.IsScript
            ?(doc.Dirty?Caption("Unsaved script draft. Run explicitly or Save As a new .m.","脚本草稿未保存，可明确运行或另存新 .m。"):Caption("Script matches its saved source.","脚本与已保存来源一致。"))
            :(doc.Dirty?"Unsaved draft. Save As to validate it before running.":"Source matches the loaded project.");
        if(doc.Dirty)
        {
            doc.Console=doc.IsScript?ScriptKind:"Unvalidated draft. Previous result hidden; save the source as a new project to run it.";
            if(drafts.Enabled)
            {
                RecoveryNote(doc,"Waiting to save a private recovery copy…");
                doc.DraftScheduledRevision=doc.Revision;
                doc.DraftDue=DateTime.UtcNow.AddMilliseconds(600);
                if(!draftTimer.Enabled)draftTimer.Start();
            }
            else RecoveryNote(doc,"Recovery storage is disabled.");
        }
        else
        {
            var problem=RemoveCopies(doc.DraftKey,doc.OwnedDraft,null);
            if(problem==null){doc.OwnedDraft=null;doc.LastPersisted=null;}
            doc.RecoveredDraft=null;
            doc.Console=doc.IsScript?ScriptKind:"Source matches the saved snapshot. Run to compute fresh results.";
            DescribeRecovery(doc,problem);
        }
        if(doc==Active)
        {
            state.Text=doc.Status; output.Text=doc.Console;
            RefreshControls();
        }
    }

    private string RemoveCopies(string key,DraftEntry own,DraftEntry restored)
    {
        if(!drafts.Enabled || key==null)return null;
        // Never discard another window's newer revision.
        foreach(var entry in new[]{restored,own})
        {
            try{drafts.Remove(key,entry);}
            catch(Exception ex){return "Recovery copy was not cleared: "+ex.Message;}
        }
        return null;
    }

    private void DescribeRecovery(DocumentTab doc,string message)
    {
        if(message!=null){RecoveryNote(doc,message);return;}
        if(!drafts.Enabled){RecoveryNote(doc,"Recovery storage is disabled.");return;}
        if(doc.DraftKey==null){RecoveryNote(doc,"Recovery uses private local copies, not original files.");return;}
        try
        {
            var list=drafts.List(doc.DraftKey,doc.DraftId);
            int matches=list.Entries.FindAll(d=>d.BaseDigest==doc.BaseDigest).Count;
            int outdated=list.Entries.Count-matches;
            RecoveryNote(doc,list.Entries.Count==0&&list.Unreadable==0?
                "No saved draft for this source.":
                "Stored drafts: "+matches+" matching, "+outdated+" earlier base, "+list.Unreadable+" unreadable. Review with Recovery.");
        }
        catch(Exception ex){RecoveryNote(doc,"Recovery unavailable: "+ex.Message);}
    }

    private static bool IsDraftLockConflict(Exception ex)
    {
        // HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION).
        return ex is System.IO.IOException &&
            (ex.HResult==unchecked((int)0x80070020)||ex.HResult==unchecked((int)0x80070021));
    }

    private bool PersistDraft(DocumentTab doc,bool refresh,bool automatic=false)
    {
        if(!doc.Dirty || doc.Path==null)return true;
        if(!drafts.Enabled){RecoveryNote(doc,"Recovery storage is disabled.");return false;}
        string text=doc.Editor.Text;
        if(!refresh && doc.OwnedDraft!=null && text==doc.LastPersisted)
        {
            RecoveryNote(doc,"Text matches the last private recovery write. Original unchanged; changes are not yet validated.");
            return true;
        }
        try
        {
            if(doc.IsScript)CheckScriptText(text);
            doc.OwnedDraft=drafts.Write(doc.DraftKey,doc.DraftId,doc.BaseDigest,text,!automatic);
            doc.LastPersisted=text;
            RecoveryNote(doc,"Private recovery copy saved. Original unchanged; changes are not yet validated.");
            return true;
        }
        catch(Exception ex)
        {
            string status="";
            if(automatic)
            {
                status="no automatic retry. ";
                if(IsDraftLockConflict(ex)&&doc.DraftScheduledRevision==doc.Revision)
                {
                    if(doc.DraftRetries<2)
                    {
                        ++doc.DraftRetries;
                        doc.DraftDue=DateTime.UtcNow.AddMilliseconds(doc.DraftRetries==1?750:1500);
                        status="retry "+doc.DraftRetries+"/2 queued. ";
                    }
                    else status="both retries failed; edit again or Save As. ";
                }
            }
            RecoveryNote(doc,"Could not save recovery copy: "+status+ex.GetType().Name+
                " (0x"+ex.HResult.ToString("X8")+"): "+ex.Message);
            return false;
        }
    }

    private Task ShowRecovery()
    {
        var doc=Active;
        using(var dialog=new RecoveryDialog(drafts,doc.DraftKey,doc.BaseDigest,doc.DraftId,!doc.Dirty))
        {
            if(dialog.ShowDialog(this)==DialogResult.OK)
            {
                if(Active!=doc)throw new InvalidOperationException("The selected document changed during recovery.");
                ApplyDraft(dialog.SelectedDraft,dialog.SelectedSource);
                return Task.FromResult(0);
            }
        }
        if(!doc.Dirty)DescribeRecovery(doc,null);
        return Task.FromResult(0);
    }

    private void ApplyDraft(DraftEntry selected,string text)
    {
        var doc=Active;
        if(doc.Dirty || selected==null || selected.BaseDigest!=doc.BaseDigest)
            throw new InvalidOperationException("Cannot apply this draft to the current saved source.");
        if(doc.IsScript)CheckScriptText(text);
        doc.RecoveredDraft=selected;
        doc.Editor.Text=text;
        doc.Editor.ResetHistory();
        if(!doc.Dirty)
        {
            SourceChanged(doc);
            if(!doc.Dirty)DescribeRecovery(doc,"The recovered draft already matches the editor; nothing was applied.");
        }
        else
        {
            doc.Status=doc.IsScript
                ?Caption("Recovered script text. Not executed. Run explicitly or Save As a new .m.","脚本文本已恢复，未执行。可明确运行或另存新 .m。")
                :"Recovered unvalidated draft. Save As before running.";
            if(doc==Active)state.Text=doc.Status;
            PersistDraft(doc,false);
        }
    }
}

