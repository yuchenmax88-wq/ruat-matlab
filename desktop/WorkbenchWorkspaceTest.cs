using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private async Task WaitForWorkspaceUi()
    {
        for(int i=0;i<100&&busy;i++)await Task.Delay(100);
        if(busy)throw new TimeoutException("Native workspace inspection did not finish.");
    }

    private void SubmitWorkspaceForTest(string command)
    {
        workspaceCommand.Text=command;
        workspaceSubmit.PerformClick();
    }

    private void SubmitScalarWorkspaceForTest(string expression)
    {
        workspaceExpression.Text=expression;
        workspaceEvaluate.PerformClick();
    }

    private async Task CheckWorkspaceScalarPreview(DocumentTab a,DocumentTab b,Action<bool,string> test)
    {
        string frozen=a.Snapshot;
        long revision=a.Revision;
        var matrix=a.WorkspaceValue;
        var engineState=a.RunReport;
        var runState=a.View;
        test(resultPages.SelectedTab==workspacePage&&workspacePreviewEntry.Visible&&workspacePreviewEntry.Enabled,
            "The normal F6 workspace has a visible entry for a separate scalar page.");
        workspacePreviewEntry.PerformClick();
        test(resultPages.SelectedTab==workspaceScalarPage&&workspacePreviewBack.Visible,
            "The real entry opens the scalar page without changing or resizing the matrix controls.");
        test(workspaceEvaluate.Enabled&&workspaceScalarResult.ReadOnly&&matrix.Cell(0,0)=="1"&&
            !a.WorkspaceVariables.Any(v=>v.Name=="ans"||v.Name=="Injected"),
            "A clean attached workspace exposes the separate read-only preview without executing history.");
        workspaceExpression.Text="2*M(1,1)";
        HistoryTestMessage(workspaceExpression.Handle,0x0100,new IntPtr((int)Keys.Enter),new IntPtr(1));
        test(!busy&&pendingScalarWorkspace==null&&workspaceScalarResult.Text=="","Typing and Enter do not evaluate the new expression field.");
        workspaceEvaluate.PerformClick();
        await WaitForWorkspaceUi();
        var preview=ScalarWorkspace(a);
        test(preview.Value=="2"&&preview.Bits=="4000000000000000"&&workspaceScalarResult.Text.Contains("2*M(1,1) = 2")&&
            workspaceScalarNote.Text.Contains("Unit not stored"),
            "The explicit button evaluates 2*M(1,1) and displays a scalar without guessing units.");
        test(a.Revision==revision&&Object.ReferenceEquals(a.Snapshot,frozen)&&a.WorkspaceValue==matrix&&
            a.WorkspacePatch==null&&!a.Dirty&&a.RunReport==engineState&&a.View==runState&&
            (string)workspaceValues.Rows[0].Cells[0].Value=="1"&&workspaceCommand.Text=="show M",
            "A scalar is never the editable matrix cell, ans, run result, or modified snapshot.");
        SubmitScalarWorkspaceForTest("M(0,1)");
        await WaitForWorkspaceUi();
        test(workspaceScalarNote.Text.StartsWith("Preview not completed:",StringComparison.Ordinal)&&preview.Value=="2"&&
            workspaceScalarResult.Text.Contains("2*M(1,1) = 2")&&a.WorkspaceValue==matrix,
            "Engine rejection exposes a reason without clearing the valid saved matrix or last verified preview.");
        SubmitScalarWorkspaceForTest("ans=42");
        test(!busy&&workspaceScalarNote.Text.Contains("ASCII")&&preview.Value=="2"&&a.WorkspacePatch==null&&
            !IsWorkspaceScalarInput(new string('1',129))&&!IsWorkspaceScalarInput("1% tail")&&
            !IsWorkspaceScalarInput("1;2")&&!IsWorkspaceScalarInput("1\n2")&&!IsWorkspaceScalarInput("测温"),
            "Invalid or oversized input cannot reach a script or write path.");

        var key=new Message();
        SubmitScalarWorkspaceForTest("3*M(1,1)");
        var canceled=pendingScalarWorkspace;
        test(canceled!=null&&busy&&workspacePreviewCancel.Enabled&&!workspaceCancel.Enabled&&ProcessCmdKey(ref key,Keys.Escape),
            "Escape / Cancel targets the live scalar operation.");
        await WaitForWorkspaceUi();
        test(pendingScalarWorkspace==null&&preview.Value=="2"&&workspaceScalarNote.Text.Contains("canceled")&&
            a.WorkspaceValue==matrix,"Canceled scalar operation never replaces the previous result or matrix.");

        SubmitScalarWorkspaceForTest("4*M(1,1)");
        test(pendingScalarWorkspace!=null,"Scalar operation is in flight before switching tabs.");
        documentTabs.SelectedTab=b.Page;
        test(workspaceScalarResult.Text==""&&workspaceExpression.Text==""&&!workspacePreviewCancel.Enabled&&!workspaceCancel.Enabled,
            "A different tab cannot see A's expression, result, or cancel target.");
        documentTabs.SelectedTab=a.Page;
        await WaitForWorkspaceUi();
        test(preview.Value=="2"&&workspaceScalarNote.Text.Contains("switching documents")&&a.WorkspaceValue==matrix&&
            ScalarWorkspace(b).Value==null&&workspaceExpression.Text=="4*M(1,1)",
            "Switch away and back discards a late result even though the original revision is current.");

        SubmitScalarWorkspaceForTest("5*M(1,1)");
        test(pendingScalarWorkspace!=null,"An actual reply is pending before leaving the Workspace pane.");
        workspacePreviewBack.PerformClick();
        test(resultPages.SelectedTab==workspacePage,"Back leaves the scalar page even during an active preview.");
        resultPages.SelectedTab=workspaceScalarPage;
        await WaitForWorkspaceUi();
        test(preview.Value=="2"&&workspaceScalarNote.Text.Contains("leaving the scalar page")&&a.WorkspaceValue==matrix,
            "Changing result panes discards only the scalar request.");
        SubmitScalarWorkspaceForTest("6*M(1,1)");
        test(pendingScalarWorkspace!=null,"A real scalar reply is in flight before source edit and undo.");
        ReplaceForTabTest(a,"gain V 3","gain V 4");
        test(!workspaceEvaluate.Enabled&&workspaceScalarResult.Text=="","Dirty draft hides every earlier scalar preview.");
        undoTabButton.PerformClick();
        await WaitForWorkspaceUi();
        test(a.Revision>revision&&!a.Dirty&&ScalarWorkspace(a).Value==null&&workspaceScalarResult.Text=="",
            "Restoring identical source bytes cannot resurrect old scalar values or an in-flight reply.");
        SubmitScalarWorkspaceForTest("Tiny(1,1)");
        await WaitForWorkspaceUi();
        test(preview.Bits=="8000000000000000"&&preview.Value=="-0"&&workspaceScalarResult.Text.EndsWith(" = -0",StringComparison.Ordinal),
            "The actual preview preserves negative zero as Rust emitted it.");
        SubmitScalarWorkspaceForTest("Tiny(1,2)");
        await WaitForWorkspaceUi();
        test(preview.Bits=="0000000000000001"&&preview.Value=="5e-324"&&workspaceScalarResult.Text.EndsWith(" = 5e-324",StringComparison.Ordinal),
            "The actual preview preserves the smallest subnormal without a CLR decimal parse.");
        test(ProcessCmdKey(ref key,Keys.F6)&&resultPages.SelectedTab==workspacePage,
            "F6 returns from preview to the original vars/show workspace.");
        workspaceList.PerformClick();
        await WaitForWorkspaceUi();
        test(a.WorkspaceVariables.All(v=>v.Name!="ans"&&v.Name!="Injected")&&!a.Dirty&&a.Snapshot==frozen,
            "Re-reading saved variables proves neither history nor a new ans was written.");
    }

    // Isolation-only diagnostic. Observe the unmodified legacy condition
    // before changing focus/selection. No production behavior is adjusted.
    private string DescribeWorkspaceMatrixGate(string checkpoint,DocumentTab expected)
    {
        var box=workspaceValues;
        var cell=box.CurrentCell;
        var tile=expected.WorkspaceValue;
        string pane=resultPages.SelectedTab==null?"":resultPages.SelectedTab.Text;
        return new JavaScriptSerializer().Serialize(new {
            checkpoint,expected_is_active=expected==Active,workspace_pane=resultPages.SelectedTab==workspacePage,pane,
            command=workspaceCommand.Text,dirty=expected.Dirty,staged=expected.WorkspacePatch!=null,busy,
            can_stage_source=CanStageCell(expected),stage_enabled=stageCell.Enabled,imaginary_enabled=cellImag.Enabled,
            legacy_condition=!cellImag.Enabled&&stageCell.Enabled,grid_visible=box.Visible,grid_enabled=box.Enabled,
            grid_height=box.ClientSize.Height,display_height=box.DisplayRectangle.Height,pane_height=workspacePage.ClientSize.Height,
            grid_focused=box.ContainsFocus,grid_rows=box.Rows.Count,grid_columns=box.Columns.Count,
            status_left=workspaceInfo.Parent==workspaceVars.Parent,status_visible=workspaceInfo.Visible,status_height=workspaceInfo.ClientSize.Height,
            cell_row=cell==null?-1:cell.RowIndex,cell_column=cell==null?-1:cell.ColumnIndex,
            cell_value=cell==null?null:Convert.ToString(cell.Value),
            selected=box.SelectedCells.Cast<DataGridViewCell>().Select(c=>new[]{c.RowIndex,c.ColumnIndex}).ToArray(),
            dtype=tile==null?null:tile.Info.Dtype,shape=tile==null?null:tile.Info.Shape,variable=tile==null?null:tile.Info.Name,
            real=tile==null?null:tile.Real.Cast<object>().ToArray(),imag=tile==null||tile.Imag==null?null:tile.Imag.Cast<object>().ToArray(),
            input_real=cellReal.Text,input_imag=cellImag.Text
        });
    }

    private static bool WorkspaceCaptionFits(Control control)
    {
        var size=TextRenderer.MeasureText(control.Text,control.Font);
        return control.Visible&&size.Width<=control.ClientSize.Width-control.Padding.Horizontal&&
            size.Height<=control.ClientSize.Height-control.Padding.Vertical;
    }

    private static IntPtr WorkspaceCellPointer(Point point)
    {return new IntPtr((point.X&0xffff)|((point.Y&0xffff)<<16));}

    private void ClickVisibleWorkspaceCell(int row,int col,Action<bool,string> test)
    {
        var grid=workspaceValues;
        var full=grid.GetCellDisplayRectangle(col,row,false);
        var shown=Rectangle.Intersect(grid.GetCellDisplayRectangle(col,row,true),
            new Rectangle(0,grid.ColumnHeadersHeight,grid.ClientSize.Width,Math.Max(0,grid.ClientSize.Height-grid.ColumnHeadersHeight)));
        test(grid.Visible&&shown.Width>=12&&shown.Height==full.Height&&shown.Height>=16,
            "A whole actual data cell is visible and can be selected by mouse; container height alone is not enough.");
        var center=new Point(shown.Left+shown.Width/2,shown.Top+shown.Height/2);
        var hit=grid.HitTest(center.X,center.Y);
        test(hit.Type==DataGridViewHitTestType.Cell&&hit.RowIndex==row&&hit.ColumnIndex==col,
            "The visible center belongs to the intended original physical grid cell.");
        HistoryTestMessage(grid.Handle,0x0201,new IntPtr(1),WorkspaceCellPointer(center));
        HistoryTestMessage(grid.Handle,0x0202,IntPtr.Zero,WorkspaceCellPointer(center));
        test(grid.CurrentCell==grid.Rows[row].Cells[col]&&grid.SelectedCells.Count==1&&
            grid.SelectedCells[0]==grid.CurrentCell&&stageCell.Enabled&&!cellImag.Enabled,
            "An actual mouse selection enables staging of that real cell without a complex field.");
    }

    internal void SelfTestWorkspace(string first,string second,string none,string evidence)
    {
        ShowInTaskbar=false; Opacity=0;
        Shown+=async (sender,args)=>
        {
            int code=2,checks=0,scalarChecks=0;
            bool scalarCompleted=false;
            var matrixDiagnostics=new List<string>();
            string problem=null;
            Action<bool,string> test=(condition,why)=>{
                if(!condition)throw new InvalidDataException(why);
                checks++;
            };
            try
            {
                var originalA=File.ReadAllBytes(first);
                var originalB=File.ReadAllBytes(second);
                await OpenProject(first,null,false);
                var a=Active;
                await OpenProject(second,null,false);
                var b=Active;
                var originalBWave=await RunProject(null);
                test(GraphValue(originalBWave)==10.0&&b.RunReport==originalBWave,"B computes an independent preview.");
                documentTabs.SelectedTab=a.Page;
                var key=new Message();
                test(ProcessCmdKey(ref key,Keys.F6)&&resultPages.SelectedTab==workspacePage&&workspaceList.Enabled,
                    "F6 opens the real workspace panel.");
                workspaceList.PerformClick();
                await WaitForWorkspaceUi();
                test(workspaceVars.Items.Count==3&&a.WorkspaceVariables.Find(v=>v.Name=="Z").Dtype=="complex128"&&
                    a.WorkspaceVariables.Find(v=>v.Name=="Z").Shape=="2 x 3"&&
                    a.WorkspaceVariables.Find(v=>v.Name=="Z").Unit==null&&
                    workspaceVars.Items.Cast<ListViewItem>().Any(v=>v.Text=="Z"&&v.SubItems[3].Text=="\u2014")&&
                    a.WorkspaceVariables.All(v=>v.Name!="Injected"),
                    "The real saved complex type/shape/unknown unit reaches native list without executing history.");
                SubmitWorkspaceForTest("show Z 1 2 2 2");
                await WaitForWorkspaceUi();
                test(workspaceValues.Rows.Count==2&&workspaceValues.Columns.Count==2&&
                    workspaceValues.Columns[0].HeaderText=="Col 2"&&(string)workspaceValues.Rows[1].HeaderCell.Value=="2"&&
                    (string)workspaceValues.Rows[1].Cells[1].Value=="6 - 6i",
                    "An exact offset submatrix with distinct imaginary values appears in the real native grid.");
                SubmitWorkspaceForTest("show Tiny");
                await WaitForWorkspaceUi();
                test((string)workspaceValues.Rows[0].Cells[0].Value=="-0"&&
                    (string)workspaceValues.Rows[0].Cells[1].Value=="5e-324","The native grid preserves -0 and the smallest subnormal.");
                SubmitWorkspaceForTest("show M");
                await WaitForWorkspaceUi();
                test(workspaceValues.Rows.Count==8&&workspaceValues.Columns.Count==8&&
                    (string)workspaceValues.Rows[7].Cells[7].Value=="78","Default matrix window is bounded to 8 x 8, correct layout.");
                await CheckWorkspaceScalarPreview(a,b,(ok,description)=>{test(ok,description);scalarChecks++;});
                scalarCompleted=true;
                foreach(string command in new[]{"show M 1 1 9 1","show M 10 10 2 1","Z=42"})
                {
                    SubmitWorkspaceForTest(command);
                    await WaitForWorkspaceUi();
                    test(workspaceInfo.Text.StartsWith("Workspace query not completed:",StringComparison.Ordinal)&&
                        workspaceValues.Rows.Count==0&&a.WorkspaceValue==null&&workspaceVars.Items.Count==3,
                        "Rejection must clear the previous result and retain the correct metadata: "+command);
                }

                SubmitWorkspaceForTest("show M");
                test(busy&&workspaceCancel.Enabled,"An actual asynchronous inspection can be canceled.");
                test(ProcessCmdKey(ref key,Keys.Escape),"Esc cancels the inspection from the workspace panel.");
                await WaitForWorkspaceUi();
                test(a.WorkspaceValue==null&&workspaceValues.Rows.Count==0&&workspaceInfo.Text.Contains("canceled"),
                    "Cancel never applies a late workspace result.");

                documentTabs.SelectedTab=b.Page;
                workspaceList.PerformClick();
                await WaitForWorkspaceUi();
                SubmitWorkspaceForTest("show Z");
                await WaitForWorkspaceUi();
                var bView=b.WorkspaceValue;
                test(bView!=null&&bView.Info.Dtype=="float64"&&(string)workspaceValues.Rows[0].Cells[0].Value=="17"&&
                    b.RunReport==originalBWave&&preview==b.View,"B uses its own real Z and keeps its existing waveform.");
                documentTabs.SelectedTab=a.Page;
                SubmitWorkspaceForTest("show M 10 10 1 1");
                documentTabs.SelectedTab=b.Page;
                test(b.WorkspaceValue==bView&&workspaceCommand.Text=="show Z"&&!workspaceCancel.Enabled,
                    "Switching during A's query retains B's own result and prompt.");
                await WaitForWorkspaceUi();
                test(a.WorkspaceValue.Cell(0,0)=="100"&&b.WorkspaceValue==bView&&
                    (string)workspaceValues.Rows[0].Cells[0].Value=="17"&&Active==b,
                    "Late A response is scoped to A; it never repaints B.");
                documentTabs.SelectedTab=a.Page;
                test((string)workspaceValues.Rows[0].Cells[0].Value=="100","Returning to A restores its committed value window.");

                SubmitWorkspaceForTest("show M 10 10 1 1");
                long oldRevision=a.Revision;
                ReplaceForTabTest(a,"gain V 3","gain V 4");
                test(a.Dirty&&!workspaceSubmit.Enabled&&workspaceValues.Rows.Count==0&&workspaceVars.Items.Count==0,
                    "Dirty draft cancels its source revision and hides frozen workspace values.");
                undoTabButton.PerformClick();
                await WaitForWorkspaceUi();
                test(a.Revision>oldRevision&&!a.Dirty&&a.WorkspaceValue==null&&a.WorkspaceVariables==null&&
                    workspaceValues.Rows.Count==0&&workspaceVars.Items.Count==0,
                    "Edit-then-undo cannot resurrect stale query results even if source bytes are restored.");

                workspaceList.PerformClick();
                await WaitForWorkspaceUi();
                ReplaceForTabTest(a,"gain V 3","gain V 4");
                string newFile=Path.Combine(Path.GetDirectoryName(evidence),"new-model.ruaw");
                var aId=a.Id;
                await SaveProject(newFile,false);
                test(Active==a&&a.Id==aId&&!a.Dirty&&workspaceVars.Items.Count==0&&File.Exists(newFile),
                    "Save As rebinds the same tab without retaining old query replies.");
                SubmitWorkspaceForTest("show Z");
                await WaitForWorkspaceUi();
                test(a.WorkspaceValue.Info.Dtype=="complex128"&&a.WorkspaceValue.Cell(1,2)=="6 - 6i"&&
                    GraphValue(await RunProject(null))==8.0,"Saved new project preserves its actual workspace while edited model recomputes.");
                SubmitWorkspaceForTest("show M");
                test(TryCloseTab(a,d=>Departure.Cancel)&&Active==b,"A clean tab can close during workspace query.");
                await WaitForWorkspaceUi();
                test(a.WorkspaceValue==null&&b.WorkspaceValue==bView&&(string)workspaceValues.Rows[0].Cells[0].Value=="17",
                    "A closed tab's query result never appears anywhere.");

                await OpenProject(first,null,false);
                var matrix=Active;
                SubmitWorkspaceForTest("show Z");
                await WaitForWorkspaceUi();
                workspaceValues.CurrentCell=workspaceValues.Rows[1].Cells[1];
                test(stageCell.Enabled&&cellImag.Enabled&&cellReal.Text=="5"&&cellImag.Text=="-5",
                    "Selected complex matrix coordinate supplies both source values.");
                cellReal.Text="NaN"; cellImag.Text="2"; stageCell.PerformClick();
                await WaitForWorkspaceUi();
                test(matrix.WorkspacePatch==null&&workspaceInfo.Text.Contains("finite")&&matrix.WorkspaceValue.Cell(1,1)=="5 - 5i",
                    "Invalid decimal cannot stage or replace the last valid value.");
                long staleMatrixRevision=matrix.Revision;
                cellReal.Text="99"; cellImag.Text="0"; stageCell.PerformClick();
                ReplaceForTabTest(matrix,"gain V 3","gain V 4");
                undoTabButton.PerformClick();
                await WaitForWorkspaceUi();
                test(matrix.Revision>staleMatrixRevision&&!matrix.Dirty&&matrix.WorkspacePatch==null&&matrix.WorkspaceValue==null,
                    "An edit and undo of source invalidates the outstanding matrix stage, even after restoring identical text.");
                SubmitWorkspaceForTest("show Z");
                await WaitForWorkspaceUi();
                workspaceValues.CurrentCell=workspaceValues.Rows[1].Cells[1];
                long matrixRevision=matrix.Revision;
                cellReal.Text="12.5"; cellImag.Text="-0.125"; stageCell.PerformClick();
                documentTabs.SelectedTab=b.Page;
                await WaitForWorkspaceUi();
                test(matrix.Revision>matrixRevision&&matrix.WorkspacePatch!=null&&matrix.WorkspaceValue.Cell(1,1)=="12.5 - 0.125i"&&
                    Active==b&&b.WorkspacePatch==null&&b.WorkspaceValue==bView,
                    "Background stage applies to its origin only.");
                documentTabs.SelectedTab=matrix.Page;
                test(!run.Enabled&&undoCell.Enabled&&matrix.Editor.ReadOnly&&!workspaceEvaluate.Enabled&&workspaceScalarResult.Text==""&&
                    matrix.Page.Text.EndsWith(" *",StringComparison.Ordinal),
                    "Matrix dirty state fences source/run and exposes undo and save.");
                SubmitWorkspaceForTest("show Z 2 2 1 1");
                await WaitForWorkspaceUi();
                test(matrix.WorkspaceValue.Cell(0,0)=="12.5 - 0.125i"&&workspaceInfo.Text.Contains("Unsaved")&&
                    !TryCloseTab(matrix,d=>Departure.Cancel),"Read-only inspection sees the staged overlay; Cancel retains it.");
                var occupied=Path.Combine(Path.GetDirectoryName(evidence),"matrix-occupied.ruaw");
                File.WriteAllText(occupied,"keep");
                bool rejected=false;
                try {await SaveProject(occupied,false);} catch(InvalidDataException){rejected=true;}
                test(rejected&&File.ReadAllText(occupied)=="keep"&&matrix.WorkspacePatch!=null,"Save As cannot clobber an existing destination or discard a staged edit.");
                var matrixFile=Path.Combine(Path.GetDirectoryName(evidence),"matrix-copy.ruaw");
                await SaveProject(matrixFile,false);
                test(matrix.WorkspacePatch==null&&!matrix.Dirty&&!matrix.Editor.ReadOnly,"Save As reopens the same tab as a clean project.");
                SubmitWorkspaceForTest("show Z");
                await WaitForWorkspaceUi();
                test(matrix.WorkspaceValue.Cell(1,1)=="12.5 - 0.125i"&&matrix.WorkspaceValue.Cell(1,2)=="6 - 6i"&&
                    matrix.WorkspaceValue.Cell(0,0)=="1 - 1i"&&GraphValue(await RunProject(null))==6.0,
                    "Reopened complex edit preserved adjacent cells and original graph output.");
                matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("after RunProject, before show Tiny",matrix));
                SubmitWorkspaceForTest("show Tiny");
                await WaitForWorkspaceUi();
                matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("original assertion, before explicit selection",matrix));
                var realTile=matrix.WorkspaceValue;
                test(matrix==Active&&resultPages.SelectedTab==workspacePage&&!busy&&workspaceValues.Visible&&
                    workspaceValues.ClientSize.Height>0&&workspaceValues.Rows.Count==1&&workspaceValues.Columns.Count==2&&
                    realTile!=null&&realTile.Info.Name=="Tiny"&&realTile.Info.Dtype=="float64"&&realTile.Info.Shape=="1 x 2"&&
                    realTile.Imag==null&&realTile.Cell(0,0)=="-0"&&realTile.Cell(0,1)=="5e-324"&&CanStageCell(matrix),
                    "The actual selected project and visible grid loaded the saved real Tiny matrix before selecting a cell.");
                test(!cellImag.Enabled&&stageCell.Enabled,"Real cell does not accept a new imaginary part.");
                test(workspaceInfo.Parent==workspacePage&&workspaceInfo.Visible&&workspaceInfo.ReadOnly&&
                    workspaceInfo.ScrollBars==ScrollBars.Vertical,"The normal window retains the original full-width copyable status.");
                ClickVisibleWorkspaceCell(0,1,test);
                matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("default size mouse-selected original target",matrix));
                cellReal.Text="1e-999"; stageCell.PerformClick();
                await WaitForWorkspaceUi();
                test(matrix.WorkspacePatch==null&&workspaceInfo.Text.Contains("underflows"),"A nonzero draft cannot silently become zero.");
                cellReal.Text="-2.5"; stageCell.PerformClick();
                await WaitForWorkspaceUi();
                test(matrix.WorkspacePatch!=null&&matrix.WorkspaceValue.Cell(0,1)=="-2.5","Real edit stages at authoritative coordinate.");
                undoCell.PerformClick();
                SubmitWorkspaceForTest("show Tiny");
                await WaitForWorkspaceUi();
                test(matrix.WorkspacePatch==null&&matrix.WorkspaceValue.Cell(0,1)=="5e-324"&&run.Enabled,
                    "Undo restores exact persisted value and the clean run guard.");
                var previousBounds=Bounds;
                var previousAppearance=appearance;
                try
                {
                    Size=MinimumSize;
                    ApplyLayoutPreference();
                    matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("minimum size before preview navigation",matrix));
                    string gridStatus=workspaceInfo.Text;
                    test(workspaceInfo.Parent==workspaceVars.Parent&&workspaceInfo.Visible&&workspaceInfo.ReadOnly&&
                        workspaceInfo.ScrollBars==ScrollBars.Vertical&&workspaceInfo.ClientSize.Height>=36&&gridStatus.Contains("Tiny"),
                        "Compact layout preserves the same scrollable matrix status in the left sidebar.");
                    workspaceInfo.Select(0,workspaceInfo.TextLength);
                    test(workspaceInfo.SelectedText==gridStatus,"Compact status is still native selectable text.");
                    test(WorkspaceCaptionFits(workspacePreviewEntry)&&workspacePreviewEntry.Enabled,
                        "The English preview entry fits at minimum size without consuming grid height.");
                    workspacePreviewEntry.PerformClick();
                    test(resultPages.SelectedTab==workspaceScalarPage&&workspaceExpression.Visible&&workspaceEvaluate.Visible,
                        "The dedicated preview page remains usable at the minimum size.");
                    workspacePreviewBack.PerformClick();
                    test(resultPages.SelectedTab==workspacePage&&matrix.WorkspaceValue.Cell(0,1)=="5e-324",
                        "Returning to Workspace restores the untouched tiny matrix at the minimum size.");
                    ClickVisibleWorkspaceCell(0,1,test);
                    matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("minimum size English mouse-selected original target",matrix));

                    appearance=new AppearancePreference(true,previousAppearance.Dark);ApplyAppearance();
                    test(resultPages.SelectedTab==workspacePage&&workspacePage.Text=="工作区"&&workspacePreviewEntry.Text=="标量预览…"&&
                        WorkspaceCaptionFits(workspacePreviewEntry)&&workspaceInfo.Text==gridStatus&&workspaceInfo.Visible&&
                        WorkspaceCaptionFits(workspaceCancel),"Chinese captions fit and the same compact status remains visible.");
                    workspacePreviewEntry.PerformClick();
                    test(resultPages.SelectedTab==workspaceScalarPage&&workspaceScalarPage.Text=="标量预览"&&
                        workspaceEvaluate.Text=="求值预览"&&WorkspaceCaptionFits(workspaceEvaluate)&&
                        WorkspaceCaptionFits(workspacePreviewBack)&&WorkspaceCaptionFits(workspacePreviewCancel),
                        "Chinese Evaluate, Back and Cancel remain readable in the minimum-sized preview.");
                    SubmitScalarWorkspaceForTest("Tiny(1,2)");
                    await WaitForWorkspaceUi();
                    test(ScalarWorkspace(matrix).Value=="5e-324"&&workspaceScalarNote.Text.Contains("没有记录单位"),
                        "Chinese preview at minimum size evaluates the actual saved sample.");
                    workspacePreviewBack.PerformClick();
                    test(workspaceInfo.Text==gridStatus&&workspaceInfo.Parent==workspaceVars.Parent&&workspaceValues.Visible,
                        "Returning from Chinese preview did not mutate, obscure or replace the workspace.");
                    ClickVisibleWorkspaceCell(0,1,test);
                    matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("minimum size Chinese mouse-selected original target",matrix));
                }
                finally {appearance=previousAppearance;ApplyAppearance();Bounds=previousBounds;ApplyLayoutPreference();}
                test(workspaceInfo.Parent==workspacePage&&workspaceInfo.Visible&&workspaceInfo.Text.Contains("Tiny")&&
                    WorkspaceCaptionFits(workspacePreviewEntry),"Returning to normal size restores the same full-width status and controls.");
                ClickVisibleWorkspaceCell(0,1,test);
                matrixDiagnostics.Add(DescribeWorkspaceMatrixGate("restored normal window mouse-selected original target",matrix));

                await OpenProject(none,null,false);
                workspaceList.PerformClick();
                await WaitForWorkspaceUi();
                test(workspaceVars.Items.Count==0&&workspaceValues.Rows.Count==0&&workspaceInfo.Text.Contains("No saved workspace")&&
                    !workspaceEvaluate.Enabled&&workspaceScalarResult.Text=="",
                    "An absent saved workspace is shown without inventing variables.");
                test(originalA.SequenceEqual(File.ReadAllBytes(first))&&originalB.SequenceEqual(File.ReadAllBytes(second)),
                    "Read-only inspection and the explicit test save never changed either original snapshot.");
                code=0;
            }
            catch(Exception ex){problem=ex.ToString();}
            finally
            {
                try
                {
                    using(var stream=new FileStream(evidence,FileMode.CreateNew,FileAccess.Write))
                    using(var writer=new StreamWriter(stream,engine.Utf8))
                    {
                        writer.WriteLine(problem??("PASS native workspace assertions: "+checks));
                        writer.WriteLine((scalarCompleted?"PASS":"INCOMPLETE")+" native workspace scalar preview assertions: "+scalarChecks);
                        foreach(var diagnostic in matrixDiagnostics)writer.WriteLine("MATRIX-SELECTION "+diagnostic);
                    }
                }
                catch {code=2;}
                foreach(var doc in documents)doc.Dirty=false;
                Program.ExitCode=code;Close();
            }
        };
    }
}

