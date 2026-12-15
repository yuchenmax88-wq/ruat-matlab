using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    // Deliberately small: the exact statement heads accepted by Graph::parse.
    private static readonly string[] GraphCommands={"time","solver","block","wire","event"};
    private const int SyntaxLimit=64*1024;
    private const int SyntaxLines=1024;
    private Color KeywordColor {get{return palette.Keyword;}}
    private Color CommentColor {get{return palette.Comment;}}
    private readonly RichTextBox syntaxView=new RichTextBox();
    private readonly Label syntaxStatus=new Label();
    private readonly Button completeAtCaret=new Button();
    private readonly ContextMenuStrip completionMenu=new ContextMenuStrip();
    private readonly Timer syntaxTimer=new Timer {Interval=170};
    private TabPage syntaxPage;
    private DocumentTab syntaxOrigin;
    private long syntaxRevision;
    private CompletionOffer visibleOffer;
    private bool syntaxEligible;

    private sealed class CompletionOffer
    {
        internal DocumentTab Origin;
        internal long Revision;
        internal int Start,Caret,LineEnd;
        internal string Prefix;
        internal readonly List<string> Choices=new List<string>();
    }

    // Only the Workbench's own Win32 edit control. Record a native Undo
    // operation without changing Text, painting in-place or using clipboard.
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)]
    private static extern IntPtr ReplaceForCompletion(IntPtr hwnd,int message,IntPtr undo,string text);

    private void InstallSourceTools(TabControl results)
    {
        syntaxPage=new TabPage("Syntax preview");
        syntaxView.Dock=DockStyle.Fill;
        syntaxView.ReadOnly=true; syntaxView.WordWrap=false; syntaxView.DetectUrls=false;
        syntaxView.HideSelection=false;
        syntaxView.Font=new Font("Consolas",10F);
        syntaxView.AccessibleName="Read-only graph syntax preview";
        var toolbar=new FlowLayoutPanel { Dock=DockStyle.Top,Height=38,Padding=new Padding(4),WrapContents=false,AutoScroll=true };
        syntaxStatus.AutoSize=true; syntaxStatus.Padding=new Padding(5,6,0,0);
        syntaxStatus.AccessibleName="Syntax preview status";
        ButtonLabel(completeAtCaret,"Complete");
        completeAtCaret.AccessibleName="Suggest graph statement at the source caret (Control J)";
        toolbar.Controls.Add(completeAtCaret);
        toolbar.Controls.Add(syntaxStatus);
        syntaxPage.Controls.Add(syntaxView);
        syntaxPage.Controls.Add(toolbar);
        results.TabPages.Add(syntaxPage);

        completeAtCaret.Click+=(s,e)=>{
            if(!OpenCompletion(Active))syntaxStatus.Text="No suggestion at this source position.";
        };
        completionMenu.Closed+=(s,e)=>{
            if(e.CloseReason!=ToolStripDropDownCloseReason.ItemClicked)visibleOffer=null;
        };
        results.SelectedIndexChanged+=(s,e)=>QueueSyntax(Active);
        syntaxTimer.Tick+=(s,e)=>RenderQueuedSyntax();
        Disposed+=(s,e)=>{syntaxTimer.Dispose();completionMenu.Dispose();};
    }

    private bool HandleSourceToolKey(Keys key)
    {
        if(key==Keys.Escape&&visibleOffer!=null&&completionMenu.Visible){DismissCompletion();return true;}
        if(key==(Keys.Control|Keys.J)&&Active.Path!=null&&source.ContainsFocus)return OpenCompletion(Active);
        return false;
    }

    private void ActiveSourceToolsChanged(DocumentTab doc)
    {
        if(doc!=Active)return;
        DismissCompletion();
        QueueSyntax(doc);
    }

    private void DismissCompletion()
    {
        visibleOffer=null;
        if(completionMenu.Visible)completionMenu.Close();
    }

    // Graph's first logical line ignores blank lines, comments and initial
    // BOM. Reject edits that changed the format rather than guessing a grammar.
    private static int GraphHeaderEnd(string text)
    {
        int p=0;
        while(p<text.Length)
        {
            int e=text.IndexOf('\n',p);
            if(e<0)e=text.Length;
            int comment=text.IndexOf('#',p,e-p);
            string claim=text.Substring(p,(comment<0?e:comment)-p);
            if(p==0)claim=claim.TrimStart('\uFEFF');
            claim=claim.Trim();
            if(claim.Length!=0)return claim=="ruat-graph 1"?e:-1;
            p=e+1;
        }
        return -1;
    }

    private void RefreshSourceToolsControls(DocumentTab doc)
    {
        completeAtCaret.Enabled=syntaxEligible&&resultPages.SelectedTab==syntaxPage&&!busy&&!doc.Editor.ReadOnly;
    }

    private void QueueSyntax(DocumentTab doc)
    {
        syntaxTimer.Stop();
        syntaxOrigin=null;
        if(resultPages.SelectedTab!=syntaxPage)return;
        syntaxView.Clear();
        syntaxEligible=false;
        if(doc.Path==null||!doc.IsGraph)
        {
            syntaxStatus.Text="Read-only coloring and statement completion are available for signal graphs only.";
            completeAtCaret.Enabled=false;
            return;
        }
        if(doc.Editor.TextLength>SyntaxLimit)
        {
            syntaxStatus.Text="Syntax tools are limited to 64 Ki UTF-16 code units.";
            completeAtCaret.Enabled=false;
            return;
        }
        if(GraphHeaderEnd(doc.Editor.Text)<0)
        {
            syntaxStatus.Text="Recognized ruat-graph 1 header required.";
            completeAtCaret.Enabled=false;
            return;
        }
        syntaxEligible=true;
        RefreshSourceToolsControls(doc);
        syntaxStatus.Text="Updating read-only colors...";
        syntaxOrigin=doc; syntaxRevision=doc.Revision;
        syntaxTimer.Start();
    }

    private void RenderQueuedSyntax()
    {
        syntaxTimer.Stop();
        var doc=syntaxOrigin; syntaxOrigin=null;
        if(doc==null||doc!=Active||!OpenRevision(doc,syntaxRevision)||resultPages.SelectedTab!=syntaxPage)return;
        var text=doc.Editor.Text;
        int lines=1;
        foreach(char ch in text)if(ch=='\n')lines++;
        if(lines>SyntaxLines)
        {
            syntaxStatus.Text="Color preview is limited to 1024 lines.";
            return;
        }
        syntaxView.SuspendLayout();
        try
        {
            // RichTextBox can normalize CRLF for its own display. Compute
            // spans against its returned text, never against the editor.
            syntaxView.Text=text;
            string raw=syntaxView.Text;
            if(!palette.HighContrast)
            {
                for(int at=0;at<raw.Length;)
                {
                    int end=raw.IndexOf('\n',at);
                    if(end<0)end=raw.Length;
                    int comment=raw.IndexOf('#',at,end-at);
                    int codeEnd=comment<0?end:comment;
                    int start=at;
                    if(at==0)while(start<codeEnd&&raw[start]=='\uFEFF')start++;
                    while(start<codeEnd&&Char.IsWhiteSpace(raw[start]))start++;
                    int finish=start;
                    while(finish<codeEnd&&!Char.IsWhiteSpace(raw[finish]))finish++;
                    var token=raw.Substring(start,finish-start);
                    if(token=="ruat-graph"||Array.IndexOf(GraphCommands,token)>=0)
                    {
                        syntaxView.Select(start,finish-start);
                        syntaxView.SelectionColor=KeywordColor;
                    }
                    if(comment>=0)
                    {
                        syntaxView.Select(comment,end-comment);
                        syntaxView.SelectionColor=CommentColor;
                    }
                    at=end+1;
                }
            }
            syntaxView.Select(0,0);
            syntaxStatus.Text="Read-only colors, not validation. Edit above; Ctrl+J for suggestions.";
        }
        finally {syntaxView.ResumeLayout();}
    }

    private CompletionOffer FindCompletion(DocumentTab doc)
    {
        if(doc!=Active||doc.Path==null||!doc.IsGraph||busy||doc.Editor.ReadOnly||doc.Editor.ImeComposing||doc.Editor.SelectionLength!=0)return null;
        if(doc.Editor.TextLength>SyntaxLimit)return null;
        string text=doc.Editor.Text;
        int caret=doc.Editor.SelectionStart;
        if(caret<0||caret>text.Length)return null;
        int header=GraphHeaderEnd(text);
        if(header<0||caret<=header)return null;
        int start=caret==0?0:text.LastIndexOf('\n',caret-1)+1;
        int end=text.IndexOf('\n',caret);
        if(end<0)end=text.Length;
        if(end>start&&text[end-1]=='\r')end--;
        if(caret>end)return null;
        while(start<caret&&Char.IsWhiteSpace(text[start]))start++;
        string prefix=text.Substring(start,caret-start);
        if(prefix.Length>6)return null;
        foreach(char ch in prefix)if(ch<'a'||ch>'z')return null;
        // Don't overwrite half of an existing token or complete in comments,
        // arguments, or a leading position before code already on the line.
        if(caret<end)
        {
            if(text[caret]!='#'&&!Char.IsWhiteSpace(text[caret]))return null;
            if(prefix.Length==0)
            {
                int next=caret;
                while(next<end&&Char.IsWhiteSpace(text[next]))next++;
                if(next<end)return null;
            }
        }
        var offer=new CompletionOffer {Origin=doc,Revision=doc.Revision,Start=start,Caret=caret,LineEnd=end,Prefix=prefix};
        foreach(string command in GraphCommands)
            if(command.StartsWith(prefix,StringComparison.Ordinal)&&(command!=prefix||caret==end))
                offer.Choices.Add(command);
        return offer.Choices.Count==0?null:offer;
    }

    private bool OpenCompletion(DocumentTab doc)
    {
        DismissCompletion();
        if(doc.NativeCanvas!=null)return false;
        var offer=FindCompletion(doc);
        if(offer==null)return false;
        while(completionMenu.Items.Count>0)
        {
            var old=completionMenu.Items[0];
            completionMenu.Items.RemoveAt(0);
            old.Dispose();
        }
        foreach(string candidate in offer.Choices)
        {
            string choice=candidate;
            var item=new ToolStripMenuItem(choice);
            item.Click+=(s,e)=>ApplyCompletion(offer,choice);
            completionMenu.Items.Add(item);
        }
        visibleOffer=offer;
        var position=doc.Editor.GetPositionFromCharIndex(offer.Caret);
        position.Y+=doc.Editor.Font.Height+1;
        completionMenu.Show(doc.Editor,position);
        completionMenu.Items[0].Select();
        return true;
    }

    private bool ApplyCompletion(CompletionOffer offer,string choice)
    {
        if(offer==null||offer!=visibleOffer||!offer.Choices.Contains(choice))return false;
        var doc=offer.Origin;
        if(doc!=Active||!OpenRevision(doc,offer.Revision)||doc.Editor.ReadOnly||doc.Editor.ImeComposing||busy||
            doc.Editor.SelectionLength!=0||doc.Editor.SelectionStart!=offer.Caret)return false;
        DismissCompletion();
        doc.Editor.Focus();
        if(doc.Editor.SelectionLength!=0||doc.Editor.SelectionStart!=offer.Caret)return false;
        doc.Editor.Select(offer.Start,offer.Prefix.Length);
        var current=doc.Editor.Text;
        bool addSpace=offer.Caret==offer.LineEnd||current[offer.Caret]=='#';
        ReplaceForCompletion(doc.Editor.Handle,0x00c2,new IntPtr(1),choice+(addSpace?" ":""));
        return true;
    }
}

