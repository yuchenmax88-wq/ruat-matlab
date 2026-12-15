using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench : Form
{
    private readonly Engine engine;
    private readonly DraftStore drafts;
    private readonly Button open = new Button(), save = new Button(), run = new Button(), export = new Button();
    private readonly TreeView tree = new TreeView();
    private readonly TextBox output = new TextBox();
    private readonly WavePanel wave = new WavePanel();
    private readonly ComboBox channels = new ComboBox();
    private readonly Label state = new Label();
    private IDictionary<string, object> preview;
    private TreeNode bindings;
    private bool busy, syncing;

    internal Workbench(Engine engine,DraftStore drafts,LayoutStore layout,AppearanceStore appearanceStorage)
    {
        this.engine = engine;
        this.drafts=drafts;
        layoutStore=layout;
        Text = "RUAT Workbench";
        FitInitialWindow();
        AutoScaleMode = AutoScaleMode.Dpi;
        var buttons = new FlowLayoutPanel { Dock = DockStyle.Top, Height = 42, Padding = new Padding(6), WrapContents = false };
        ButtonLabel(open, "Open…"); ButtonLabel(save, "Save As…");
        ButtonLabel(run, "Run"); ButtonLabel(export, "Export…");
        open.Width=90; save.Width=90; run.Width=68; export.Width=86; buttons.AutoScroll=true;
        buttons.Controls.AddRange(new Control[] { open, save, run, export });
        InstallModelLibrary(buttons);
        InstallScriptButton(buttons);
        InstallNativeCanvas(buttons);
        state.Dock = DockStyle.Bottom; state.Height = 28; state.Padding = new Padding(8, 4, 0, 0);
        state.Text = "Open a versioned project or a source model.";
        var root = new SplitContainer { Dock = DockStyle.Fill, FixedPanel = FixedPanel.Panel1, SplitterWidth = 6 };
        root.Size = new Size(1200, 740); root.SplitterDistance = 275;
        tree.Dock = DockStyle.Fill;
        AddCaptionNode(tree.Nodes,"No project","未打开工程");
        root.Panel1.Controls.Add(tree);
        var body = new SplitContainer { Dock = DockStyle.Fill, Orientation = Orientation.Horizontal, SplitterWidth = 6 };
        body.Size = new Size(900, 720); body.SplitterDistance = 375;
        root.Panel2.Controls.Add(body);
        ConfigureText(output, true);
        InstallDocuments(body.Panel1,buttons);
        var tabs = new TabControl { Dock = DockStyle.Fill };
        signalPage = new TabPage("Waveforms");
        diagnosticsPage = new TabPage("Result and diagnostics");
        channels.Dock = DockStyle.Top; channels.DropDownStyle = ComboBoxStyle.DropDownList;
        signalPage.Controls.Add(wave); signalPage.Controls.Add(channels);
        diagnosticsPage.Controls.Add(output);
        tabs.TabPages.Add(signalPage); tabs.TabPages.Add(diagnosticsPage);
        InstallDraftCheck(buttons,tabs);
        InstallWorkspacePanel(tabs);
        InstallSourceTools(tabs);
        InstallDatabasePanel(tabs);
        InstallNativeDebug(tabs);
        InstallGainProperties(tabs);
        InstallScience(tabs,buttons);
        InstallScatter(tabs);
        InstallHistogram(tabs);
        InstallCategory(tabs);
        InstallFiberHeatmap(tabs);
        InstallFiberContour(tabs);

        body.Panel2.Controls.Add(tabs);
        Controls.Add(root); Controls.Add(state); Controls.Add(RecoveryBar()); Controls.Add(buttons);
        InstallLayout(root,body,buttons);
        InstallAppearance(appearanceStorage,buttons);
        open.Click += async (o,e) => await Ui(OpenDialog);
        save.Click += async (o,e) => await Ui(SaveDialog);
        run.Click += async (o,e) => await Ui(async () => { if(Active.IsScript)await RunScript(); else await RunProject(null); },true);
        export.Click += async (o,e) => await Ui(ExportDialog);

        channels.SelectedIndexChanged += (o,e) =>
        {
            if(!syncing && current!=null)Active.Channel=channels.SelectedIndex;
            if (preview != null && channels.SelectedIndex >= 0) wave.ShowChannel(preview, channels.SelectedIndex);
        };
        FormClosing += (o,e) =>
        {
            if(e.CloseReason==CloseReason.WindowsShutDown || e.CloseReason==CloseReason.TaskManagerClosing)
            {
                foreach(var doc in documents)if(doc.NativeCanvas==null&&doc.Dirty)PersistDraft(doc,true);
                return;
            }
            if(busy || !CloseAllDocuments(AskDeparture)) e.Cancel=true;
        };
        Disposed+=(o,e)=>{
            draftTimer.Dispose();CancelArchiveRead();
            if(archiveController!=null)archiveController.Dispose();
            foreach(var doc in documents)RetireNativeCanvas(doc);
        };
        DescribeRecovery(Active,null);
        RefreshControls();
    }

    internal void Startup(string input) { Shown += async (o,e) => await Ui(() => OpenWorkbenchInput(input)); }

    private static void ButtonLabel(Button button, string label)
    {
        button.Text = label; button.Width = 104; button.Height = 28;
    }

    private static void ConfigureText(TextBox text, bool readOnly)
    {
        text.Dock = DockStyle.Fill; text.Multiline = true; text.ScrollBars = ScrollBars.Both;
        text.WordWrap = false; text.AcceptsTab = !readOnly; text.ReadOnly = readOnly;
        text.MaxLength = Engine.MaxSource; text.Font = new Font("Consolas", 10F);
    }

    private void RefreshControls()
    {
        var doc=Active;
        bool editable=!busy||allowTabDuringRequest;
        open.Enabled=!busy; modelLibraryButton.Enabled=!busy;
        save.Enabled=!busy&&(doc.NativeCanvas==null?(doc.Path!=null||doc.Archive!=null):
            !doc.NativeCanvas.Document.Busy&&CanSaveCanvasProject(doc.NativeCanvas));
        run.Enabled=!busy&&doc.Path!=null&&doc.Archive==null&&LegacyFrozenProjectAvailable(doc)&&(doc.IsScript||!HasUnsaved(doc));
        export.Enabled=!busy&&doc.Path!=null&&doc.Archive==null&&!doc.IsScript&&LegacyFrozenProjectAvailable(doc)&&!HasUnsaved(doc);
        ShowScriptControls(doc);
        recovery.Enabled=!busy&&doc.Path!=null&&drafts.Enabled&&doc.WorkspacePatch==null&&doc.NativeCanvas==null;
        checkDraftButton.Enabled=!busy&&doc.Path!=null&&!doc.IsScript&&doc.NativeCanvas==null;
        RefreshWorkspaceControls(doc);
        RefreshBindingControls(doc);
        RefreshGainControls();
        RefreshNativeDebug(doc);
        documentTabs.Enabled=editable;
        closeTabButton.Enabled=editable&&documents.Contains(doc)&&(doc.NativeCanvas==null||!doc.NativeCanvas.Document.Busy);
        foreach(var d in documents)d.Editor.ReadOnly=!editable||d.Archive!=null||d.WorkspacePatch!=null||d.NativeCanvas!=null;
        RefreshSourceHistoryControls();
        if(doc.NativeCanvas!=null)undoTabButton.Enabled=redoTabButton.Enabled=false;
        RefreshSourceToolsControls(doc);
        RefreshScienceControls();
        RefreshNativeCanvasCommands();
    }

    private async Task Ui(Func<Task> action,bool whileRunning=false)
    {
        if(busy)return;
        var origin=Active;
        busy=true;allowTabDuringRequest=whileRunning;RefreshControls();
        try { await action(); }
        catch(Exception ex)
        {
            var issue=ex.GetBaseException().Message;
            if(origin==Active)
            {
                state.Text=Caption("Not completed: ","未完成：")+issue;
                output.Text=issue;
            }
            else if(documents.Contains(origin))
            {
                origin.Status=Caption("Not completed: ","未完成：")+issue;
                origin.Console=issue;
            }
        }
        finally { allowTabDuringRequest=false; busy=false; RefreshControls(); }
    }

    private async Task OpenDialog()
    {
        using(var dialog=new OpenFileDialog {Title=Caption("Open RUAT project, model or script","打开 RUAT 工程、模型或脚本"),Filter=Caption("RUAT files|*.ruaw;*.ruat;*.graph;*.m;*.rusp;*.canvas|All files|*.*","RUAT 文件|*.ruaw;*.ruat;*.graph;*.m;*.rusp;*.canvas|所有文件|*.*"),CheckFileExists=true})
        {
            if(dialog.ShowDialog(this)==DialogResult.OK)await OpenWorkbenchInput(dialog.FileName);
        }
    }

    private async Task OpenWorkbenchInput(string path)
    {
        if(ScienceArchivePath(path))await OpenScienceArchive(path);
        else if(ScriptPath(path))await OpenScript(path);
        else if(CanvasPathSuffix(path))await OpenIndependentCanvas(path);
        else await OpenProject(path,null,true);
    }

    private static bool HasLegacyHeader(string path)
    {
        using (var reader = new StreamReader(path))
        {
            var chars = new char[8];
            int n = reader.ReadBlock(chars, 0, chars.Length);
            string head = new String(chars, 0, n);
            return head.StartsWith("ruat 1\n", StringComparison.Ordinal) || head.StartsWith("ruat 1\r", StringComparison.Ordinal);
        }
    }

    private async Task<bool> OpenProject(string path,string chosenCatalog,bool allowPrompt,DocumentTab replacing=null)
    {
        path=Path.GetFullPath(path);
        if(ScienceArchivePath(path)||replacing!=null&&replacing.Archive!=null)
            throw new InvalidOperationException("A scientific archive is not a model editor input.");
        if(ScriptPath(path))throw new InvalidOperationException("An independent script is not an engineering project.");
        if(CanvasPathSuffix(path)||replacing!=null&&replacing.NativeCanvas!=null)
            throw new InvalidOperationException("Open a .canvas in the native Canvas editor; do not replace a Canvas through the model editor.");
        if (chosenCatalog == null && HasLegacyHeader(path))
        {
            if (!allowPrompt) throw new InvalidOperationException("ruat 1 requires its catalog.");
            using (var select = new OpenFileDialog { Title = Caption("Choose the pinned catalog for this legacy equation","选择此旧版方程的固定目录表"), Filter = Caption("Catalog|*.tsv|All files|*.*","目录表|*.tsv|所有文件|*.*") })
            {
                if (select.ShowDialog(this) != DialogResult.OK) return false;
                chosenCatalog = select.FileName;
            }
        }
        string key=DraftStore.Key(path,chosenCatalog);
        foreach(var existing in documents)
        {
            if(existing.DraftKey!=key||existing==replacing)continue;
            if(replacing!=null)throw new InvalidOperationException("The destination already has an open tab.");
            documentTabs.SelectedTab=existing.Page;
            return true;
        }
        CheckDocumentBudget(replacing,0);
        string[] snapshotArgs = chosenCatalog == null ? new[] { "snapshot", path } : new[] { "snapshot", path, chosenCatalog };
        var captured = await engine.Request(snapshotArgs, null);
        if (captured.Code != 0) throw new InvalidDataException(captured.Text.Trim());
        int bytes=engine.Utf8.GetByteCount(captured.Text);
        CheckDocumentBudget(replacing,bytes);
        var info=await engine.Request(new[]{"session-inspect"},captured.Text);
        if(info.Code!=0)throw new InvalidDataException(info.Text.Trim());
        const string sourcePrefix="ruat-source 1\n";
        var raw=await engine.Request(new[]{"session-source-framed"},captured.Text);
        if(RequiresHierarchyClient(raw.Code,raw.Text))
            return await OpenNativeHierarchyProject(path,chosenCatalog,replacing,captured.Text,JsonView.Parse(info.Text),
                info.Text,key,bytes);
        if(raw.Code!=0)throw new InvalidDataException(raw.Text.Trim());
        if(!raw.Text.StartsWith(sourcePrefix,StringComparison.Ordinal))
            throw new InvalidDataException("Unexpected raw source framing. Keep the desktop and Rust builds together.");
        ApplyOpenedDocument(replacing,path,chosenCatalog,captured.Text,raw.Text.Substring(sourcePrefix.Length),JsonView.Parse(info.Text),
            info.Text,key,DraftStore.Digest(captured.Text),bytes);
        return true;
    }

    private static string FormatArray(System.Collections.IList values)
    {
        var result = new List<string>();
        foreach (object value in values) result.Add(Convert.ToDouble(value, CultureInfo.InvariantCulture).ToString("G6",CultureInfo.InvariantCulture));
        return String.Join(", ",result);
    }

    private async Task SaveDialog()
    {
        if(Active.Archive!=null){await ChooseScienceArchiveSave();return;}
        if(Active.IsScript){await SaveScriptDialog();return;}
        if(Active.NativeCanvas!=null){await ChooseNativeCanvasSave(Active,Active.NativeCanvas,false);return;}

        using (var dialog = new SaveFileDialog {
            Filter = Caption("RUAT engineering project|*.ruaw","RUAT 工程|*.ruaw"), DefaultExt = "ruaw", AddExtension = true,
            OverwritePrompt = false, Title = Caption("Save As (new project only)","另存为（仅限新工程）"),
            FileName = Path.GetFileNameWithoutExtension(current) + "-copy.ruaw"
        })
        {
            if (dialog.ShowDialog(this) != DialogResult.OK) return;
            bool detach = dirty && hasReference;
            if (detach && MessageBox.Show(this,
                Caption("The edited model no longer has justified reference conditions. Save the new project without the old comparison reference? The original is unchanged.",
                    "模型已编辑，原对照参考的适用条件无法继续确认。是否将不带旧参考的模型另存为新工程？原工程不会改变。"),
                Caption("Detach stale reference","移除已失效的参考"), MessageBoxButtons.YesNo, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.Yes) return;
            await SaveProject(dialog.FileName, detach);
        }
    }

    internal async Task SaveProject(string dest,bool detach)
    {
        var doc=Active;
        dest=Path.GetFullPath(dest);
        if(doc.NativeCanvas!=null)throw new InvalidOperationException("Use native Canvas Save Project As for this tab.");
        if(doc.Path==null||doc.IsScript||doc.Archive!=null||ScienceArchivePath(dest)||CanvasPathSuffix(dest))
            throw new InvalidOperationException("Save a model as a new .ruaw project, not a .rusp or .canvas.");

        if(documents.Exists(other=>other!=doc&&String.Equals(other.Path,dest,StringComparison.OrdinalIgnoreCase)))
            throw new InvalidOperationException("That path already has an open tab.");
        var args=new List<string>();
        string payload=doc.Snapshot;
        if(doc.WorkspacePatch!=null)
        {
            if(doc.Dirty||detach)throw new InvalidOperationException("Save either source or matrix edits, not both.");
            args.AddRange(new[]{"session-workspace-save",dest,doc.WorkspacePatch});
        }
        else if(doc.Dirty)
        {
            args.AddRange(new[]{"session-edit",dest});
            if(detach)args.Add("--detach-reference");
            if(engine.Utf8.GetByteCount(doc.Editor.Text)>Engine.MaxSource)
                throw new InvalidDataException("Edited model exceeds 8 MiB.");
            payload=engine.Utf8.GetByteCount(doc.Snapshot).ToString(CultureInfo.InvariantCulture)+"\n"+doc.Snapshot+doc.Editor.Text;
        }
        else args.AddRange(new[]{"session-save",dest});
        var result=await engine.Request(args.ToArray(),payload);
        if(result.Code!=0)throw new InvalidDataException(result.Text.Trim());

        string oldKey=doc.DraftKey;
        var oldOwn=doc.OwnedDraft;
        var oldRecovery=doc.RecoveredDraft;
        // The saved file now exists. Keep the captured recovery revision stable
        // during the async reopen, without cancelling other tabs' autosaves.
        var oldId=doc.DraftId;
        var oldRevision=doc.Revision;
        var oldDue=doc.DraftDue;
        doc.DraftDue=null;
        try { await OpenProject(dest,null,false,doc); }
        catch(Exception e)
        {
            if(oldDue.HasValue && documents.Contains(doc) && doc.DraftId==oldId &&
               doc.DraftKey==oldKey && doc.Revision==oldRevision && doc.Dirty && !doc.DraftDue.HasValue)
            {
                doc.DraftDue=oldDue;
                if(!draftTimer.Enabled)draftTimer.Start();
            }
            throw new InvalidOperationException("Copy was saved, but the tab could not reopen it. Original tab kept. "+e.Message);
        }
        doc.Status=Caption("Saved and reopened: ","已保存并重新打开：")+Path.GetFileName(dest);
        if(doc==Active)state.Text=doc.Status;
        var warning=RemoveCopies(oldKey,oldOwn,oldRecovery);
        if(warning!=null)RecoveryNote(doc,warning);
    }

    private async Task ExportDialog()
    {
        using (var dialog = new FolderBrowserDialog { Description = Caption("Choose a parent folder. Export creates a new result subfolder.","选择上级文件夹。导出将在其中创建新的结果文件夹。"), ShowNewFolderButton = true })
        {
            if (dialog.ShowDialog(this) != DialogResult.OK) return;
            var dir = Path.Combine(dialog.SelectedPath, "RUAT-export-" + DateTime.UtcNow.ToString("yyyyMMdd-HHmmssfff", CultureInfo.InvariantCulture));
            await RunProject(dir);
            if (Directory.Exists(dir)) state.Text += " Export: " + dir;
        }
    }

    internal async Task<IDictionary<string,object>> RunProject(string folder)
    {
        var doc=Active;
        if(doc.Path==null||doc.Archive!=null||doc.IsScript||!LegacyFrozenProjectAvailable(doc)||HasUnsaved(doc))
            throw new InvalidOperationException("Save a validated project document before computing.");
        long revision=doc.Revision;
        var args=new List<string>{"session-run"};
        if(folder!=null)args.Add(folder);
        var result=await engine.Request(args.ToArray(),doc.Snapshot);
        var obj=JsonView.Parse(result.Text);
        if(!obj.ContainsKey("engine"))throw new InvalidDataException(result.Text.Trim());
        // The completion belongs only to the original open document and
        // exact revision (even edit-then-undo invalidates an in-flight run).
        var view=JsonView.Map(obj["preview"]);
        obj.Remove("preview");
        if(!documents.Contains(doc)||doc.Revision!=revision||HasUnsaved(doc))return obj;
        var check=JsonView.Map(obj["reference"]);
        doc.View=view; doc.RunReport=obj; doc.Channel=0;
        doc.Status="Computed · point checks: "+obj["point_checks"]+" · pinned reference: "+check["status"];
        doc.Console=new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(obj);
        if(doc==Active)
        {
            PresentResult(doc);
            state.Text=doc.Status;
            output.Text=doc.Console;
        }
        return obj;
    }

    private static void CheckRcCsv(string folder, double supply)
    {
        var lines = File.ReadAllLines(Path.Combine(folder, "waveforms.csv"));
        if (lines.Length != 502 || lines[0] != "time_s,Vc_V,I_A") throw new InvalidDataException("RC wave shape or units");
        for (int i = 0; i < 501; ++i)
        {
            string[] values = lines[i+1].Split(',');
            double t = Double.Parse(values[0], CultureInfo.InvariantCulture);
            double v = Double.Parse(values[1], CultureInfo.InvariantCulture);
            double current = Double.Parse(values[2], CultureInfo.InvariantCulture);
            if (Math.Abs(t-i*1e-5)>1e-15 || Math.Abs(v-supply*(1-Math.Exp(-1000*t)))>2e-8 ||
                Math.Abs(current-supply*0.001*Math.Exp(-1000*t))>2e-11)
                throw new InvalidDataException("RC analytic waveform mismatch at " + i);
        }
    }

    internal void SelfTestRc(string input, string editedCopy, string results, bool reopen)
    {
        ShowInTaskbar = false; Opacity = 0;
        Shown += async (o,e) =>
        {
            int code=2;
            try
            {
                await OpenProject(input,null,false);
                var result=await RunProject(results);
                CheckRcCsv(results,reopen?10.0:5.0);
                if ((string)result["point_checks"]!=(reopen?"fail":"pass"))
                    throw new InvalidDataException("Unexpected declared point check verdict");
                if ((string)JsonView.Map(result["reference"])["status"]!="unchecked")
                    throw new InvalidDataException("Synthetic checked status");
                if (bindings.Nodes.Count!=3 || !bindings.Nodes[0].Nodes[1].Text.Contains("V5@1"))
                    throw new InvalidDataException("Pinned records did not reach native tree");
                if (!reopen)
                {
                    source.Text=source.Text.Replace("V5\t1\t5\tV","V5\t1\t10\tV")
                        .Replace("500.0,1000.0,2000.0","550.0,1000.0,2000.0");
                    if (!dirty || run.Enabled) throw new InvalidDataException("dirty draft was not blocked");
                    await SaveProject(editedCopy,false);
                    if (!source.Text.Contains("550.0,1000.0,2000.0")) throw new InvalidDataException("workspace edit was not saved");
                    var edited=await RunProject(results + "-edited");
                    CheckRcCsv(results + "-edited",10.0);
                    if ((string)edited["point_checks"]!="fail") throw new InvalidDataException("legacy checks were accidentally loosened");

                    source.Text=source.Text.Replace("V5\t1\t10\tV","V5\t1\t15\tV");
                    bool rejected=false;
                    try { await SaveProject(editedCopy,false); } catch (InvalidDataException) { rejected=true; }
                    if (!rejected || !dirty || !source.Text.Contains("V5\t1\t15\tV"))
                        throw new InvalidDataException("collision failed to protect saved and unsaved content");
                }
                code=0;
            }
            catch(Exception ex){Console.Error.WriteLine(ex);}
            finally{dirty=false;Program.ExitCode=code;Close();}
        };
    }

    internal void Measure(string destination)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async (o,e)=>
        {
            int code=2;
            try
            {
                using(var process=System.Diagnostics.Process.GetCurrentProcess())
                {
                    var ms=(DateTime.UtcNow-process.StartTime.ToUniversalTime()).TotalMilliseconds;
                    var idle=System.Diagnostics.Stopwatch.StartNew();
                    await Task.Delay(1250);
                    process.Refresh();
                    var format=new System.Web.Script.Serialization.JavaScriptSerializer();
                    var bytes=engine.Utf8.GetBytes(format.Serialize(new {
                        schema=2, pid=process.Id, startup_to_shown_ms=ms, idle_requested_ms=1250,
                        idle_elapsed_ms=idle.Elapsed.TotalMilliseconds,
                        idle_working_set_bytes=process.WorkingSet64,
                        idle_private_bytes=process.PrivateMemorySize64,
                        peak_working_set_bytes=process.PeakWorkingSet64
                    }));
                    using (var file=new FileStream(destination,FileMode.CreateNew,FileAccess.Write)) file.Write(bytes,0,bytes.Length);
                }
                code=0;
            }
            catch(Exception ex){Console.Error.WriteLine(ex);}
            finally{Program.ExitCode=code;Close();}
        };
    }

    internal void SelfTest(string input, string editedCopy, bool reopen)
    {
        ShowInTaskbar = false; Opacity = 0;
        Shown += async (o,e) =>
        {
            int code = 2;
            try
            {
                await OpenProject(input, null, false);
                var result = await RunProject(null);
                IDictionary<string, object> item = JsonView.Map(JsonView.List(JsonView.Map(result["engine"])["final"])[0]);
                double observed = Convert.ToDouble(item["value"], CultureInfo.InvariantCulture);
                if (observed != (reopen ? 8.0 : 6.0) || (string)result["status"] != "unchecked")
                    throw new InvalidDataException("unexpected value or verification status in actual engine answer");
                if (!reopen)
                {
                    source.Text = source.Text.Replace("gain V 3", "gain V 4");
                    if (!dirty || run.Enabled) throw new InvalidDataException("dirty draft was not blocked");
                    await SaveProject(editedCopy, false);
                    result = await RunProject(null);
                    item = JsonView.Map(JsonView.List(JsonView.Map(result["engine"])["final"])[0]);
                    if (Convert.ToDouble(item["value"], CultureInfo.InvariantCulture) != 8.0)
                        throw new InvalidDataException("edited source was not recomputed");
                }
                if (preview == null || channels.Items.Count == 0) throw new InvalidDataException("no waveform reached native view");
                code = 0;
            }
            catch (Exception ex) { Console.Error.WriteLine(ex); }
            finally { dirty = false; Program.ExitCode = code; Close(); }
        };
    }
}

