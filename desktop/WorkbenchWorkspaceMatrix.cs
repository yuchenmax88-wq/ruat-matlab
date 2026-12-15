using System;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly TextBox cellReal=new TextBox(),cellImag=new TextBox();
    private readonly Button stageCell=new Button(),undoCell=new Button();
    private readonly Label selectedCell=new Label();
    private static bool HasUnsaved(DocumentTab doc){return doc.Dirty||doc.WorkspacePatch!=null||NativeCanvasUnsaved(doc);}
    private static bool CanStageCell(DocumentTab doc)
    {
        return doc.NativeCanvas==null&&doc.Path!=null&&doc.IsGraph&&!doc.HasReference&&doc.HasAttachedWorkspace&&!HasUnsaved(doc);
    }

    private void InstallWorkspaceMatrixControls(SplitterPanel parent)
    {
        var editor=new FlowLayoutPanel {Dock=DockStyle.Bottom,Height=66,AutoScroll=true,WrapContents=true};
        selectedCell.AutoSize=true; selectedCell.Padding=new Padding(3,5,3,0);
        cellReal.Width=100; cellImag.Width=100; cellReal.MaxLength=48; cellImag.MaxLength=48;
        cellReal.AccessibleName="Selected cell real part"; cellImag.AccessibleName="Selected cell imaginary part";
        ButtonLabel(stageCell,"Stage cell"); ButtonLabel(undoCell,"Undo cell");
        stageCell.AccessibleName="Stage the selected matrix cell as an unsaved change";
        undoCell.AccessibleName="Undo the unsaved matrix cell change";
        editor.Controls.AddRange(new Control[]{selectedCell,new Label{Text="Real",AutoSize=true},cellReal,
            new Label{Text="Imag",AutoSize=true},cellImag,stageCell,undoCell});
        parent.Controls.Add(editor);
        workspaceValues.SelectionMode=DataGridViewSelectionMode.CellSelect;
        workspaceValues.MultiSelect=false;
        workspaceValues.CurrentCellChanged+=(s,e)=>{if(!renderingWorkspace)RefreshMatrixInput(Active);};
        stageCell.Click+=async (s,e)=>{
            var doc=Active; var tile=doc.WorkspaceValue; var cell=workspaceValues.CurrentCell;
            if(!CanStageCell(doc)||tile==null||cell==null)return;
            int row=tile.Row+cell.RowIndex,col=tile.Col+cell.ColumnIndex;
            string real=cellReal.Text.Trim(),imag=cellImag.Text.Trim();
            await Ui(()=>StageMatrixCell(doc,tile,row,col,real,imag),true);
        };
        undoCell.Click+=(s,e)=>UndoMatrixCell(Active);
    }

    private void RefreshMatrixInput(DocumentTab doc)
    {
        var cell=workspaceValues.CurrentCell; var tile=doc.WorkspaceValue;
        if(cell!=null&&tile!=null&&cell.RowIndex>=0&&cell.RowIndex<tile.Rows&&cell.ColumnIndex>=0&&cell.ColumnIndex<tile.Cols)
        {
            int i=cell.RowIndex*tile.Cols+cell.ColumnIndex;
            selectedCell.Text=(doc.WorkspacePatch==null?"":"Draft: ")+tile.Info.Name+" ["+
                (tile.Row+cell.RowIndex)+", "+(tile.Col+cell.ColumnIndex)+"]";
            cellReal.Text=(string)tile.Real[i]; cellImag.Text=tile.Imag==null?"":(string)tile.Imag[i];
        }
        else
        {
            selectedCell.Text=doc.WorkspacePatch==null?"Select a value":"Unsaved cell";
            cellReal.Text=cellImag.Text="";
        }
        RefreshMatrixControls(doc);
    }

    private void RefreshMatrixControls(DocumentTab doc)
    {
        bool ready=!busy&&CanStageCell(doc)&&doc.WorkspaceValue!=null&&workspaceValues.CurrentCell!=null;
        stageCell.Enabled=cellReal.Enabled=ready;
        cellImag.Enabled=ready&&doc.WorkspaceValue.Imag!=null;
        undoCell.Enabled=!busy&&doc.WorkspacePatch!=null;
    }

    private static bool OneToken(string s)
    {
        if(s.Length==0||s.Length>48)return false;
        foreach(char ch in s)if(Char.IsWhiteSpace(ch)||ch=='\0')return false;
        return true;
    }

    private async Task StageMatrixCell(DocumentTab doc,VariableView tile,int row,int col,string real,string imag)
    {
        if(doc!=Active||!CanStageCell(doc))return;
        long revision=doc.Revision;
        if(!OneToken(real)||(tile.Imag!=null&&!OneToken(imag)))
        {
            doc.WorkspaceMessage="Enter one finite decimal in each required part.";
            workspaceInfo.Text=doc.WorkspaceMessage;
            return;
        }
        var patch=String.Format(CultureInfo.InvariantCulture,"cell {0} {1} {2} {3}",tile.Info.Name,row,col,real);
        if(tile.Imag!=null)patch+=" "+imag;
        var query=String.Format(CultureInfo.InvariantCulture,"show {0} {1} {2} {3} {4}",tile.Info.Name,tile.Row,tile.Col,tile.Rows,tile.Cols);
        var answer=await engine.Request(new[]{"session-workspace-stage",patch,query},doc.Snapshot);
        if(!OpenRevision(doc,revision)||!CanStageCell(doc))return;
        var json=JsonView.Parse(answer.Text);
        if(answer.Code!=0)
        {
            object reason;
            doc.WorkspaceMessage="Cell not staged: "+(json.TryGetValue("message",out reason)?(string)reason:"invalid matrix cell");
            if(doc==Active)workspaceInfo.Text=doc.WorkspaceMessage;
            return;
        }
        if(!Object.Equals(json["schema"],1)||!Object.Equals(json["operation"],"workspace-query")||
            !Object.Equals(json["status"],"ok"))throw new InvalidDataException("Use the matching matrix-edit CLI.");
        var edited=VariableView.Decode(JsonView.Map(json["result"]));
        if(edited.Info.Name!=tile.Info.Name||edited.Row!=tile.Row||edited.Col!=tile.Col||
            edited.Rows!=tile.Rows||edited.Cols!=tile.Cols)throw new InvalidDataException("Unexpected edited cell window.");
        doc.Revision++; doc.WorkspacePatch=patch; doc.WorkspaceValue=edited;
        doc.Editor.ResetHistory();
        InvalidateGainProperties(doc);
        InvalidateDraftCheck(doc); ClearDocumentResult(doc); SetTabTitle(doc); ActiveSourceToolsChanged(doc); InvalidateBindings(doc); InvalidateNativeDebug(doc);
        doc.Status="Matrix cell staged in memory. Save As to a new project, or Undo cell.";
        doc.Console="Unsaved matrix change. Original project is unchanged and this edit is not autosaved.";
        doc.WorkspaceMessage=doc.Console;
        if(doc==Active){PresentWorkspace(doc);state.Text=doc.Status;output.Text=doc.Console;}
    }

    private void UndoMatrixCell(DocumentTab doc)
    {
        if(doc.WorkspacePatch==null)return;
        doc.WorkspacePatch=null; doc.Revision++;
        InvalidateGainProperties(doc);
        InvalidateDraftCheck(doc); InvalidateWorkspace(doc); ClearDocumentResult(doc); SetTabTitle(doc); ActiveSourceToolsChanged(doc); InvalidateBindings(doc); InvalidateNativeDebug(doc);
        doc.Status="Unsaved matrix cell discarded. Original project unchanged."; doc.Console=doc.Status;
        if(doc==Active){state.Text=doc.Status;output.Text=doc.Console;RefreshControls();}
    }
}

