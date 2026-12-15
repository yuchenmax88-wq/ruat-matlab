using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class DraftCheck
    {
        internal readonly long Revision;
        internal readonly string Message, Code;
        internal readonly int? Line, Column;
        internal readonly bool Accepted;

        internal DraftCheck(long revision, bool accepted, string code, string message, int? line, int? column)
        {
            Revision=revision; Accepted=accepted; Code=code; Message=message; Line=line; Column=column;
        }

        private static int? Position(IDictionary<string,object> diagnostic,string name)
        {
            object value=diagnostic[name];
            if(value==null)return null;
            if(!(value is int)||(int)value<1)throw new InvalidDataException("Invalid draft position.");
            return (int)value;
        }

        internal static DraftCheck Decode(DriverResult result,long revision)
        {
            var reply=JsonView.Parse(result.Text);
            object id;
            if(!reply.TryGetValue("operation",out id)||!Object.Equals(id,"draft-check")||
                !Object.Equals(reply["schema"],1))
                throw new InvalidDataException("The Rust companion did not return a draft-check response. Keep matching app and engine builds together.");
            var status=(string)reply["status"];
            var detail=reply["diagnostic"];
            if(result.Code==0&&status=="ok"&&detail==null)
                return new DraftCheck(revision,true,null,null,null,null);
            if(result.Code!=2||status!="invalid")
                throw new InvalidDataException("Invalid draft-check status.");
            var issue=JsonView.Map(detail);
            int? line=Position(issue,"line"),column=Position(issue,"column");
            if(column.HasValue&&!line.HasValue)throw new InvalidDataException("A draft column requires its source line.");
            return new DraftCheck(revision,false,(string)issue["code"],(string)issue["message"],line,column);
        }
    }

    private readonly Button checkDraftButton=new Button(),jumpToDraftButton=new Button();
    private readonly TextBox draftCheckText=new TextBox();
    private readonly Label draftCheckLocation=new Label();
    private TabControl resultPages;
    private TabPage draftCheckPage;

    private void InstallDraftCheck(FlowLayoutPanel buttons,TabControl results)
    {
        resultPages=results;
        draftCheckPage=new TabPage("Draft check");
        var row=new FlowLayoutPanel { Dock=DockStyle.Top,Height=40,WrapContents=false,AutoScroll=true,Padding=new Padding(4) };
        ButtonLabel(checkDraftButton,"Check Draft");
        checkDraftButton.AccessibleName="Check draft source (F7)";
        checkDraftButton.Click+=async (s,e)=>await Ui(CheckActiveDraft,true);
        buttons.Controls.Add(checkDraftButton);
        ButtonLabel(jumpToDraftButton,"Go to source");
        jumpToDraftButton.AccessibleName="Go to draft error position (F8)";
        jumpToDraftButton.Click+=(s,e)=>JumpToDraftIssue();
        draftCheckLocation.AutoSize=true;
        draftCheckLocation.Padding=new Padding(4,7,0,0);
        draftCheckLocation.AccessibleName="Draft error position";
        row.Controls.Add(jumpToDraftButton);
        row.Controls.Add(draftCheckLocation);
        ConfigureText(draftCheckText,true);
        draftCheckText.WordWrap=true;
        draftCheckText.AccessibleName="Draft check details";
        draftCheckPage.Controls.Add(draftCheckText);
        draftCheckPage.Controls.Add(row);
        resultPages.TabPages.Add(draftCheckPage);
        PresentDraftCheck(Active);
    }

    private bool HandleDraftCheckKey(Keys key)
    {
        if(key==Keys.F7&&checkDraftButton.Enabled){checkDraftButton.PerformClick();return true;}
        if(key==Keys.F8&&jumpToDraftButton.Enabled){JumpToDraftIssue();return true;}
        return false;
    }

    private void InvalidateDraftCheck(DocumentTab doc)
    {
        doc.SourceCheck=null;
        doc.CheckPendingAt=null;
        if(doc==Active)PresentDraftCheck(doc);
    }

    private bool OpenRevision(DocumentTab doc,long revision)
    {
        return documents.Contains(doc)&&doc.Revision==revision;
    }

    private async Task CheckActiveDraft()
    {
        var doc=Active;
        if(doc.Path==null||doc.IsScript)return;
        long revision=doc.Revision;
        string text=doc.Editor.Text;
        doc.SourceCheck=null;
        doc.CheckPendingAt=revision;
        RevealResultDock();
        resultPages.SelectedTab=draftCheckPage;
        PresentDraftCheck(doc);
        try
        {
            int len=engine.Utf8.GetByteCount(text);
            if(len>Engine.MaxSource)throw new InvalidDataException("Draft exceeds the 8 MiB source limit.");
            var request=doc.SnapshotBytes.ToString(CultureInfo.InvariantCulture)+"\n"+doc.Snapshot+text;
            var result=await engine.Request(new[]{"session-check"},request);
            if(OpenRevision(doc,revision))doc.SourceCheck=DraftCheck.Decode(result,revision);
        }
        catch(Exception ex)
        {
            if(OpenRevision(doc,revision))doc.SourceCheck=new DraftCheck(revision,false,null,
                "Check could not complete: "+ex.GetBaseException().Message,null,null);
        }
        finally
        {
            if(OpenRevision(doc,revision))
            {
                doc.CheckPendingAt=null;
                if(doc==Active)PresentDraftCheck(doc);
            }
        }
    }

    private static DraftCheck CurrentDraftCheck(DocumentTab doc)
    {
        var check=doc.SourceCheck;
        return check!=null&&check.Revision==doc.Revision ? check : null;
    }

    private void PresentDraftCheck(DocumentTab doc)
    {
        var check=CurrentDraftCheck(doc);
        jumpToDraftButton.Enabled=false;
        draftCheckLocation.Text="";
        if(doc.CheckPendingAt==doc.Revision)
            draftCheckText.Text="Checking this draft with the offline Rust compiler...";
        else if(check==null)
            draftCheckText.Text=doc.Path==null?"Open a model first.":"No check for this source revision. Use Check Draft (F7).";
        else if(check.Accepted)
            draftCheckText.Text="Draft source accepted. Nothing was saved or simulated. Save As still applies all project and reference rules.";
        else
        {
            draftCheckText.Text=(check.Code==null?"":check.Code+"\r\n")+check.Message;
            int index;
            if(check.Line.HasValue&&TrySourceCaret(doc.Editor.Text,check.Line.Value,check.Column,out index))
            {
                draftCheckLocation.Text="Line "+check.Line.Value.ToString(CultureInfo.InvariantCulture)+
                    (check.Column.HasValue?", column "+check.Column.Value.ToString(CultureInfo.InvariantCulture):" (column unavailable)");
                jumpToDraftButton.Enabled=true;
            }
            else
                draftCheckLocation.Text="No exact source position";
        }
    }

    // Rust reports physical LF/CRLF lines and Unicode scalar columns. The
    // Windows edit control accepts UTF-16 code-unit indices; tabs occupy one
    // scalar, not their visual width. Don't clamp unverified coordinates.
    private static bool TrySourceCaret(string text,int line,int? column,out int index)
    {
        index=0;
        if(line<1||column<1)return false;
        for(int i=1;i<line;i++)
        {
            int newline=text.IndexOf('\n',index);
            if(newline<0||newline+1>=text.Length)return false;
            index=newline+1;
        }
        int end=text.IndexOf('\n',index);
        if(end<0)end=text.Length;
        if(end>index&&text[end-1]=='\r')end--;
        if(!column.HasValue)return index<text.Length;
        for(int scalar=1;scalar<column.Value;scalar++)
        {
            if(index>=end)return false;
            index+=Char.IsSurrogatePair(text,index)?2:1;
        }
        return index<end;
    }

    private void JumpToDraftIssue()
    {
        var doc=Active;
        var check=CurrentDraftCheck(doc);
        int index;
        if(check==null||!check.Line.HasValue||!TrySourceCaret(doc.Editor.Text,check.Line.Value,check.Column,out index))return;
        doc.Editor.Focus();
        doc.Editor.Select(index,0);
        doc.Editor.ScrollToCaret();
    }
}

