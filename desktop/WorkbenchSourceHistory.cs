using System;
using System.Windows.Forms;

// The underlying WinForms TextBox remains the Windows multiline EDIT
// control, including its single native undo operation and IME behavior.
internal sealed class NativeSourceEditor : TextBox
{
    private const int UndoEdit=0x00c7, UndoWindow=0x0304;
    private const int ImeStart=0x010d, ImeEnd=0x010e, ImeComposition=0x010f, KillFocus=0x0008;
    private const int MsgKeyDown=0x0100, NativeChar=0x0102, UnicodeChar=0x0109;
    private const int ReplaceSelection=0x00c2, SetText=0x000c, MsgCut=0x0300, MsgPaste=0x0302, MsgClear=0x0303;
    private long? redoRevision;
    private int redoStart,redoLength;
    private bool nativeStep,requestRedo;
    internal bool ImeComposing {get;private set;}
    internal Func<long> Revision;
    internal event Action HistoryStateChanged;

    private bool Ready {get{return Revision!=null&&IsHandleCreated&&!ReadOnly&&!ImeComposing;}}
    internal bool CanUndoSource {get{return Ready&&!redoRevision.HasValue&&CanUndo;}}
    internal bool CanRedoSource {get{return Ready&&redoRevision==Revision()&&CanUndo;}}

    internal bool HistoryKey(Keys key)
    {
        if(ImeComposing||(key!=(Keys.Control|Keys.Z)&&key!=(Keys.Control|Keys.Y)))return false;
        if(key==(Keys.Control|Keys.Z))UndoSource();
        else RedoSource();
        return true; // Don't let native Ctrl+Z toggle an already-undone step.
    }

    internal void UndoSource()
    {
        if(CanUndoSource)Undo();
    }

    internal void RedoSource()
    {
        if(!CanRedoSource)return;
        requestRedo=true;
        try{Undo();} // Documented double EM_UNDO semantics of Windows EDIT.
        finally{requestRedo=false;}
    }

    internal void ResetHistory()
    {
        redoRevision=null;
        if(IsHandleCreated)ClearUndo();
        ReportHistory();
    }

    private void ReportHistory()
    {
        var callback=HistoryStateChanged;
        if(callback!=null)callback();
    }

    protected override bool ProcessCmdKey(ref Message message,Keys keyData)
    {
        if(HistoryKey(keyData))return true;
        return base.ProcessCmdKey(ref message,keyData);
    }

    protected override void OnHandleDestroyed(EventArgs e)
    {
        // A recreated HWND does not own a former native undo operation.
        redoRevision=null;ImeComposing=false;
        base.OnHandleDestroyed(e);
    }

    protected override void OnTextChanged(EventArgs e)
    {
        if(!nativeStep&&redoRevision.HasValue)
        {
            // Unknown source-edit notifications may reach us without a
            // pre-edit message. Fail closed rather than retain a mixed step.
            redoRevision=null;
            if(IsHandleCreated)ClearUndo();
        }
        base.OnTextChanged(e);
    }

    private bool MayStartNewEdit(ref Message message)
    {
        switch(message.Msg)
        {
            case MsgKeyDown:
                var key=(Keys)message.WParam.ToInt32();
                if(key==Keys.Delete)return SelectionLength>0||SelectionStart<TextLength;
                return key==Keys.Back&&(SelectionLength>0||SelectionStart>0);
            case NativeChar:
            case UnicodeChar:
                int ch=message.WParam.ToInt32();
                if(ch=='\b')return SelectionLength>0||SelectionStart>0;
                return ch=='\n'||ch=='\r'||ch=='\t'||(ch>=' '&&ch!=0x7f&&ch!=0xffff);
            case MsgCut:
            case MsgClear:
                return SelectionLength>0;
            case ImeComposition:
                return (message.LParam.ToInt64()&0x0800)!=0; // GCS_RESULTSTR, not preedit.
            case SetText:
            case ReplaceSelection:
            case MsgPaste:
                return true; // Don't read the clipboard to distinguish empty paste.
            default:return false;
        }
    }

    protected override void WndProc(ref Message message)
    {
        // With EDIT, typing after undo can otherwise coalesce with the old
        // inverse action. Retire that native entry before new input arrives.
        if(redoRevision.HasValue&&!nativeStep&&!ReadOnly&&MayStartNewEdit(ref message))
            ResetHistory();
        if(message.Msg==ImeStart)
        {
            ImeComposing=true;ReportHistory();
        }
        if((message.Msg==UndoEdit||message.Msg==UndoWindow)&&!nativeStep&&!ImeComposing&&Revision!=null)
        {
            if(requestRedo ? !CanRedoSource : !CanUndoSource)
            {
                message.Result=IntPtr.Zero;
                return;
            }
            long before=Revision();
            int oldStart=SelectionStart,oldLength=SelectionLength;
            nativeStep=true;
            try{base.WndProc(ref message);}
            finally{nativeStep=false;}
            if(Revision()!=before)
            {
                if(requestRedo)
                {
                    redoRevision=null;
                    int restored=Math.Min(redoStart,TextLength);
                    Select(restored,Math.Min(redoLength,TextLength-restored));
                }
                else if(CanUndo)
                {
                    redoRevision=Revision();
                    redoStart=oldStart;redoLength=oldLength;
                }
            }
            else if(requestRedo)
            {
                // The native undo entry vanished without a change. Don't
                // leave a retryable or toggle-shaped command in the UI.
                redoRevision=null;
                ClearUndo();
            }
            ReportHistory();
            return;
        }
        base.WndProc(ref message);
        if((message.Msg==ImeEnd||message.Msg==KillFocus)&&ImeComposing)
        {
            ImeComposing=false;ReportHistory();
        }
    }
}

internal sealed partial class Workbench
{
    private readonly Button redoTabButton=new Button();

    private void RefreshSourceHistoryControls()
    {
        var doc=Active;
        bool canEdit=(!busy||allowTabDuringRequest)&&doc.Path!=null&&doc.WorkspacePatch==null;
        undoTabButton.Enabled=canEdit&&doc.Editor.CanUndoSource;
        redoTabButton.Enabled=canEdit&&doc.Editor.CanRedoSource;
    }

    private bool HandleSourceHistoryKey(Keys key)
    {
        var editor=Active.Editor;
        // Queries and matrix cells are independent controls. Don't pull a
        // Ctrl+Z/Y in one of them into the engineering source document.
        if(!editor.Focused&&!documentTabs.Focused&&!undoTabButton.Focused&&!redoTabButton.Focused)return false;
        return editor.HistoryKey(key);
    }
}
