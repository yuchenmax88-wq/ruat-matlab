using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

internal sealed class RecoveryDialog : Form
{
    private readonly DraftStore store;
    private readonly string key, baseDigest;
    private readonly Guid exclude;
    private readonly bool canRestore;
    private readonly ListBox list = new ListBox();
    private readonly TextBox content = new TextBox();
    private readonly Button restore = new Button(), discard = new Button();
    private readonly Label note = new Label();
    private DraftListing items;
    private string selectedText;
    public DraftEntry SelectedDraft { get; private set; }
    public string SelectedSource { get; private set; }

    internal RecoveryDialog(DraftStore store,string key,string baseDigest,Guid exclude,bool canRestore)
    {
        this.store=store;this.key=key;this.baseDigest=baseDigest;this.exclude=exclude;this.canRestore=canRestore;
        Text="Draft recovery — not a project";
        Width=800; Height=550; MinimumSize=new Size(580,430);
        StartPosition=FormStartPosition.CenterParent; ShowInTaskbar=false;
        var command=new FlowLayoutPanel { Dock=DockStyle.Bottom, Height=45, Padding=new Padding(6), WrapContents=false };
        restore.Text="Restore into editor";restore.Width=155;
        discard.Text="Discard this draft…";discard.Width=145;
        var close=new Button { Text="Close",Width=100, DialogResult=DialogResult.Cancel };
        command.Controls.AddRange(new Control[] {restore,discard,close});
        CancelButton=close;
        note.Dock=DockStyle.Top; note.Height=52; note.Padding=new Padding(8);
        list.Dock=DockStyle.Top; list.Height=122;
        content.Dock=DockStyle.Fill; content.Multiline=true; content.ReadOnly=true;
        content.ScrollBars=ScrollBars.Both;content.WordWrap=false;content.Font=new Font("Consolas",9F);
        Controls.Add(content); Controls.Add(list); Controls.Add(note); Controls.Add(command);
        list.SelectedIndexChanged+=(o,e)=>PreviewSelected();
        discard.Click+=(o,e)=>DiscardSelected();
        restore.Click+=(o,e)=>
        {
            if(!restore.Enabled || list.SelectedIndex<0) return;
            // Recheck the revision at click time, not only when the list was populated.
            try
            {
                var selected=items.Entries[list.SelectedIndex];
                SelectedSource=store.Read(key,selected);
                SelectedDraft=selected;
                DialogResult=DialogResult.OK;
                Close();
            }
            catch (Exception ex){note.Text=ex.Message;restore.Enabled=false;}
        };
        ReadList();
    }

    // Drive the existing controls in the hidden native smoke test.
    internal void SmokeSelect(bool shouldRestore, ref bool verified)
    {
        list.SelectedIndex=items.Entries.Count==0?-1:0;
        verified=list.SelectedIndex>=0 && selectedText!=null && restore.Enabled==shouldRestore;
        if(verified && shouldRestore)restore.PerformClick();
        else Close();
    }

    private void ReadList()
    {
        items=store.List(key,exclude);
        list.Items.Clear();
        foreach(var item in items.Entries) list.Items.Add(item.Caption(baseDigest));
        PreviewSelected();
    }

    private void PreviewSelected()
    {
        restore.Enabled=false;discard.Enabled=false;
        selectedText=null;content.Clear();
        if(list.SelectedIndex<0)
        {
            note.Text=items.Unreadable>0
                ? "No selected draft. " + items.Unreadable + " incomplete/unreadable files were not loaded."
                : "Select a draft to inspect. No text loads into the editor until you choose Restore.";
            return;
        }
        var sub=items.Entries[list.SelectedIndex];
        discard.Enabled=true;
        try { selectedText=store.Read(key,sub);content.Text=selectedText; }
        catch (Exception ex) { note.Text="Draft not loaded: "+ex.Message; return; }
        if(sub.BaseDigest!=baseDigest)
        {
            note.Text="The saved source or its pinned assets have changed. You can copy the text, but this draft cannot be restored onto the new base.";
            return;
        }
        if(!canRestore)
        {
            note.Text="The editor already has unsaved changes. Save them or leave this project before restoring another draft.";
            return;
        }
        note.Text="Restore loads unvalidated text into the editor only. It does not save, run, change the original or detach references.";
        restore.Enabled=true;
    }

    private void DiscardSelected()
    {
        if(list.SelectedIndex<0)return;
        if(MessageBox.Show(this,"Permanently discard this local recovery draft? The original file and other drafts are not changed.",
            "Discard recovery draft",MessageBoxButtons.YesNo,MessageBoxIcon.Warning,
            MessageBoxDefaultButton.Button2)!=DialogResult.Yes)return;
        try { store.Remove(key,items.Entries[list.SelectedIndex]);ReadList(); }
        catch (IOException ex) { note.Text=ex.Message; }
        catch (UnauthorizedAccessException ex) { note.Text=ex.Message; }
        catch (InvalidDataException ex) { note.Text=ex.Message; }
    }
}
