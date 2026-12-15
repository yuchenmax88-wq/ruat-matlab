using System;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private ScienceProjectController<ScienceLegacy> archiveController;
    private DocumentTab archiveReader;
    private CancellationTokenSource archiveStop;
    private bool archiveNeedsPlot;
    private readonly Button archiveCapture=new Button(),archiveInspect=new Button();

    private static bool ScienceArchivePath(string file)
    {return String.Equals(Path.GetExtension(file),".rusp",StringComparison.OrdinalIgnoreCase);}

    private static bool NeedsScienceDeparture(DocumentTab doc)
    {return doc.Archive!=null&&doc.Archive.Unsaved;}

    private static ScienceProjectFocus ArchiveFocus(DocumentTab doc)
    {return new ScienceProjectFocus(doc.Id,doc.Revision,doc.Science);}

    private ScienceProjectController<ScienceLegacy> ArchiveController()
    {
        if(archiveController==null)
            archiveController=new ScienceProjectController<ScienceLegacy>(new ScienceProjectTransport(new ScienceProjectClient()),
                json=>new ScienceLegacy(JsonView.Parse(json)),ValidateArchiveSelection);
        archiveController.Focus(ArchiveFocus(Active));
        return archiveController;
    }

    private static int ArchiveRow(string value)
    {
        int row;
        if(!Int32.TryParse(value,NumberStyles.None,CultureInfo.InvariantCulture,out row))
            throw new InvalidDataException("A physical row must be a whole number.");
        return row;
    }

    private static double? ArchiveNumber(string value)
    {
        if(value==null)return null;
        double number;
        if(!Double.TryParse(value,NumberStyles.Float,CultureInfo.InvariantCulture,out number)||Double.IsNaN(number)||Double.IsInfinity(number))
            throw new InvalidDataException("Enter a finite bound or gap in decimal notation.");
        return number;
    }

    private static void ValidateArchiveSelection(ScienceProjectSelection s,ScienceLegacy p)
    {
        if(s.First!=p.FirstRow||s.Last!=p.LastRow||s.Offset!=p.Offset||
            ArchiveNumber(s.Gap)!=p.Gap||ArchiveNumber(s.Minimum)!=p.Minimum||ArchiveNumber(s.Maximum)!=p.Maximum||
            p.Series.Exists(series=>series.Unit!=s.Unit))
            throw new InvalidDataException("Frozen source rows, time, unit or projection options do not match the confirmed selection.");
    }

    private void InstallArchiveCommands(FlowLayoutPanel commands)
    {
        ButtonLabel(archiveCapture,"Freeze project…");archiveCapture.Width=116;
        ButtonLabel(archiveInspect,"Model (read only)…");archiveInspect.Width=133;archiveInspect.Visible=false;
        commands.Controls.Add(archiveCapture);
        commands.Controls.SetChildIndex(archiveCapture,7);
        commands.Controls.Add(archiveInspect);
        commands.Controls.SetChildIndex(archiveInspect,8);
        Translate(archiveCapture,"Freeze project…","冻结科学工程…","Select a new legacy fiber CSV and freeze explicit original rows",
            "重新显式选择旧光纤宽表及原始行，生成科学工程快照");
        Translate(archiveInspect,"Model (read only)…","只读查看封存模型…");
        archiveCapture.Click+=async(s,e)=>await Ui(ChooseArchiveCapture,true);
        archiveInspect.Click+=async(s,e)=>await Ui(InspectScienceArchiveModel,true);
        Disposed+=(s,e)=>{CancelArchiveRead();if(archiveController!=null)archiveController.Dispose();};
    }

    private void RefreshArchiveControls(DocumentTab doc,bool editable)
    {
        archiveCapture.Enabled=editable;
        archiveInspect.Visible=doc.Archive!=null&&doc.Archive.EmbeddedModel;
        archiveInspect.Enabled=archiveInspect.Visible&&editable;
        if(doc.Archive!=null)
        {
            scienceOpen.Enabled=scienceChoose.Enabled=scienceLegacy.Enabled=
                scienceMapped.Enabled=scienceWorkbook.Enabled=false;
            scienceScatter.Enabled=scienceHistogram.Enabled=scienceCategory.Enabled=scienceHeat.Enabled=false;
            scienceStart.Enabled=scienceEnd.Enabled=scienceBins.Enabled=false;
            scienceReload.Enabled=editable;
        }
        if(archiveReader==doc&&archiveStop!=null&&!archiveStop.IsCancellationRequested)
            scienceCancel.Enabled=true;
    }

    private void ArchiveDocumentChanged(DocumentTab doc)
    {
        if(archiveReader!=null&&archiveReader!=doc)CancelArchiveRead();
        if(archiveController!=null)archiveController.Focus(ArchiveFocus(doc));
    }

    private bool ArchiveAuxiliaryPage(TabPage page)
    {return page!=null&&(page==scatterPage||page==histogramPage||page==categoryPage||page==heatPage||page==contourPage);}

    private bool CurrentArchiveReply<T>(ScienceProjectController<ScienceLegacy> controller,ScienceProjectController<ScienceLegacy>.Read<T> reply)
    {
        return !IsDisposed&&!Disposing&&controller.MayApply(reply)&&reply.Focus.Matches(ArchiveFocus(Active));
    }

    private void ArchiveResultChanged()
    {
        if(archiveNeedsPlot&&resultPages.SelectedTab!=sciencePage)CancelArchiveRead();
    }

    private void CancelArchiveRead()
    {
        if(archiveStop!=null&&!archiveStop.IsCancellationRequested)
        {
            archiveStop.Cancel();
            if(archiveController!=null)archiveController.InvalidateIntent();
            if(!Disposing&&!IsDisposed)RefreshScienceControls();
        }
    }

    private string ArchiveScope(ScienceLegacy legacy,bool engineering)
    {
        var text=String.Format(CultureInfo.InvariantCulture,
            Caption("The archive retains original header rows 1–3 (including A1–A3) plus exact original rows {0}–{1}. Titles and labels can contain path text. Nothing is automatically redacted.",
                "工程保留原始表头第 1–3 行（包括 A1–A3）及原始第 {0}–{1} 行的字节。标题或标签可能含路径文字，不自动脱敏。"),
            legacy.FirstRow,legacy.LastRow);
        return text+"\r\n\r\n"+(engineering?
            Caption("This copy also retains the ENTIRE embedded engineering project byte-for-byte (including opaque assets). It is not run or edited here.",
                "此副本还逐字节保留整个内嵌工程，包括不透明资源。在这里不运行、不编辑内嵌工程。"):
            Caption("No engineering model or CSV path is added.","不加入工程模型或 CSV 文件路径。"));
    }

    private async Task ChooseArchiveCapture()
    {
        if(resultPages.SelectedTab!=sciencePage||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||
            pendingCategory!=null||pendingFiberPng!=null)return;
        var origin=Active;
        var owner=ArchiveFocus(origin);
        using(var dialog=new LegacyFiberDialog(appearance.Chinese,null,null))
        {
            dialog.Text=Caption("Freeze an explicit legacy fiber selection","冻结明确选定的旧光纤宽表");
            if(dialog.ShowDialog(this)!=DialogResult.OK||!owner.Matches(ArchiveFocus(Active))||resultPages.SelectedTab!=sciencePage)return;
            var o=dialog.Options;
            var selection=new ScienceProjectSelection(dialog.FileName,ArchiveRow(o.First),ArchiveRow(o.Last),o.Offset,o.Unit,
                o.Gap,o.Minimum,o.Maximum);
            string summary=String.Format(CultureInfo.InvariantCulture,
                Caption("Freeze header rows 1–3 (including A1–A3) and original rows {0}–{1} from this explicitly selected CSV?\r\n\r\nTitles and labels can contain path text. No automatic redaction; no engineering model is included. Nothing is saved to disk until a separate Save As.",
                    "是否冻结这份显式选定 CSV 的表头第 1–3 行（包括 A1–A3）和原始第 {0}–{1} 行？\r\n\r\n标题或标签可能含路径文字，不自动脱敏；不包含工程模型。只有另行确认另存才写盘。"),
                selection.First,selection.Last);
            if(MessageBox.Show(this,summary,Caption("Retain original source bytes?","保留原始数据字节？"),
                MessageBoxButtons.YesNo,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2)!=DialogResult.Yes||
                !owner.Matches(ArchiveFocus(Active))||resultPages.SelectedTab!=sciencePage)return;
            var c=ArchiveController();
            await WithArchiveReader(origin,true,async token=>{
                var ready=await c.Stage(owner,selection,true,token);
                if(!CurrentArchiveReply(c,ready))return;
                AttachScienceArchive(c,ready);
            });
        }
    }

    private async Task WithArchiveReader(DocumentTab owner,bool needsPlot,Func<CancellationToken,Task> work)
    {
        if(archiveStop!=null)throw new InvalidOperationException("Finish or cancel the previous science archive read.");
        using(var stop=new CancellationTokenSource())
        {
            archiveStop=stop;archiveReader=owner;archiveNeedsPlot=needsPlot;
            RefreshScienceControls();
            try{await work(stop.Token);}
            catch(OperationCanceledException){if(!stop.IsCancellationRequested)throw;}
            finally
            {
                archiveStop=null;archiveReader=null;archiveNeedsPlot=false;
                if(!Disposing&&!IsDisposed)RefreshScienceControls();
            }
        }
    }

    private async Task OpenScienceArchive(string file)
    {
        file=ScienceProjectPaths.Explicit(file,".rusp");
        var old=documents.Find(d=>d.Archive!=null&&String.Equals(d.Archive.SavedPath,file,StringComparison.OrdinalIgnoreCase));
        if(old!=null)
        {
            documentTabs.SelectedTab=old.Page;RevealResultDock();resultPages.SelectedTab=sciencePage;
            return;
        }
        CheckDocumentBudget(null,0);
        var origin=Active;
        var owner=ArchiveFocus(origin);
        var c=ArchiveController();
        await WithArchiveReader(origin,false,async token=>{
            var ready=await c.Open(owner,file,token);
            if(!CurrentArchiveReply(c,ready))return;
            AttachScienceArchive(c,ready);
        });
    }

    private void AttachScienceArchive(ScienceProjectController<ScienceLegacy> controller,
        ScienceProjectController<ScienceLegacy>.Read<ScienceProjectController<ScienceLegacy>.Prepared> ready)
    {
        CheckDocumentBudget(null,ready.Value.ChargedBytes);
        var doc=new DocumentTab {Channel=-1};
        var frozen=controller.Adopt(ready,doc.Id,doc.Science);
        // These are intentionally NOT a model Path, Snapshot, editor or DraftKey.
        doc.Archive=frozen;
        doc.Science.View=new SciencePreview(frozen.Preview,frozen.FigureCaptureDigest);
        doc.Status=frozen.Unsaved?Caption("Frozen in memory. Save As to keep this science project.",
            "已在内存中冻结。可另存科学工程。"):Caption("Opened a frozen science project. Model editing and Run are disabled here.",
            "已打开冻结科学工程。此处不能编辑或运行模型。");
        doc.Console=ArchiveScope(frozen.Preview,frozen.EmbeddedModel);
        ConfigureText(doc.Editor,true);
        doc.Editor.Text=doc.Console;doc.Editor.ResetHistory();
        doc.Page=new TabPage{Tag=doc};
        doc.Page.Controls.Add(doc.Editor);ApplyColors(doc.Page,palette);
        documents.Add(doc);documentTabs.TabPages.Add(doc.Page);documentTabs.SelectedTab=doc.Page;
        RefreshTitles();DisplayActive();
        RevealResultDock();resultPages.SelectedTab=sciencePage;
    }

    private async Task ReplayScienceArchive()
    {
        var doc=Active;
        var archive=doc.Archive;
        if(archive==null||resultPages.SelectedTab!=sciencePage||pendingFiberPng!=null)return;
        var c=ArchiveController();
        await WithArchiveReader(doc,true,async token=>{
            var result=await c.Preview(ArchiveFocus(doc),archive,token);
            if(!CurrentArchiveReply(c,result)||doc.Archive!=archive)return;
            // The controller compared its legacy JSON byte-for-byte with
            // the immutable archive before this viewport can be reapplied.
            CancelFiberPng();
            doc.Science.View=new SciencePreview(result.Value,archive.FigureCaptureDigest);
            ScienceNote(doc,Caption("Recomputed from the archived bytes; no original file was read.",
                "已从归档字节复算，未读取原 CSV。"));
            PresentScience(doc);
        });
    }

    private async Task ChooseScienceArchiveSave()
    {
        var doc=Active;
        var archive=doc.Archive;
        if(archive==null)return;
        var owner=ArchiveFocus(doc);
        using(var dialog=new SaveFileDialog{
            Title=Caption("Save a NEW scientific project","另存为新的科学工程"),DefaultExt="rusp",AddExtension=true,
            Filter=Caption("RUAT science project (*.rusp)|*.rusp","RUAT 科学工程 (*.rusp)|*.rusp"),
            OverwritePrompt=false,CheckPathExists=true,ValidateNames=true,
            FileName=(archive.SavedPath==null?"fiber-selection":Path.GetFileNameWithoutExtension(archive.SavedPath)+"-copy")+".rusp"})
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||!owner.Matches(ArchiveFocus(Active))||doc.Archive!=archive)return;
            var c=ArchiveController();
            var approval=c.DescribeSave(owner,archive,dialog.FileName);
            if(documents.Exists(d=>d!=doc&&d.Archive!=null&&String.Equals(d.Archive.SavedPath,approval.Destination,StringComparison.OrdinalIgnoreCase)))
                throw new IOException("This science archive is already open.");
            var wording=Caption("Save a new file here?","另存为以下新文件？")+"\r\n"+approval.Destination+"\r\n\r\n"+
                ArchiveScope(archive.Preview,approval.IncludesEntireEngineeringArchive);
            if(MessageBox.Show(this,wording,Caption("Confirm retained original bytes","确认保存的原始字节范围"),
                MessageBoxButtons.YesNo,MessageBoxIcon.Warning,MessageBoxDefaultButton.Button2)!=DialogResult.Yes||
                !owner.Matches(ArchiveFocus(Active))||doc.Archive!=archive)
            {c.InvalidateIntent();return;}
            await CommitScienceArchive(doc,archive,c,approval,true);
        }
    }

    private async Task CommitScienceArchive(DocumentTab doc,ScienceProjectTab<ScienceLegacy> archive,
        ScienceProjectController<ScienceLegacy> c,ScienceProjectController<ScienceLegacy>.SaveDescription approval,bool confirmed)
    {
        var result=await c.Save(ArchiveFocus(doc),archive,approval,confirmed,CancellationToken.None);
        if(!CurrentArchiveReply(c,result.Rebind)||doc.Archive!=archive)return;
        doc.Archive=result.Rebind.Value;RefreshTitles();
        doc.Status=Caption("Saved new science project: ","已另存新的科学工程：")+Path.GetFileName(result.Destination);
        state.Text=doc.Status;
        RenderTree(doc);
    }

    private async Task InspectScienceArchiveModel()
    {
        var doc=Active;var archive=doc.Archive;
        if(archive==null||!archive.EmbeddedModel||resultPages.SelectedTab!=sciencePage)return;
        var c=ArchiveController();
        await WithArchiveReader(doc,true,async token=>{
            var result=await c.InspectModel(ArchiveFocus(doc),archive,true,token);
            if(!CurrentArchiveReply(c,result)||doc.Archive!=archive)return;
            using(var modal=new Form{
                Text=Caption("Embedded model source (read only; not run)","内嵌模型源文（只读，未运行）"),
                StartPosition=FormStartPosition.CenterParent,ClientSize=new Size(820,510),ShowInTaskbar=false})
            using(var text=new TextBox())
            {
                ConfigureText(text,true);text.Text=result.Value;modal.Controls.Add(text);modal.ShowDialog(this);
            }
        });
    }

    private string ArchiveTitle(DocumentTab doc)
    {
        return doc.Archive.SavedPath==null?Caption("Unsaved science project","未保存的科学工程"):
            Path.GetFileName(doc.Archive.SavedPath);
    }

    private void RenderArchiveTree(DocumentTab doc)
    {
        var a=doc.Archive;
        var node=tree.Nodes.Add(ArchiveTitle(doc));
        AddCaptionNode(node.Nodes,"Frozen scientific project; read only","冻结科学工程；只读");
        AddCaptionNode(node.Nodes,"Original headers 1–3 and selected physical rows","原始表头第 1–3 行和选定物理行");
        var rows=a.Preview.FirstRow.ToString(CultureInfo.InvariantCulture)+"–"+a.Preview.LastRow.ToString(CultureInfo.InvariantCulture);
        AddCaptionNode(node.Nodes,"Original data rows: "+rows,"原始数据行："+rows);
        node.Nodes.Add("Capture SHA-256: "+a.FigureCaptureDigest);
        if(a.EmbeddedModel)AddCaptionNode(node.Nodes,"Embedded engineering bytes retained; explicit read-only model view only",
            "完整保留内嵌工程字节；仅可显式只读查看模型源文");
        node.Expand();
    }
}
