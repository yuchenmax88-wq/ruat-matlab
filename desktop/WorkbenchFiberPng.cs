using System;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

internal sealed partial class Workbench
{
    private sealed class FiberPngRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly ScienceDocument Settings;
        internal readonly long Revision,FiberStyleVersion;
        internal readonly FiberPng Input;
        internal readonly bool Vector;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();

        internal FiberPngRequest(DocumentTab owner,FiberPng input,bool vector=false)
        {Owner=owner;Settings=owner.Science;Revision=owner.Revision;FiberStyleVersion=Settings.SurfaceStyleVersion;Input=input;Vector=vector;}
        public void Dispose(){Stop.Dispose();}
    }

    private FiberPngRequest pendingFiberPng;
    private readonly Button sciencePng=new Button(),scienceSvg=new Button();
    private readonly Button reportPng=new Button(),reportSvg=new Button();
#if RUAT_C1_REPORT_PROBE
    // Only the hidden acceptance harness defines this symbol.
    internal Func<Task> TestBeforeC1ReportPublish;
#endif

    private void InstallCaptureReport(FlowLayoutPanel panel)
    {
        reportPng.Name="CapturedReportPng";reportSvg.Name="CapturedReportSvg";
        ButtonLabel(reportPng,"Raw + smooth PNG…");ButtonLabel(reportSvg,"Raw + smooth SVG…");
        reportPng.Width=151;reportSvg.Width=151;reportPng.Visible=reportSvg.Visible=false;
        panel.Controls.Add(reportPng);panel.Controls.SetChildIndex(reportPng,3);
        panel.Controls.Add(reportSvg);panel.Controls.SetChildIndex(reportSvg,4);
        Translate(reportPng,"Raw + smooth PNG…","原值与平滑 PNG…","Save a report of this archive's original trace and derived marks","保存此归档原始曲线及派生中心");
        Translate(reportSvg,"Raw + smooth SVG…","原值与平滑 SVG…","Save a vector report of this archive and its derived marks","保存此归档及派生中心的矢量报告");
        reportPng.Click+=async(o,e)=>await ChooseFiberPng(false,false,true);
        reportSvg.Click+=async(o,e)=>await ChooseFiberPng(true,false,true);
    }

    private bool CanExportCaptureReport(DocumentTab doc)
    {
        return !busy&&!Disposing&&!IsDisposed&&doc==Active&&doc.Archive!=null&&archiveStop==null&&pendingScience==null&&
            pendingFiberPng==null&&pendingScatter==null&&pendingHistogram==null&&HasProcessingMarkers(doc);
    }

    private FiberPng FreezeCaptureReport(DocumentTab doc)
    {
        if(!CanExportCaptureReport(doc))throw new InvalidOperationException("No current rendered archive smoothing report.");
        var cfg=doc.Science;
        return new FiberPng(cfg.View,cfg.Channel,cfg.Observation,false,null,appearance.Chinese,
            new CapturedFiberReport(cfg.View,cfg.Channel,cfg.Processing));
    }

    private bool CanSaveFigure(FiberPngRequest request)
    {
        return request.Input.Report!=null?CanExportCaptureReport(request.Owner):CanExportFiberPng(request.Owner,request.Input.Scatter!=null);
    }

    private void RefreshCaptureReportControls(DocumentTab doc)
    {
        reportPng.Visible=reportSvg.Visible=HasProcessingMarkers(doc);
        reportPng.Enabled=reportSvg.Enabled=CanExportCaptureReport(doc);
    }

    private bool CanExportFiberPng(DocumentTab doc,bool scatter=false)
    {
        if(Disposing||IsDisposed||resultPages==null||doc!=Active||busy||pendingScience!=null||
            pendingScatter!=null||pendingHistogram!=null||pendingFiberPng!=null)return false;
        var cfg=doc.Science;
        if(scatter)return resultPages.SelectedTab==scatterPage&&cfg.Scatter.View!=null&&cfg.Scatter.View==scatterPlot.View;
        return resultPages.SelectedTab==sciencePage&&cfg.View!=null&&!cfg.LogY&&!HasProcessingMarkers(doc)&&!OriginalDerivedVisible(doc)&&
            (!ScienceIndependentActive(doc)||HasExportableDualAxis(doc))&&!ScienceSurfacePreviewOnly(cfg);
    }

    private FiberPng FreezeFiberPng(DocumentTab doc,bool scatter=false)
    {
        var cfg=doc.Science;
        if(scatter)return new FiberPng(new ScatterFigure(cfg.Scatter.View,cfg.Scatter.Selected,appearance.Chinese));
        if(ScienceSurfacePreviewOnly(cfg)||HasProcessingMarkers(doc)||OriginalDerivedVisible(doc))
            throw new InvalidOperationException("This 3D view or derived analysis is preview-only.");
        if(ScienceIndependentActive(doc))return FreezeDualAxis(doc);
        if(ScienceOverlayActive(doc))return new FiberPng(new OverlayPlotExport(cfg.Overlay,cfg.OverlayPoint,appearance.Chinese));
        return new FiberPng(cfg.View,cfg.Channel,cfg.View.Legacy!=null?cfg.Observation:sciencePlot.NarrowPoint,
            ScienceSurfaceActive(cfg),cfg.Camera,appearance.Chinese);
    }

    private bool MatchesFiberPng(FiberPngRequest request)
    {
        if(Disposing||IsDisposed||request.Stop.IsCancellationRequested||busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||
            resultPages.SelectedTab!=FigurePage(request.Input)||request.Owner!=Active||
            request.Revision!=request.Owner.Revision||
            (request.Owner!=emptyDocument&&!documents.Contains(request.Owner))||
            request.Owner.Science!=request.Settings)return false;
        var settings=request.Settings;var input=request.Input;
        if(input.Report!=null)return archiveStop==null&&request.Owner.Archive!=null&&HasProcessingMarkers(request.Owner)&&
            settings.Processing==input.Report.Analysis&&settings.View==input.Report.View&&settings.Channel==input.Channel&&
            settings.Observation==input.Observation&&settings.SurfaceStyleVersion==request.FiberStyleVersion&&
            request.Owner.Archive.FigureCaptureDigest==input.Report.Analysis.Capture&&input.Chinese==appearance.Chinese;
        if(input.Scatter!=null)
            return input.Scatter.View==settings.Scatter.View&&input.Scatter.View==scatterPlot.View&&
                input.Scatter.Frame.Selection==settings.Scatter.Selected&&input.Chinese==appearance.Chinese;
        if(input.DualAxis!=null)return MatchesDualAxis(request.Owner,input.DualAxis);
        if(ScienceIndependentActive(request.Owner)||ScienceSurfacePreviewOnly(settings)||HasProcessingMarkers(request.Owner)||OriginalDerivedVisible(request.Owner))return false;
        if(ScienceOverlayActive(request.Owner))
            return input.Overlay!=null&&input.Overlay.Plan==settings.Overlay&&input.Overlay.Selection==settings.OverlayPoint&&
                input.Chinese==appearance.Chinese;
        if(input.Overlay!=null||settings.LogY||input.IsLegacy&&request.FiberStyleVersion!=settings.SurfaceStyleVersion)return false;
        return input.View==settings.View&&input.Channel==settings.Channel&&
            input.Observation==(input.IsLegacy?settings.Observation:sciencePlot.NarrowPoint)&&
            input.Is3D==ScienceSurfaceActive(settings)&&input.Chinese==appearance.Chinese&&
            (!input.Is3D||input.Camera.Azimuth==settings.Camera.Azimuth&&input.Camera.Elevation==settings.Camera.Elevation&&
                input.Camera.Zoom==settings.Camera.Zoom);
    }

    private void CancelFiberPng()
    {
        if(pendingFiberPng!=null&&!pendingFiberPng.Stop.IsCancellationRequested)
        {
            pendingFiberPng.Stop.Cancel();
            if(pendingFiberPng.Input.Scatter!=null)scatterCancel.Enabled=false;else scienceCancel.Enabled=false;
        }
    }

    private TabPage FigurePage(FiberPng input){return input.Scatter!=null?scatterPage:sciencePage;}

    private void FigureNote(FiberPngRequest request,string note)
    {
        if(request.Input.Scatter==null){ScienceNote(request.Owner,note);return;}
        request.Settings.Scatter.Note=note;
        if(!Disposing&&!IsDisposed&&request.Owner==Active&&request.Owner.Science==request.Settings)DescribeScatter(request.Owner);
    }

    private async Task ChooseFiberPng(bool vector=false,bool scatter=false,bool report=false)
    {
        var doc=Active;
        if(report?!CanExportCaptureReport(doc):!CanExportFiberPng(doc,scatter))return;
        using(var request=new FiberPngRequest(doc,report?FreezeCaptureReport(doc):FreezeFiberPng(doc,scatter),vector))
        using(var dialog=new SaveFileDialog{Title=vector?Caption("Save a NEW vector SVG","另存为新矢量 SVG"):
            Caption("Save a NEW PNG (2400 × 1600)","另存为新 PNG（2400 × 1600）"),
            AddExtension=true,DefaultExt=vector?"svg":"png",CheckPathExists=true,ValidateNames=true,OverwritePrompt=false,
            FileName=(report?"fiber-raw-plus-smooth":scatter?"xy-scatter":request.Input.DualAxis!=null?"csv-dual-y":request.Input.Overlay!=null?"csv-overlay":request.Input.Is3D?"fiber-surface":request.Input.IsLegacy?"fiber-trace":request.Input.View.Workbook!=null?"xlsx-trace":"csv-trace")+(vector?".svg":".png"),
            Filter=vector?Caption("SVG image (*.svg)|*.svg","SVG 图像 (*.svg)|*.svg"):Caption("PNG image (*.png)|*.png","PNG 图像 (*.png)|*.png")})
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK||
                !CanSaveFigure(request)||!MatchesFiberPng(request))return;
            await SaveFiberPng(request,dialog.FileName);
        }
    }

    private async Task<bool> SaveFiberPng(FiberPngRequest request,string file)
    {
        bool scatter=request.Input.Scatter!=null;
        if(!CanSaveFigure(request)||!MatchesFiberPng(request))return false;
        var doc=request.Owner;
        string format=request.Vector?"SVG":"PNG";
        try{file=FiberPng.NewPath(file,request.Vector);}
        catch(Exception error)
        {
            FigureNote(request,Caption(format+" was not saved: ","未保存 "+format+"：")+error.GetBaseException().Message);
            return false;
        }
        pendingFiberPng=request;
        string working=request.Vector?Caption("Drawing vector SVG from the displayed snapshot…","正在从当前快照绘制矢量 SVG…"):
            Caption("Rendering a 2400 × 1600 PNG from the displayed snapshot…",
            "正在从当前快照生成 2400 × 1600 PNG…");
        FigureNote(request,working);RefreshScienceControls();
        try
        {
            var bytes=await Task.Run(()=>request.Vector?new FiberSvg(request.Input).Render(request.Stop.Token):
                request.Input.Render(request.Stop.Token),request.Stop.Token);
            // Resume on the UI thread. A vanished/edited/tab-switched snapshot
            // cannot publish, and the short final move cannot race a UI event.
#if RUAT_C1_REPORT_PROBE
            var gate=TestBeforeC1ReportPublish;
            if(request.Input.Report!=null&&gate!=null)await gate();
#endif
            if(pendingFiberPng!=request||!MatchesFiberPng(request))return false;
            FiberPng.SaveNew(file,bytes,request.Stop.Token,request.Vector);
            FigureNote(request,Caption("Saved "+format+" (with source metadata): ","已保存 "+format+"（内含来源信息）：")+Path.GetFileName(file));
            return true;
        }
        catch(OperationCanceledException){return false;}
        catch(Exception error)
        {
            if(MatchesFiberPng(request))FigureNote(request,Caption(format+" was not saved: ","未保存 "+format+"：")+error.GetBaseException().Message);
            return false;
        }
        finally
        {
            if(pendingFiberPng==request)pendingFiberPng=null;
            if(!Disposing&&!IsDisposed)
            {
                if(doc.Science==request.Settings&&(scatter?doc.Science.Scatter.Note:doc.Science.Note)==working)
                    FigureNote(request,Caption(format+" export canceled; no output was created.",
                        format+" 导出已取消，未生成文件。"));
                RefreshScienceControls();
            }
        }
    }
}
