using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private readonly Button modelLibraryButton=new Button();

    private void InstallModelLibrary(FlowLayoutPanel toolbar)
    {
        ButtonLabel(modelLibraryButton,"Model Library…");
        modelLibraryButton.Width=117;
        modelLibraryButton.AccessibleName="Model Library / 模型库";
        toolbar.Controls.Add(modelLibraryButton);
        modelLibraryButton.Click+=async (o,e)=>await Ui(OpenLibraryDialog);
    }

    protected override bool ProcessCmdKey(ref Message msg,Keys keys)
    {
        if(HandleCanvasHistoryKey(keys)||HandleSourceHistoryKey(keys)||HandleSourceToolKey(keys)||HandleDraftCheckKey(keys)||HandleWorkspaceKey(keys)||HandleAppearanceKey(keys))return true;
        if(keys==(Keys.Control|Keys.L)&&modelLibraryButton.Enabled)
        {
            modelLibraryButton.PerformClick();
            return true;
        }
        if(keys==(Keys.Control|Keys.W)&&closeTabButton.Enabled)
        {
            closeTabButton.PerformClick();return true;
        }
        if(keys==(Keys.Control|Keys.Tab)||keys==(Keys.Control|Keys.Shift|Keys.Tab))
        {
            SwitchDocument((keys&Keys.Shift)==Keys.Shift?-1:1);return true;
        }
        return base.ProcessCmdKey(ref msg,keys);
    }

    private async Task OpenLibraryDialog()
    {
        BuiltInModel template;
        using(var library=new ModelLibraryForm(ModelLibrary.Load()))
        {
            if(library.ShowDialog(this)!=DialogResult.OK)return;
            template=library.SelectedModel;
        }
        using(var choose=new SaveFileDialog
        {
            Filter="RUAT engineering project|*.ruaw",DefaultExt="ruaw",AddExtension=true,
            OverwritePrompt=false,Title="Save a new editable copy — "+template.Chinese,
            FileName=template.Id+".ruaw"
        })
        {
            if(choose.ShowDialog(this)!=DialogResult.OK)return;
            await SaveAndOpenLibraryCopy(template,choose.FileName);
        }
    }

    private async Task SaveAndOpenLibraryCopy(BuiltInModel template,string outputPath)
    {
        CheckDocumentBudget(null,0);
        var result=await engine.Request(new[]{"session-save",outputPath},template.Envelope());
        if(result.Code!=0)throw new InvalidDataException(result.Text.Trim());
        await OpenProject(outputPath,null,false);
        state.Text="Opened a new library copy. Source: "+template.SourcePath+". Run to check its result.";
    }

    internal void SelfTestModelLibrary(string outputRoot)
    {
        ShowInTaskbar=false;Opacity=0;
        Shown+=async (o,e)=>
        {
            int code=2;
            try
            {
                if(current!=null||!modelLibraryButton.Enabled||!Directory.Exists(outputRoot))
                    throw new InvalidDataException("The model library test needs an empty editor and an isolated output directory.");
                var lib=ModelLibrary.Load();
                if(lib.Count!=9||lib.Search("ＭＯＴＯＲ 扰动").Length!=1||lib.Search("不存在").Length!=0)
                    throw new InvalidDataException("Bundled catalog or bilingual search is incomplete.");
                foreach(var template in lib.Models)
                {
                    var result=await engine.Request(new[]{"session-run"},template.Envelope());
                    if(result.Code!=(template.Evidence=="authored"?0:3))
                        throw new InvalidDataException("Packaged example could not be run: "+template.Id+" "+result.Text);
                    var report=JsonView.Parse(result.Text);
                    if((string)JsonView.Map(report["reference"])["status"]!="unchecked")
                        throw new InvalidDataException("The library manufactured a checked reference.");
                }
                var m=lib.Search("无状态 gain")[0];
                bool digestRefused=false;
                try{BuiltInModel.Wrap(m.File,m.Digest,"ruat-graph 1\n# an unrecorded edit\n");}
                catch(InvalidDataException){digestRefused=true;}
                if(!digestRefused)throw new InvalidDataException("A changed sample looks like its pinned source.");
                // Portability test: keyboard selection must be deliberate
                // both without scaling and with a 150% synthetic layout scale.
                var selected=ChooseForSmoke(lib,"无状态 gain","minimal",1.0F);
                if(current!=null)throw new InvalidDataException("Selecting a model changed the editor without saving.");
                string graph=Path.Combine(outputRoot,"gain copy.ruaw");
                await SaveAndOpenLibraryCopy(selected,graph);
                var computed=await RunProject(Path.Combine(outputRoot,"gain native"));
                if(GraphValue(computed)!=6.0||(string)computed["status"]!="unchecked")
                    throw new InvalidDataException("Initial graph copy has the wrong result or reference status.");
                byte[] frozen=File.ReadAllBytes(graph);
                var rc=ChooseForSmoke(lib,"版本锁定 rc","locked-rc",1.5F);
                bool collision=false;
                try{await SaveAndOpenLibraryCopy(rc,graph);}
                catch(InvalidDataException){collision=true;}
                if(!collision||!System.Linq.Enumerable.SequenceEqual(frozen,File.ReadAllBytes(graph))||current!=graph)
                    throw new InvalidDataException("A library target collision replaced a project or changed the editor.");
                string locked=Path.Combine(outputRoot,"RC 低通 library.ruaw");
                await SaveAndOpenLibraryCopy(rc,locked);
                string samples=Path.Combine(outputRoot,"RC native");
                var resultRC=await RunProject(samples);
                CheckRcCsv(samples,5.0);
                if((string)resultRC["point_checks"]!="pass"||!bindings.Nodes[0].Nodes[1].Text.Contains("V5@1")||
                    !source.Text.Contains("ruat-workspace 1")||!source.Text.Contains("resistances"))
                    throw new InvalidDataException("Library RC copy lost its authored point checks or locked assets.");
                code=0;
            }
            catch(Exception ex){Console.Error.WriteLine(ex);}
            finally{Program.ExitCode=code;Close();}
        };
    }

    private BuiltInModel ChooseForSmoke(ModelLibrary library,string query,string id,float scale)
    {
        using(var dialog=new ModelLibraryForm(library))
        {
            dialog.Opacity=0;
            Exception problem=null;
            dialog.Shown+=(sender,e)=>
            {
                try{dialog.SmokeChoose(query,id,scale);}
                catch(Exception ex){problem=ex;dialog.Close();}
            };
            var selected=dialog.ShowDialog(this);
            if(problem!=null)throw new InvalidDataException("Library keyboard/layout smoke test failed.",problem);
            if(selected!=DialogResult.OK||dialog.SelectedModel==null)throw new InvalidDataException("No copy selected.");
            return dialog.SelectedModel;
        }
    }
}
