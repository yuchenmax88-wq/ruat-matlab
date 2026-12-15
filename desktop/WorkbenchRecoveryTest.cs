using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    internal void SelfTestDraft(string input,string mode,string editedCopy,string results)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async (o,e)=>
        {
            int code=2;
            try
            {
                if(!drafts.Enabled)throw new InvalidOperationException("Set RUAT_DRAFT_DIR to an isolated absolute test directory.");
                byte[] initialFile=File.ReadAllBytes(input);
                await OpenProject(input,null,false);
                var stored=drafts.List(draftKey,draftId);
                if(dirty||source.Text!=initialSource)throw new InvalidDataException("Draft restored without permission.");
                if(mode=="write"||mode=="invalid-write")
                {
                    string latest=mode=="invalid-write"?source.Text+"\nINVALID SOURCE DRAFT\n":
                        isGraph?source.Text.Replace("gain V 3","gain V 4"):
                        source.Text.Replace("V5\t1\t5\tV","V5\t1\t10\tV").Replace("500.0,1000.0,2000.0","550.0,1000.0,2000.0");
                    source.Text=latest+"\n# Earlier editor revision\n";
                    if(!dirty||run.Enabled)throw new InvalidDataException("The unvalidated draft was executable.");
                    for(int i=0;i<30&&ownedDraft==null;++i) await Task.Delay(100);
                    if(ownedDraft==null)throw DraftNotPublished("first");
                    if(drafts.Read(draftKey,ownedDraft)!=source.Text)
                        throw new InvalidDataException("First recovery text differs from the editor.");
                    var older=ownedDraft;
                    if(mode=="invalid-write")await CheckLockedRecovery(older,latest);
                    else source.Text=latest;
                    for(int i=0;i<30&&ownedDraft.Revision==older.Revision;++i)await Task.Delay(100);
                    if(ownedDraft.Revision==older.Revision)throw DraftNotPublished("second");
                    if(drafts.Read(draftKey,ownedDraft)!=latest)
                        throw new InvalidDataException("Second recovery text differs from the editor.");
                    bool protectedLatest=false;
                    try{drafts.Remove(draftKey,older);}catch(IOException){protectedLatest=true;}
                    if(!protectedLatest||drafts.Read(draftKey,ownedDraft)!=latest)
                        throw new InvalidDataException("A newer draft revision was discarded using old metadata.");
                    // Close without the normal optional final flush. The next
                    // process can only see the file already written by the timer.
                }
                else if(mode=="none")
                {
                    if(stored.Entries.Count!=0||stored.Unreadable!=0)throw new InvalidDataException("This path should not share a recovery scope.");
                }
                else
                {
                    if(stored.Entries.Count==0)throw new InvalidDataException("No stored recovery copy found.");
                    if(mode=="discard")
                    {
                        drafts.Remove(draftKey,stored.Entries[0]);
                        if(drafts.List(draftKey,draftId).Entries.Count!=stored.Entries.Count-1)
                            throw new InvalidDataException("Discard removed an unrelated draft.");
                    }
                    else
                    {
                        var baseline=await RunProject(!isGraph&&results!=null?results+"-before":null);
                        if(isGraph&&GraphValue(baseline)!=6.0)throw new InvalidDataException("Unrestored graph did not retain 6 V.");
                        if(!isGraph)
                        {
                            if((string)baseline["point_checks"]!="pass")throw new InvalidDataException("Original RC checks changed.");
                            if(results!=null)CheckRcCsv(results+"-before",5.0);
                        }
                        bool allowed=mode!="stale",checkedButton=false;
                        using(var dlg=new RecoveryDialog(drafts,draftKey,baseDigest,draftId,true))
                        {
                            dlg.Opacity=0;
                            dlg.Shown+=(sender,args)=>dlg.SmokeSelect(allowed,ref checkedButton);
                            var response=dlg.ShowDialog(this);
                            if(!checkedButton || (response==DialogResult.OK)!=allowed)
                                throw new InvalidDataException("Recovery button state failed.");
                            if(allowed)ApplyDraft(dlg.SelectedDraft,dlg.SelectedSource);
                        }
                        if(allowed)
                        {
                            if(!dirty||run.Enabled)throw new InvalidDataException("Restored text lost the draft boundary.");
                            if(mode=="invalid-recover")
                            {
                                bool rejected=false;
                                try{await SaveProject(editedCopy,false);}catch(InvalidDataException){rejected=true;}
                                if(!rejected||File.Exists(editedCopy)||!source.Text.Contains("INVALID SOURCE DRAFT"))
                                    throw new InvalidDataException("Invalid draft was not safely preserved.");
                            }
                            else
                            {
                                if(hasReference)
                                {
                                    bool refused=false;
                                    try{await SaveProject(editedCopy,false);}catch(InvalidDataException){refused=true;}
                                    if(!refused||File.Exists(editedCopy))
                                        throw new InvalidDataException("Restoration detached the reference without permission.");
                                }
                                string old=draftKey;
                                await SaveProject(editedCopy,hasReference);
                                if(drafts.List(old,Guid.Empty).Entries.Count!=stored.Entries.Count-1)
                                    throw new InvalidDataException("Saving a restored copy left extra recovery entries.");
                                var updated=await RunProject(results);
                                if(isGraph)
                                {
                                    if(GraphValue(updated)!=8.0 || (string)updated["point_checks"]!="unchecked")
                                        throw new InvalidDataException("Restored graph did not yield unchecked 8 V.");
                                }
                                else
                                {
                                    CheckRcCsv(results,10.0);
                                    if((string)updated["point_checks"]!="fail"||!source.Text.Contains("550.0,1000.0,2000.0"))
                                        throw new InvalidDataException("Recovery changed checks or lost an edit.");
                                }
                            }
                        }
                        else if(dirty||source.Text!=initialSource)
                            throw new InvalidDataException("A stale draft changed the editor.");
                    }
                }
                if(!initialFile.SequenceEqual(File.ReadAllBytes(input)))
                    throw new InvalidDataException("Recovery changed the original source.");
                code=0;
            }
            catch(Exception ex){Console.Error.WriteLine(ex);}
            finally{dirty=false;Program.ExitCode=code;Close();}
        };
    }

    private InvalidDataException DraftNotPublished(string which)
    {
        return new InvalidDataException("No "+which+" recovery revision within deadline; timer="+
            draftTimer.Enabled+", pending="+Active.DraftDue.HasValue+". "+Active.RecoveryMessage);
    }

    // Only the test-created copy in this isolated recovery scope is locked.
    // Allow reading but not replacing it until one real timer attempt fails.
    private async Task CheckLockedRecovery(DraftEntry older,string latest)
    {
        var doc=Active;
        string original=source.Text;
        string path=Path.Combine(Environment.GetEnvironmentVariable("RUAT_DRAFT_DIR"),"v1",
            doc.DraftKey,older.Id.ToString("N")+".draft");
        using(var held=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read))
        {
            source.Text=latest;
            var due=doc.DraftDue;
            for(int i=0;i<30&&doc.DraftDue==due;++i)await Task.Delay(100);
            if(!due.HasValue||!doc.DraftDue.HasValue||doc.DraftDue==due||!draftTimer.Enabled)
                throw new InvalidDataException("No retry queued for a locked recovery copy. "+doc.RecoveryMessage);
            if(doc.OwnedDraft!=older||doc.LastPersisted!=original||drafts.Read(doc.DraftKey,older)!=original)
                throw new InvalidDataException("A failed recovery write advanced the saved revision.");
        }
        // No new edit: the normal second-revision checks require a real retry.
    }

    private static double GraphValue(IDictionary<string,object> r)
    {
        var report=JsonView.Map(r["engine"]);
        var final=JsonView.Map(JsonView.List(report["final"])[0]);
        return Convert.ToDouble(final["value"],CultureInfo.InvariantCulture);
    }
}