internal static class Program
{
    internal static int ExitCode;
    [STAThread]
    private static int Main(string[] args)
    {
        if(args.Length!=0&&args[0]=="--measure-app-start")return Workbench.RunAppStartMeasure(args);
        bool test=args.Length>=1&&(args[0]=="--self-test"||args[0]=="--self-test-reopen"||
            args[0]=="--self-test-rc"||args[0]=="--self-test-rc-reopen"||args[0]=="--measure"||
            args[0]=="--self-test-draft"||args[0]=="--self-test-model-library"||args[0]=="--self-test-tabs"||
            args[0]=="--self-test-diagnostics"||args[0]=="--self-test-workspace"||args[0]=="--self-test-source"||
            args[0]=="--self-test-database"||args[0]=="--self-test-layout"||args[0]=="--self-test-debug"||
            args[0]=="--self-test-appearance"||args[0]=="--self-test-source-history"||args[0]=="--self-test-gain"||args[0]=="--self-test-script"||args[0]=="--self-test-categories"||args[0]=="--self-test-histogram"||args[0]=="--self-test-scatter"||args[0]=="--self-test-xlsx"||args[0]=="--self-test-overlay"||args[0]=="--self-test-mapped-table"||args[0]=="--self-test-narrow-figure"||args[0]=="--self-test-fiber-svg"||args[0]=="--self-test-fiber-png"||args[0]=="--self-test-fiber-contour"||args[0]=="--self-test-fiber-heatmap"||args[0]=="--self-test-fiber-surface"||args[0]=="--self-test-legacy-science"||args[0]=="--self-test-science"||
            args[0]=="--self-test-native-canvas"||args[0]=="--self-test-native-canvas-reopen"||
            args[0]=="--self-test-native-canvas-live"||args[0]=="--self-test-native-canvas-duplicate"||
            args[0]=="--self-test-native-canvas-duplicate-reopen");
        if(!test&&args.Length!=0&&args[0].StartsWith("--",StringComparison.Ordinal))return 2;
        try
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            // Older hidden smoke modes never read or write user recovery storage.
            var store=test && args[0]!="--self-test-draft" && args[0]!="--self-test-tabs" && args[0]!="--self-test-source-history" && args[0]!="--self-test-gain" && args[0]!="--self-test-script" ? new DraftStore(null) : DraftStore.ForProcess(test);
            var layout=LayoutStore.ForProcess(test,test&&(args[0]=="--self-test-layout"||args[0]=="--self-test-appearance"));
            var appearance=AppearanceStore.ForProcess(test,test&&args[0]=="--self-test-appearance");
            using (var window = new Workbench(new Engine(),store,layout,appearance))
            {
                if (test)
                {
                    if(args[0]=="--self-test-tabs")
                    {
                        if(args.Length!=4)return 2;
                        window.SelfTestTabs(args[1],args[2],args[3]);
                    }
                    else if(args[0]=="--self-test-diagnostics")
                    {
                        if(args.Length!=4)return 2;
                        window.SelfTestDraftCheck(args[1],args[2],args[3]);
                    }
                    else if(args[0]=="--self-test-workspace")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestWorkspace(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-source")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestSourceTools(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-database")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestDatabase(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-layout")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestLayout(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-script")
                    {
                        if(args.Length!=3)return 2;
                        window.SelfTestScript(args[1],args[2]);
                    }
                    else if(args[0]=="--self-test-categories")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestCategories(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-histogram")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestHistogram(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-scatter")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestScatter(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-xlsx")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestXlsx(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-overlay")
                    {
                        if(args.Length!=8)return 2;
                        window.SelfTestScienceOverlay(args[1],args[2],args[3],args[4],args[5],args[6],args[7]);
                    }
                    else if(args[0]=="--self-test-mapped-table")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestMapped(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-narrow-figure")
                    {
                        if(args.Length!=8)return 2;
                        window.SelfTestNarrowFigure(args[1],args[2],args[3],args[4],args[5],args[6],args[7]);
                    }
                    else if(args[0]=="--self-test-fiber-svg")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestFiberSvg(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-fiber-png")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestFiberPng(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-fiber-contour")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestFiberContour(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-fiber-heatmap")
                    {
                        if(args.Length!=5)return 2;
                        window.SelfTestFiberHeatmap(args[1],args[2],args[3],args[4]);
                    }
                    else if(args[0]=="--self-test-fiber-surface")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestFiberSurface(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-legacy-science")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestLegacyScience(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-science")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestScience(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-gain")
                    {
                        if(args.Length!=7)return 2;
                        window.SelfTestGain(args[1],args[2],args[3],args[4],args[5],args[6]);
                    }
                    else if(args[0]=="--self-test-source-history")
                    {
                        if(args.Length!=6)return 2;
                        window.SelfTestSourceHistory(args[1],args[2],args[3],args[4],args[5]);
                    }
                    else if(args[0]=="--self-test-appearance")
                    {
                        if(args.Length!=6)return 2;
                        window.SelfTestAppearance(args[1],args[2],args[3],args[4],args[5]);
                    }
                    else if(args[0]=="--self-test-debug")
                    {
                        if(args.Length!=4)return 2;
                        window.SelfTestDebug(args[1],args[2],args[3]);
                    }
                    else if(args[0]=="--self-test-model-library")
                    {
                        if(args.Length!=2)return 2;
                        window.SelfTestModelLibrary(args[1]);
                    }
                    else if(args[0]=="--self-test-draft")
                    {
                        if(args.Length<3) return 2;
                        switch(args[2])
                        {
                            case "write":case "none":case "stale":case "discard":case "invalid-write":
                                if(args.Length!=3)return 2;
                                window.SelfTestDraft(args[1],args[2],null,null);break;
                            case "invalid-recover":
                                if(args.Length!=4)return 2;
                                window.SelfTestDraft(args[1],args[2],args[3],null);break;
                            case "recover":
                                if(args.Length!=5)return 2;
                                window.SelfTestDraft(args[1],args[2],args[3],args[4]);break;
                            default:return 2;
                        }
                    }
                    else if (args[0]=="--self-test-native-canvas")
                    {
                        if(args.Length!=2||!Directory.Exists(args[1]))return 2;
                        window.SelfTestNativeCanvas(args[1]);
                    }
                    else if (args[0]=="--self-test-native-canvas-reopen")
                    {
                        if(args.Length!=4||!Directory.Exists(args[3]))return 2;
                        window.SelfTestNativeCanvasReopen(args[1],args[2],args[3]);
                    }
                    else if (args[0]=="--self-test-native-canvas-live")
                    {
                        if(args.Length!=3||!Directory.Exists(args[2]))return 2;
                        window.SelfTestNativeCanvasLive(args[1],args[2]);
                    }
                    else if (args[0]=="--self-test-native-canvas-duplicate")
                    {
                        if(args.Length!=2||!Directory.Exists(args[1]))return 2;
                        window.SelfTestNativeCanvasDuplicate(args[1]);
                    }
                    else if (args[0]=="--self-test-native-canvas-duplicate-reopen")
                    {
                        if(args.Length!=4||!Directory.Exists(args[3]))return 2;
                        window.SelfTestNativeCanvasDuplicateReopen(args[1],args[2],args[3]);
                    }
                    else if (args[0]=="--measure")
                    {
                        if (args.Length!=2) return 2;
                        window.Measure(args[1]);
                    }
                    else if (args[0]=="--self-test-rc" || args[0]=="--self-test-rc-reopen")
                    {
                        bool reopen=args[0]=="--self-test-rc-reopen";
                        if (args.Length!=(reopen?3:4)) return 2;
                        window.SelfTestRc(args[1],reopen?null:args[2],args[reopen?2:3],reopen);
                    }
                    else
                    {
                        bool reopen = args[0] == "--self-test-reopen";
                        if (args.Length != (reopen ? 2 : 3)) return 2;
                        window.SelfTest(args[1], reopen ? null : args[2], reopen);
                    }
                }
                else if (args.Length == 1) window.Startup(args[0]);
                else if (args.Length > 1) return 2;
                Application.Run(window);
            }
            return ExitCode;
        }
        catch (Exception error)
        {
            if (!test) MessageBox.Show(error.Message, "RUAT Workbench", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 2;
        }
    }
}
