using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using RuAT.Xlsx;

internal sealed partial class Workbench
{
    private sealed class ScienceDocument
    {
        internal SciencePreview View,ProcessingSource;
        internal CaptureProcessingFrame Processing;
        internal SeriesInputSnapshot OriginalInput;
        internal OriginalSeriesFrame OriginalResult;
        internal CommittedCsv CsvRefresh;
        internal readonly ScatterDocument Scatter=new ScatterDocument();
        internal readonly HistogramDocument Histogram=new HistogramDocument();
        internal readonly CategoryDocument Category=new CategoryDocument();
        internal readonly FiberHeatDocument Heat=new FiberHeatDocument();
        internal readonly FiberContourDocument Contour=new FiberContourDocument();
        internal string ChosenFile,Note,Start="",End="";
        internal int Bins=128,Channel,Observation=-1;
        internal LegacyFiberOptions ChosenLegacy;
        internal MappedTableOptions ChosenMapped;
        internal WorkbookPlotOptions ChosenXlsx;
        internal bool SurfaceMode,LogY,LogRefused;
        internal FiberDrawMode SurfaceStyle;
        internal long SurfaceStyleVersion;
        internal ScienceOverlayPlan Overlay;
        internal IndependentSciencePlan Independent;
        internal int OverlayPoint=-1;
        internal long OverlayRevision;
        internal readonly FiberSurfaceCamera Camera=new FiberSurfaceCamera();
    }

    private sealed class ScienceRequest:IDisposable
    {
        internal readonly DocumentTab Owner;
        internal readonly long Revision;
        internal readonly string File,Start,End,Loading;
        internal readonly int Bins;
        internal readonly bool Xlsx;
        internal readonly CancellationTokenSource Stop=new CancellationTokenSource();

        internal ScienceRequest(DocumentTab owner,string path,string loading,bool xlsx=false)
        {
            Owner=owner;Revision=owner.Revision;File=path;Loading=loading;Xlsx=xlsx;
            var settings=owner.Science;
            Start=settings.Start;End=settings.End;Bins=settings.Bins;
        }
        public void Dispose(){Stop.Dispose();}
    }

    private TabPage sciencePage;
    private ScienceRequest pendingScience;
    private bool presentingScience;
    private readonly SciencePlotPanel sciencePlot=new SciencePlotPanel();
    private readonly FiberSurfacePanel scienceSurface=new FiberSurfacePanel();
    private readonly Button scienceOpen=new Button(),scienceChoose=new Button(),scienceReload=new Button(),scienceCancel=new Button();
    private readonly ComboBox scienceChannel=new ComboBox(),scienceObservation=new ComboBox(),scienceFiberStyle=new ComboBox();
    private bool presentingFiberStyle;
    private readonly Button scienceLegacy=new Button(),scienceMapped=new Button(),scienceMode=new Button();
    private readonly TextBox scienceStart=new TextBox(),scienceEnd=new TextBox(),scienceStatus=new TextBox(),scienceCursor=new TextBox();
    private readonly Label scienceStartLabel=new Label(),scienceEndLabel=new Label(),scienceBinsLabel=new Label(),scienceObservationLabel=new Label();
    private readonly NumericUpDown scienceBins=new NumericUpDown();
    private readonly Button scienceLogY=new Button();

    private static bool HasLogControl(ScienceDocument settings)
    {
        var view=settings.View;
        return view!=null&&view.Legacy==null&&view.Mapping==null&&view.Workbook==null&&
            settings.Channel>=0&&settings.Channel<view.Series.Count;
    }

    private void SetScienceLogY()
    {
        var doc=Active;var cfg=doc.Science;
        if(resultPages.SelectedTab!=sciencePage||busy||pendingScience!=null||
            !HasLogControl(cfg)||ScienceCompareActive(doc))return;
        bool reject=!cfg.LogY&&!SciencePlotPanel.PositiveWindow(cfg.View.Series[cfg.Channel]);
        if(!reject)
        {
            CancelFiberPng();
            cfg.LogY=!cfg.LogY;
        }
        cfg.LogRefused=reject;
        PresentScienceSurface(doc);RefreshScienceControls();ScienceDescription(doc);
    }

    private void BindScienceLogControl(DocumentTab doc)
    {
        var cfg=doc.Science;
        bool visible=HasLogControl(cfg)&&!ScienceCompareActive(doc);
        scienceLogY.Visible=visible;
        scienceLogY.Text=cfg.LogY?Caption("Linear Y","线性 Y"):Caption("Log Y","对数 Y");
        scienceLogY.AccessibleName=cfg.LogY?Caption("Switch to linear Y","切回线性 Y 轴"):
            Caption("Preview log10 Y for a positive time window","对数 Y 预览：窗口内有效值必须全部为正数");
    }

    private void InstallScience(TabControl tabs,FlowLayoutPanel toolbar)
    {
        sciencePage=new TabPage("CSV plot");
        SetupScienceOverlay();SetupScienceWorkbook();SetupScatterShortcut();SetupHistogramShortcut();SetupCategoryShortcut();SetupHeatShortcut();
        var commands=new FlowLayoutPanel{Dock=DockStyle.Top,Height=39,Padding=new Padding(3),WrapContents=false,AutoScroll=true};
        ButtonLabel(scienceChoose,"Choose CSV…");
        ButtonLabel(scienceLegacy,"Legacy fiber…");scienceLegacy.Width=105;
        ButtonLabel(scienceMapped,"Map columns…");scienceMapped.Width=103;
        ButtonLabel(scienceMode,"3D view");scienceMode.Width=73;
        ButtonLabel(sciencePng,"PNG…");sciencePng.Width=72;
        ButtonLabel(scienceSvg,"SVG…");scienceSvg.Width=72;
        ButtonLabel(scienceReload,"Read / replot");ButtonLabel(scienceCancel,"Cancel");scienceCancel.Width=70;
        scienceChannel.DropDownStyle=ComboBoxStyle.DropDownList;scienceChannel.Width=190;
        scienceChannel.Margin=new Padding(3,6,3,3);
        commands.Controls.AddRange(new Control[]{scienceChoose,scienceMapped,scienceWorkbook,scienceScatter,scienceHistogram,scienceCategory,scienceLegacy,scienceReload,scienceCancel,scienceMode,scienceHeat,scienceOverlay,scienceSingle,sciencePng,scienceSvg,scienceChannel});
        InstallArchiveCommands(commands);
        InstallCaptureProcessing(commands);
        InstallOriginalSeries(commands);
        InstallCsvRefresh(commands);
        InstallCaptureReport(commands);
        InstallCsvWatch(commands);
        var limits=new FlowLayoutPanel{Dock=DockStyle.Top,Height=36,Padding=new Padding(3),WrapContents=false,AutoScroll=true};
        foreach(var label in new[]{scienceStartLabel,scienceEndLabel,scienceBinsLabel,scienceObservationLabel}){label.AutoSize=true;label.Margin=new Padding(4,7,0,0);}
        foreach(var box in new[]{scienceStart,scienceEnd}){box.Width=119;box.MaxLength=48;box.Margin=new Padding(3,4,3,3);}
        scienceBins.Minimum=1;scienceBins.Maximum=256;scienceBins.Value=128;scienceBins.Width=57;scienceBins.Margin=new Padding(3,4,3,3);
        scienceObservation.DropDownStyle=ComboBoxStyle.DropDownList;scienceObservation.Width=405;
        scienceObservation.Margin=new Padding(3,5,3,0);
        ButtonLabel(scienceLogY,"Log Y");scienceLogY.Width=89;scienceLogY.Height=25;
                scienceLogY.Margin=new Padding(3,1,3,1);scienceLogY.Click+=(s,e)=>{CancelRefresh(Active);SetScienceLogY();};
        scienceFiberStyle.DropDownStyle=ComboBoxStyle.DropDownList;
        scienceFiberStyle.Width=134;scienceFiberStyle.Margin=new Padding(3,5,3,0);scienceFiberStyle.Visible=false;
        limits.Controls.AddRange(new Control[]{scienceStartLabel,scienceStart,scienceEndLabel,scienceEnd,scienceBinsLabel,scienceBins,scienceLogY,
            scienceFiberStyle,scienceObservationLabel,scienceObservation});

        scienceCursor.Dock=DockStyle.Bottom;scienceCursor.ReadOnly=true;
        ConfigureText(scienceStatus,true);scienceStatus.Dock=DockStyle.Bottom;scienceStatus.Height=45;
        scienceStatus.WordWrap=true;scienceStatus.ScrollBars=ScrollBars.Vertical;
        scienceSurface.Visible=false;
        sciencePage.Controls.Add(scienceSurface);sciencePage.Controls.Add(sciencePlot);sciencePage.Controls.Add(overlayPlot);
        sciencePage.Controls.Add(independentPlot);
        sciencePage.Controls.Add(scienceStatus);sciencePage.Controls.Add(scienceCursor);
        sciencePage.Controls.Add(limits);sciencePage.Controls.Add(commands);
        tabs.TabPages.Add(sciencePage);
        tabs.Selecting+=(o,e)=>{if(Active.Archive!=null&&ArchiveAuxiliaryPage(e.TabPage))e.Cancel=true;};
        tabs.SelectedIndexChanged+=(o,e)=>{
            ArchiveResultChanged();
            if(resultPages.SelectedTab!=sciencePage){CancelOriginalSeries(null,false);CancelRefresh(null);}
            if(pendingFiberPng!=null&&tabs.SelectedTab!=FigurePage(pendingFiberPng.Input))CancelFiberPng();
            if(tabs.SelectedTab!=sciencePage&&pendingScience!=null&&(pendingScience.Xlsx||tabs.SelectedTab==heatPage||tabs.SelectedTab==contourPage))pendingScience.Stop.Cancel();
            RefreshScienceDock(Active);
            RefreshScienceControls();
        };

        ButtonLabel(scienceOpen,"CSV plot…");scienceOpen.Width=90;
        toolbar.Controls.Add(scienceOpen);toolbar.Controls.SetChildIndex(scienceOpen,3);
        scienceOpen.Click+=async(s,e)=>await ChooseScienceFile();
        scienceChoose.Click+=async(s,e)=>await ChooseScienceFile();
        scienceLegacy.Click+=async(s,e)=>await ChooseLegacyScienceFile();
        scienceMapped.Click+=async(s,e)=>await ChooseMappedScienceFile();
        scienceReload.Click+=async(s,e)=>{
            if(Active.Archive!=null){await Ui(ReplayScienceArchive,true);return;}
            await LoadScienceFile(Active.Science.ChosenFile,Active.Science.ChosenLegacy,Active.Science.ChosenMapped,Active.Science.ChosenXlsx);
        };
        scienceCancel.Click+=(s,e)=>{
            if(archiveReader==Active)CancelArchiveRead();
            CancelOriginalSeries(Active,false);
            CancelRefresh(Active);
            if(pendingScience!=null&&pendingScience.Owner==Active)pendingScience.Stop.Cancel();
            if(pendingFiberPng!=null&&pendingFiberPng.Owner==Active)CancelFiberPng();
        };
        sciencePng.Click+=async(s,e)=>await ChooseFiberPng();
        scienceSvg.Click+=async(s,e)=>await ChooseFiberPng(true);
        scienceMode.Click+=(s,e)=>{
            var doc=Active;var settings=doc.Science;
            if(!FiberSurfaceScene.Supports(settings.View))return;
            CancelFiberPng();settings.SurfaceMode=!settings.SurfaceMode;settings.SurfaceStyleVersion++;
            PresentScienceSurface(doc);ScienceDescription(doc);RefreshScienceControls();
            if(settings.SurfaceMode)scienceSurface.Focus();else sciencePlot.Focus();
        };
        scienceFiberStyle.SelectedIndexChanged+=(s,e)=>{
            if(presentingFiberStyle)return;
            var doc=Active;var cfg=doc.Science;
            if(resultPages.SelectedTab!=sciencePage||!ScienceSurfaceActive(cfg)||busy||pendingScience!=null||
                scienceFiberStyle.SelectedIndex<0)return;
            CancelFiberPng();
            cfg.SurfaceStyle=(FiberDrawMode)scienceFiberStyle.SelectedIndex;cfg.SurfaceStyleVersion++;
            PresentScienceSurface(doc);ScienceDescription(doc);RefreshScienceControls();
        };
        scienceSurface.Picked+=(sensor,observation)=>PickScienceSurface(sensor,observation);
        scienceSurface.ViewChanged+=CancelFiberPng;
        sciencePlot.NarrowPointChanged+=CancelFiberPng;
        scienceChannel.SelectedIndexChanged+=(s,e)=>{
            if(presentingScience)return;
            var settings=Active.Science;
            CancelFiberPng();InvalidateCaptureProcessing(Active);CancelOriginalSeries(Active,true);CancelRefresh(Active);settings.Channel=scienceChannel.SelectedIndex;
            settings.LogY=settings.LogRefused=false;
            sciencePlot.SetChannel(settings.View,settings.Channel);
            sciencePlot.ShowLegacyObservation(settings.Observation);
            PresentScienceSurface(Active);
            RefreshScienceControls();ScienceDescription(Active);
        };
        scienceStart.TextChanged+=(s,e)=>{if(!presentingScience){CancelRefresh(Active);Active.Science.Start=scienceStart.Text;}};
        scienceEnd.TextChanged+=(s,e)=>{if(!presentingScience){CancelRefresh(Active);Active.Science.End=scienceEnd.Text;}};
        scienceBins.ValueChanged+=(s,e)=>{if(!presentingScience){CancelRefresh(Active);Active.Science.Bins=(int)scienceBins.Value;}};
        sciencePlot.PointChanged+=text=>{
            if(!ScienceSurfaceActive(Active.Science)&&!ScienceCompareActive(Active))scienceCursor.Text=String.IsNullOrEmpty(text)?ScienceLegend():text;
        };
        scienceObservation.SelectedIndexChanged+=(s,e)=>{
            if(presentingScience)return;
            CancelFiberPng();Active.Science.Observation=scienceObservation.SelectedIndex;
            sciencePlot.ShowLegacyObservation(scienceObservation.SelectedIndex);
            PresentScienceSurface(Active);
        };
        sciencePlot.LegacyObservationChanged+=index=>{
            if(presentingScience)return;
            if(Active.Science.Observation!=index)CancelFiberPng();
            Active.Science.Observation=index;
            if(index<scienceObservation.Items.Count&&index!=scienceObservation.SelectedIndex)
            {
                presentingScience=true;
                try{scienceObservation.SelectedIndex=index;}
                finally{presentingScience=false;}
            }
        };
        Disposed+=(s,e)=>{if(pendingScience!=null)pendingScience.Stop.Cancel();if(pendingFiberPng!=null)pendingFiberPng.Stop.Cancel();};

        Translate(sciencePage,"CSV plot","CSV 绘图");
        Translate(scienceOpen,"CSV plot…","CSV 绘图…","Open a local CSV time series","打开本机 CSV 时序");
        Translate(scienceChoose,"Choose CSV…","选择 CSV…");
        Translate(scienceLegacy,"Legacy fiber…","旧光纤宽表…");
        Translate(scienceMapped,"Map columns…","映射列…","Explicitly map columns in a CSV, TSV, or TXT file",
            "显式指定 CSV、TSV 或 TXT 的时间列与读数列");
        Translate(scienceObservationLabel,"Observation:","测次：");
        TranslateAccessible(scienceFiberStyle,"Optical fiber 3D geometry style","光纤三维几何样式");
        TranslateAccessible(scienceObservation,"Select the original observation, including missing values","选择原始测次，包括缺测");
        Translate(scienceReload,"Read / replot","读取 / 重绘");
        Translate(scienceCancel,"Cancel","取消");
        Translate(sciencePng,"PNG…","导出 PNG…","Save the displayed CSV plot to a new 2400 × 1600 PNG with source metadata",
            "把当前 CSV 图保存为新的 2400 × 1600 PNG，内含来源数据");
        Translate(scienceSvg,"SVG…","导出 SVG…","Save a new self-contained vector SVG with source metadata",
            "保存为新的独立矢量 SVG，内含来源数据");
        Translate(scienceStartLabel,"From:","开始：");Translate(scienceEndLabel,"To:","结束：");Translate(scienceBinsLabel,"Bins:","分箱：");
        TranslateAccessible(scienceStart,"Window start in seconds or explicit-zone timestamp; both limits blank for auto range",
            "起始秒数或带时区时间；起止均留空时取全范围");
        TranslateAccessible(scienceEnd,"Window end in seconds or explicit-zone timestamp; both limits blank for auto range",
            "结束秒数或带时区时间；起止均留空时取全范围");
        TranslateAccessible(scienceBins,"Number of time bins, one to 256","时间分箱数，1 至 256");
        TranslateAccessible(scienceChannel,"Select an actual CSV measurement channel","选择实际的 CSV 测量通道");
        TranslateAccessible(scienceStatus,"Source file and status of the displayed immutable CSV snapshot","当前只读 CSV 快照的源文件与状态");
        TranslateAccessible(scienceCursor,"Actual displayed sample time, value and provenance","实际显示采样的时刻、读数与来源");
        PresentScience(Active);
    }

    private async Task ChooseScienceFile()
    {
        if(busy||pendingScience!=null)return;
        using(var dialog=new OpenFileDialog{Title=Caption("Open a local time-series CSV","打开本机时序 CSV"),
            Filter=Caption("Time-series CSV (*.csv)|*.csv","时序 CSV (*.csv)|*.csv"),CheckFileExists=true,Multiselect=false})
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK)return;
            RevealResultDock();
            resultPages.SelectedTab=sciencePage;
            await LoadScienceFile(dialog.FileName);
        }
    }

    private async Task ChooseLegacyScienceFile()
    {
        if(busy||pendingScience!=null)return;
        var settings=Active.Science;
        using(var dialog=new LegacyFiberDialog(appearance.Chinese,settings.ChosenLegacy==null?null:settings.ChosenFile,settings.ChosenLegacy))
        {
            if(dialog.ShowDialog(this)!=DialogResult.OK)return;
            RevealResultDock();resultPages.SelectedTab=sciencePage;
            await LoadScienceFile(dialog.FileName,dialog.Options);
        }
    }

    private static void RequireScienceReply(DriverResult reply)
    {
        if(reply.Code==0)return;
        string message;
        try{message=(string)JsonView.Parse(reply.Text)["message"];}
        catch(Exception){message=reply.Text;}
        throw new InvalidDataException(message);
    }

    private async Task<MappedColumns> InspectMappedColumns(string file,string delimiter,bool header,CancellationToken token)
    {
        string path=LocalScienceFile(file,true);
        var args=new[]{"science-columns",path,delimiter,header?"header":"no-header"};
        var reply=await engine.Request(args,null,token);
        RequireScienceReply(reply);
        return new MappedColumns(JsonView.Parse(reply.Text));
    }

    private async Task ChooseMappedScienceFile()
    {
        if(busy||pendingScience!=null)return;
        var doc=Active;var settings=doc.Science;long revision=doc.Revision;
        var old=settings.ChosenMapped;
        using(var selector=new MappedTableDialog(appearance.Chinese,old==null?null:settings.ChosenFile,old,InspectMappedColumns))
        {
            if(selector.ShowDialog(this)!=DialogResult.OK||doc!=Active||doc.Science!=settings||doc.Revision!=revision)return;
            RevealResultDock();resultPages.SelectedTab=sciencePage;
            await LoadScienceFile(selector.FileName,null,selector.Options);
        }
    }

    private static bool ScienceSurfaceActive(ScienceDocument settings)
    {
        return settings.SurfaceMode&&FiberSurfaceScene.Supports(settings.View);
    }

    private static bool ScienceSurfacePreviewOnly(ScienceDocument settings)
    {return ScienceSurfaceActive(settings)&&settings.SurfaceStyle!=FiberDrawMode.Surface;}

    private string FiberStyleName(FiberDrawMode mode)
    {
        if(mode==FiberDrawMode.Curve)return Caption("3D curve","三维曲线");
        if(mode==FiberDrawMode.Scatter)return Caption("3D scatter","三维散点");
        if(mode==FiberDrawMode.Wireframe)return Caption("3D wireframe","三维网格");
        return Caption("3D surface","三维曲面");
    }

    private void ShowFiberStyle(ScienceDocument settings,bool visible)
    {
        presentingFiberStyle=true;
        try
        {
            string surface=FiberStyleName(FiberDrawMode.Surface);
            if(visible&&(scienceFiberStyle.Items.Count==0||!Object.Equals(scienceFiberStyle.Items[0],surface)))
            {
                scienceFiberStyle.Items.Clear();
                foreach(var mode in new[]{FiberDrawMode.Surface,FiberDrawMode.Curve,FiberDrawMode.Scatter,FiberDrawMode.Wireframe})
                    scienceFiberStyle.Items.Add(FiberStyleName(mode));
            }
            if(visible)scienceFiberStyle.SelectedIndex=(int)settings.SurfaceStyle;
            scienceFiberStyle.Visible=visible;
        }
        finally{presentingFiberStyle=false;}
    }

    private void RefreshScienceDock(DocumentTab doc)
    {
        if(doc!=Active||resultPages==null)return;
        var page=resultPages.SelectedTab;
        var settings=doc.Science;
        // The 2D archive chart reuses transient plot focus. This changes no
        // persisted preference and leaves manual splitters under user control.
        bool typedArchive=doc.Archive!=null&&settings.View!=null&&settings.View.Legacy!=null;
        FocusSurfaceDock(page==scatterPage||page==histogramPage||page==categoryPage||page==heatPage||
            page==contourPage||page==sciencePage&&(typedArchive||ScienceSurfaceActive(settings)||
                ScienceCompareActive(doc)||settings.LogY));
    }

    private void PresentScienceSurface(DocumentTab doc)
    {
        if(doc!=Active)return;
        var settings=doc.Science;
        var view=settings.View;
        bool available=FiberSurfaceScene.Supports(view),visible=ScienceSurfaceActive(settings);
        scienceMode.Visible=view!=null&&view.Legacy!=null;
        scienceMode.Enabled=available;
        scienceMode.Text=visible?Caption("2D view","二维图"):Caption("3D view","三维图");
        scienceMode.AccessibleName=visible?Caption("Switch to the 2D fiber trace","切换到二维光纤图"):
            Caption("Switch to the native 3D fiber surface","切换到原生三维光纤曲面");
        bool overlay=ScienceOverlayActive(doc),independent=ScienceIndependentActive(doc);
        if(overlay||independent)settings.LogY=settings.LogRefused=false;
        BindScienceLogControl(doc);
        sciencePlot.SetLogY(settings.LogY);
        sciencePlot.Visible=!visible&&!overlay&&!independent;scienceSurface.Visible=visible;
        overlayPlot.Visible=overlay;independentPlot.Visible=independent;
        independentPlot.Bind(independent?settings.Independent:null,independent?settings.OverlayPoint:-1);
        if(independent&&palette!=null)independentPlot.Present(palette,appearance.Chinese);
        ShowFiberStyle(settings,visible);
        scienceSurface.Bind(visible?view:null,visible?settings.Camera:null,settings.SurfaceStyle,settings.Channel);
        overlayPlot.Bind(overlay?settings.Overlay:null,overlay?settings.OverlayPoint:-1);
        RefreshScienceDock(Active);
        PresentCaptureProcessing(doc);
        PresentOriginalSeries(doc);
        if(independent)
        {
            string label=independentPlot.SelectedCaption();
            scienceCursor.Text=String.IsNullOrEmpty(label)?Caption(
                "Click a real marker (arrows change selection). ● sample · ◇ extrema · □ extrema in missing bin · lower stripe: missing",
                "点击真实采样（方向键切换）。● 实测 · ◇ 极值 · □ 缺测箱极值 · 下方色条：缺测"):label;
            return;
        }
        if(overlay)
        {
            string label=overlayPlot.SelectedCaption();
            scienceCursor.Text=String.IsNullOrEmpty(label)?OverlayLegend():label;
            return;
        }
        if(visible)
        {
            scienceSurface.Highlight(settings.Channel,settings.Observation);
            if(settings.Channel>=0&&settings.Channel<view.Series.Count&&settings.Observation>=0&&settings.Observation<view.Rows)
            {
                var series=view.Series[settings.Channel];
                scienceCursor.Text=view.Legacy.PointCaption(series,series.LegacyCells[settings.Observation],appearance.Chinese);
            }
            else scienceCursor.Text=ScienceLegend();
        }
        else
        {
            int channel=settings.Channel,obs=settings.Observation;
            if(view!=null&&view.Legacy!=null&&channel>=0&&channel<view.Series.Count&&obs>=0&&obs<view.Rows)
            {
                var series=view.Series[channel];
                scienceCursor.Text=view.Legacy.PointCaption(series,series.LegacyCells[obs],appearance.Chinese);
            }
            else if(view==null||view.Legacy!=null)scienceCursor.Text=ScienceLegend();
        }
    }

    private void PickScienceSurface(int sensor,int observation)
    {
        var doc=Active;var settings=doc.Science;
        if(!ScienceSurfaceActive(settings)||scienceSurface.Scene==null||scienceSurface.Scene.Source!=settings.View||
            sensor<0||sensor>=settings.View.Series.Count||observation<0||observation>=settings.View.Rows)return;
        if(settings.Channel!=sensor||settings.Observation!=observation)CancelFiberPng();
        settings.Channel=sensor;settings.Observation=observation;
        presentingScience=true;
        try{scienceChannel.SelectedIndex=sensor;scienceObservation.SelectedIndex=observation;}
        finally{presentingScience=false;}
        sciencePlot.SetChannel(settings.View,sensor);
        sciencePlot.ShowLegacyObservation(observation);
        PresentScienceSurface(doc);ScienceDescription(doc);
    }

    private string ScienceLegend()
    {
        var cfg=Active.Science;
        var view=cfg.View;
        if(ScienceSurfacePreviewOnly(cfg)&&cfg.SurfaceStyle==FiberDrawMode.Wireframe)return Caption(
            "Drag to rotate; wheel to zoom. Click an observed grid vertex. Only complete observed quads contribute edges.",
            "拖动旋转、滚轮缩放。可点击实测网格顶点。只画四角皆为实测的方格边。");
        if(ScienceSurfaceActive(cfg))return Caption(
            "Drag or arrows: rotate · wheel or ±: zoom · Home: reset · click a source cell. × floor: no reading.",
            "拖动或方向键旋转 · 滚轮或加减键缩放 · Home 重置 · 点击查看原格。底面 × 表示无读数。");
        return view!=null&&view.Legacy!=null?
            Caption("● raw observed   □ raw outside threshold   △ explicit estimate   ▏ original missing",
                "● 原始实测   □ 超阈值原值   △ 显式线性估计   ▏ 原始缺测"):
            Caption("● samples   ◇ dense extrema   □ mixed-gap extrema   ▌ bin with missing cells",
                "● 原始采样   ◇ 密集箱极值   □ 混合缺测箱极值   ▌ 含缺测的分箱");
    }

    private void RefreshScienceControls()
    {
        bool editable=!busy&&pendingScience==null&&pendingScatter==null&&pendingHistogram==null&&pendingCategory==null;
        RefreshScatterControls();RefreshHistogramControls();RefreshCategoryControls();RefreshHeatShortcut();UpdateContourControls();
        var settings=Active.Science;
        scienceOpen.Enabled=scienceChoose.Enabled=scienceLegacy.Enabled=scienceMapped.Enabled=scienceWorkbook.Enabled=editable;
        scienceReload.Enabled=editable&&settings.ChosenFile!=null;
        scienceStart.Enabled=scienceEnd.Enabled=scienceBins.Enabled=editable;
        scienceFiberStyle.Enabled=editable&&ScienceSurfaceActive(settings);
        BindScienceLogControl(Active);
        scienceLogY.Enabled=editable&&HasLogControl(settings)&&!ScienceCompareActive(Active);
        scienceCancel.Enabled=(pendingScience!=null&&pendingScience.Owner==Active&&!pendingScience.Stop.IsCancellationRequested)||
            (pendingFiberPng!=null&&pendingFiberPng.Owner==Active&&!pendingFiberPng.Stop.IsCancellationRequested);
        scienceSvg.Visible=sciencePng.Visible=settings.View!=null;
        scienceSvg.Enabled=sciencePng.Enabled=CanExportFiberPng(Active);
        bool overlay=ScienceCompareActive(Active);
        scienceOverlay.Visible=ScienceOverlayPlan.Eligible(settings.View);
        scienceOverlay.Enabled=scienceOverlay.Visible&&editable;
        scienceSingle.Visible=overlay;scienceSingle.Enabled=overlay&&editable;
        scienceChannel.Enabled=settings.View!=null&&!overlay;
        scienceObservation.Enabled=settings.View!=null&&settings.View.Legacy!=null;
        RefreshArchiveControls(Active,editable&&pendingFiberPng==null);
        RefreshCaptureProcessingControls(Active,editable&&pendingFiberPng==null);
        RefreshOriginalSeriesControls(Active);
        RefreshCsvControls(Active);
        RefreshCaptureReportControls(Active);
        RefreshCsvWatchControls(Active);
    }

    private void ScienceDescription(DocumentTab doc)
    {
        var settings=doc.Science;
        var data=settings.View;
        var selected=data!=null&&settings.Channel>=0&&settings.Channel<data.Series.Count?data.Series[settings.Channel]:null;
        var plot=doc==Active?sciencePlot.Trace:null;
        if(doc==Active&&ScienceIndependentActive(doc))
        {
            var plan=settings.Independent;
            string comparison=plan.Mode==ScienceViewMode.DualY?
                Caption("Two independent Y axes. Compare time, not the heights across units.","左右独立 Y 轴。可比较时刻，不应跨单位比较高度。"):
                Caption("Separate Y axes with a shared time cursor. Missing bins are marked per channel.",
                    "Y 轴独立，时间光标联动。各通道分别显示缺测。");
            string export=HasExportableDualAxis(doc)?
                Caption(" PNG and SVG save the two displayed Y axes and each channel's own gaps."," PNG 和 SVG 保存当前双 Y 轴与各通道独立缺测。"):
                plan.Mode==ScienceViewMode.DualY?
                Caption(" Preview only. Dual-axis export needs the current ordinary CSV, linear mode, and one-line units of at most 28 characters.",
                    " 仅预览。双轴导出仅支持当前普通 CSV、线性轴和不超过 28 字符的单行单位。"):
                Caption(" Preview only; return to a single trace or shared Y to export."," 仅预览；切回单通道或共用 Y 轴可导出。");
            scienceStatus.Text=(settings.Note==null?"":settings.Note+"\r\n")+comparison+export+
                "\r\n"+Caption("Displayed source: ","显示来源：")+data.Path;
            return;
        }
        if(doc==Active&&ScienceOverlayActive(doc))
        {
            string detailOverlay=String.Format(CultureInfo.InvariantCulture,Caption(
                "{0} independent series, one [{1}] axis. Numbered lanes show each channel's missing bins. PNG and SVG include this overlay.",
                "{0} 个独立通道共用 [{1}] 轴。编号横道分别显示该通道缺测的箱。PNG 和 SVG 包含当前叠图。"),
                settings.Overlay.Series.Length,settings.Overlay.Unit);
            string frozen=Caption("Displayed source: ","显示来源：")+data.Path;
            scienceStatus.Text=settings.Note==null?detailOverlay+"\r\n"+frozen:settings.Note+"\r\n"+detailOverlay+"\r\n"+frozen;
            return;
        }
        if(selected==null||plot==null)
        {
            scienceStatus.Text=settings.Note??Caption("Choose a local CSV or an explicit XLSX range. Leave both limits empty for the full range. No source is changed.",
                "选择本机 CSV 或明确的 XLSX 区域。起止均留空使用全范围，不改写源数据。");
            return;
        }
        string totals=data.Workbook!=null?Caption(
            "Shown window: {0} valid, {1} missing; {2} actual positions shown. Selected range: {3} valid, {4} missing.",
            "当前时间窗：有效 {0}、缺测 {1}，显示 {2} 个实际采样位置。所选区域：有效 {3}、缺测 {4}。"):
            Caption("Shown window: {0} valid, {1} missing; {2} actual positions shown. File: {3} valid, {4} missing.",
                "当前时间窗：有效 {0}、缺测 {1}，显示 {2} 个实际采样位置。全文件：有效 {3}、缺测 {4}。");
        string detail=String.Format(CultureInfo.InvariantCulture,totals,
            plot.Valid,plot.Missing,plot.Points.Count,selected.Valid,selected.Missing);
        if(data.Legacy!=null)
        {
            var legacy=data.Legacy;
            detail=String.Format(CultureInfo.InvariantCulture,Caption(
                "Physical rows {0}–{1}; current row {2} at {3:G17} m. Original readings {4}; original missing {5}; suspect raw {6}; explicit estimates {7}.",
                "物理行 {0}–{1}；当前第 {2} 行，{3:G17} m。原始有效 {4}；原始缺测 {5}；阈值异常原值 {6}；显式估计 {7}。"),
                legacy.FirstRow,legacy.LastRow,selected.SourceRow,selected.Distance,plot.Valid,plot.Missing,plot.Suspect,plot.Estimated);
            if(!FiberSurfaceScene.Supports(data))detail+=Caption(" 3D requires at most 8192 cells; 2D remains available.",
                " 三维最多可显示 8192 格；二维仍可用。");
            if(ScienceSurfacePreviewOnly(settings))
            {
                var mode=settings.SurfaceStyle;
                string mark=mode==FiberDrawMode.Curve?Caption("Adjacent observed readings on the selected physical row only.",
                    "仅连接该物理行相邻的实测值。"):
                    mode==FiberDrawMode.Scatter?Caption("No edges. Suspect and estimated samples use distinct marks.",
                        "不连线。疑值和估计用不同符号。"):
                    Caption("Shared borders of complete observed quads only; no triangulation diagonals.",
                        "只画四角实测格的去重边，不画三角剖分对角线。");
                detail=FiberStyleName(mode)+" · "+mark+
                    Caption(" Preview only; return to the surface or 2D for PNG/SVG."," 仅预览；切回曲面或二维可导出 PNG/SVG。")+" "+detail;
            }
        }
        else if(selected.Mean.HasValue)
        {
            string label=data.Workbook!=null?Caption(" Selected range mean: "," 所选区域均值："):Caption(" File mean: "," 全文件均值：");
            detail+=label+selected.Mean.Value.ToString("G9",CultureInfo.InvariantCulture)+" "+selected.Unit+".";
        }
        if(data.Mapping!=null)
        {
            var m=data.Mapping;
            detail=String.Format(CultureInfo.InvariantCulture,Caption("Mapped time #{0} {1} → reading #{2} {3} [{4}]. ",
                "已映射时间列 #{0} {1}、读数列 #{2} {3} [{4}]。"),m.Time,m.TimeName,m.Value,m.ValueName,m.Unit)+detail;
        }
        if(data.Workbook!=null)
        {
            var x=data.Workbook.Options;
            detail=String.Format(CultureInfo.InvariantCulture,Caption("Worksheet {0}, range {1}: time {2}, reading {3} [{4}]. ",
                "工作表 {0}，区域 {1}：时间 {2} 列，读数 {3} 列 [{4}]。"),x.Sheet,x.Range.Text,x.TimeColumn,x.ValueColumn,x.Unit)+detail;
        }
        string source=Caption("Displayed source: ","显示来源：")+(data.ArchiveCaptureDigest==null?data.Path:
            Caption("Archived selection (original CSV name not stored)","归档选段（未保留原 CSV 文件名）")+" · SHA-256 "+data.ArchiveCaptureDigest);
        string axisNote=settings.LogY?Caption("Log10 Y preview · switch to linear Y to export.",
            "对数 Y 预览 · 导出前请切回线性 Y。"):settings.LogRefused?
            (plot.Valid==0?Caption("Log Y unavailable: no readings in this window. Linear axis retained.",
                "当前窗口无读数，不能使用对数 Y，保留线性轴。"):
            Caption("Log Y requires every valid reading in the window to be positive. Linear axis retained.",
                "窗口内有非正读数，不能使用对数 Y，保留线性轴。")):null;
        string status=settings.Note==null?source+"\r\n"+detail:settings.Note+"\r\n"+source+"\r\n"+detail;
        scienceStatus.Text=axisNote==null?status:axisNote+"\r\n"+status;
    }

    private void PresentScience(DocumentTab doc)
    {
        if(pendingScience!=null&&pendingScience.Owner!=doc)pendingScience.Stop.Cancel();
        if(currentSeries!=null&&currentSeries.Owner!=doc)CancelOriginalSeries(null,false);
        if(currentCsvRefresh!=null&&currentCsvRefresh.Owner!=doc||csvWatch!=null&&csvWatch.Owner!=doc)CancelRefresh(null);
        if(pendingFiberPng!=null&&pendingFiberPng.Owner!=doc)CancelFiberPng();
        var settings=doc.Science;
        presentingScience=true;
        try
        {
            scienceStart.Text=settings.Start;scienceEnd.Text=settings.End;scienceBins.Value=settings.Bins;
            scienceChannel.Items.Clear();scienceObservation.Items.Clear();
            var legacy=settings.View==null?null:settings.View.Legacy;
            foreach(var control in new Control[]{scienceStartLabel,scienceStart,scienceEndLabel,scienceEnd,scienceBinsLabel,scienceBins})
                control.Visible=legacy==null;
            scienceObservationLabel.Visible=scienceObservation.Visible=legacy!=null;
            if(legacy!=null)
            {
                foreach(var observation in legacy.Observations)
                    scienceObservation.Items.Add(observation.Label+" · "+SciencePlotPanel.ExactTime(observation.Time,true));
                if(settings.Observation>=0&&settings.Observation<scienceObservation.Items.Count)
                    scienceObservation.SelectedIndex=settings.Observation;
            }
            if(settings.View!=null)
            {
                foreach(var channel in settings.View.Series)scienceChannel.Items.Add(channel.Caption);
                scienceChannel.SelectedIndex=Math.Max(0,Math.Min(settings.Channel,settings.View.Series.Count-1));
            }
        }
        finally{presentingScience=false;}
        sciencePlot.SetChannel(settings.View,settings.Channel);
        sciencePlot.ShowLegacyObservation(settings.Observation);
        PresentScienceSurface(doc);
        ScienceDescription(doc);
        PresentScatter(doc);PresentHistogram(doc);PresentCategory(doc);PresentFiberHeat(doc);PresentContour(doc);
        RefreshScienceControls();
    }

    private void ScienceNote(DocumentTab doc,string note)
    {
        doc.Science.Note=note;
        if(!Disposing&&!IsDisposed&&doc==Active)ScienceDescription(doc);
    }

    private void CancelScienceRevision(DocumentTab doc)
    {
        if(archiveReader==doc)CancelArchiveRead();
        CancelOriginalSeries(doc,true);
        CancelRefresh(doc);
        CancelScatter(doc);CancelHistogram(doc);CancelCategory(doc);CancelFiberContour(doc);
        if(pendingScience!=null&&pendingScience.Owner==doc)pendingScience.Stop.Cancel();
        if(pendingFiberPng!=null&&pendingFiberPng.Owner==doc)CancelFiberPng();
        if(doc.Science.LogY||doc.Science.LogRefused||doc.Science.SurfaceStyle!=FiberDrawMode.Surface)
        {
            doc.Science.LogY=doc.Science.LogRefused=false;
            doc.Science.SurfaceStyle=FiberDrawMode.Surface;
            if(doc==Active&&!Disposing&&!IsDisposed){PresentScienceSurface(doc);RefreshScienceControls();ScienceDescription(doc);}
        }
        DropScienceOverlay(doc);
    }

    private void ResetScienceDocument(DocumentTab doc)
    {
        CancelScienceRevision(doc);
        doc.Science=new ScienceDocument();
        if(doc==Active)PresentScience(doc);
    }

    private bool CurrentScience(ScienceRequest request)
    {
        return pendingScience==request&&!request.Stop.IsCancellationRequested&&request.Owner==Active&&
            request.Revision==request.Owner.Revision&&(!request.Xlsx||resultPages.SelectedTab==sciencePage)&&
            (request.Owner==emptyDocument||documents.Contains(request.Owner));
    }

    private static string LocalScienceFile(string file,bool mapped=false)
    {
        string path=Path.GetFullPath(file);
        string ext=Path.GetExtension(path);
        bool valid=String.Equals(ext,".csv",StringComparison.OrdinalIgnoreCase)||mapped&&
            (String.Equals(ext,".tsv",StringComparison.OrdinalIgnoreCase)||String.Equals(ext,".txt",StringComparison.OrdinalIgnoreCase));
        if(path.Length<3||!Char.IsLetter(path[0])||path[1]!=':'||path[2]!='\\'||!valid)
            throw new InvalidDataException(mapped?"Choose a local .csv, .tsv, or .txt file.":"Choose an absolute local .csv file.");
        var drive=new DriveInfo(Path.GetPathRoot(path));
        if(drive.DriveType!=DriveType.Fixed&&drive.DriveType!=DriveType.Removable&&drive.DriveType!=DriveType.Ram)
            throw new InvalidDataException("Native CSV preview does not read a network or device path.");
        return path;
    }

    private async Task LoadScienceFile(string file,LegacyFiberOptions legacy=null,MappedTableOptions mapped=null,WorkbookPlotOptions xlsx=null)
    {
        if(Active.Archive!=null||String.IsNullOrEmpty(file)||busy||pendingScience!=null||pendingScatter!=null||pendingHistogram!=null||pendingCategory!=null)return;
        CancelFiberPng();
        CancelOriginalSeries(null,false);
        CancelRefresh(null);
        var doc=Active;
        var settings=doc.Science;
        string notLoaded=xlsx!=null?Caption("XLSX not loaded: ","未载入 XLSX："):Caption("CSV not loaded: ","未载入 CSV：");
        try
        {
            file=xlsx==null?LocalScienceFile(file,mapped!=null):Package.LocalPath(file);
            if(xlsx!=null&&(xlsx.Catalog.File!=file||legacy!=null||mapped!=null||resultPages.SelectedTab!=sciencePage))
                throw new InvalidDataException("XLSX request no longer matches its inspected file or viewport.");
        }
        catch(Exception error){ScienceNote(doc,notLoaded+error.GetBaseException().Message);return;}
        settings.ChosenFile=file;settings.ChosenLegacy=legacy;settings.ChosenMapped=mapped;settings.ChosenXlsx=xlsx;
        bool from=String.IsNullOrWhiteSpace(settings.Start),to=String.IsNullOrWhiteSpace(settings.End);
        if(legacy==null&&from!=to)
        {
            ScienceNote(doc,Caption("Give both window limits, or leave both blank for the full range.","请填写两个时间界限，或将两项留空以使用全范围。"));
            RefreshScienceControls();
            return;
        }
        var request=new ScienceRequest(doc,file,Caption("Reading a snapshot: ","正在读取快照：")+Path.GetFileName(file),xlsx!=null);
        pendingScience=request;
        ScienceNote(doc,request.Loading);RefreshScienceControls();
        try
        {
            var args=xlsx!=null?new List<string>{"science-xlsx-projection"}:mapped==null?
                new List<string>{"science-frozen-csv"}:new List<string>(SeriesInputSnapshot.MappingArguments(mapped,"science-frozen-mapped"));
            args.Add(request.Bins.ToString(CultureInfo.InvariantCulture));
            if(!from){args.Add(request.Start.Trim());args.Add(request.End.Trim());}
            WorkbookProjection projection=null;
            FrozenScienceTable source=null;
            string response;
            if(legacy!=null)
            {
                var reply=await engine.Request(legacy.Arguments(request.File),null,request.Stop.Token);
                if(!CurrentScience(request))return;
                RequireScienceReply(reply);response=reply.Text;
            }
            else if(xlsx!=null)
            {
                projection=await Task.Run(()=>new WorkbookProjection(xlsx,request.Stop.Token),request.Stop.Token);
                if(!CurrentScience(request))return;
                var bytes=engine.Utf8.GetBytes(projection.Csv);
                try{response=await FrozenScienceClient().ReadFrozenSeries(args.ToArray(),pipe=>pipe.Write(bytes,0,bytes.Length),false,request.Stop.Token);}
                catch(InvalidDataException error){throw new InvalidDataException(projection.Describe(ScienceError(error)));}
            }
            else
            {
                source=await Task.Run(()=>FrozenScienceTable.Acquire(request.File,request.Stop.Token),request.Stop.Token);
                if(!CurrentScience(request))return;
                response=await FrozenScienceClient().ReadFrozenSeries(args.ToArray(),source.SendTo,false,request.Stop.Token);
            }
            if(!CurrentScience(request))return;
            var raw=JsonView.Parse(response);
            var view=legacy==null?new SciencePreview(request.File,raw,projection==null?null:projection.Origin):
                new SciencePreview(request.File,new ScienceLegacy(raw));
            if(projection!=null&&!projection.Matches(view))
                throw new InvalidDataException("The Rust result does not match the frozen XLSX numeric projection.");
            if(mapped!=null&&!mapped.Matches(view.Mapping)||mapped==null&&view.Mapping!=null)
                throw new InvalidDataException("The frozen table result does not match the selected column mapping.");
            string oldName=settings.View!=null&&settings.Channel>=0&&settings.Channel<settings.View.Series.Count?
                settings.View.Series[settings.Channel].Name:null;
            settings.View=view;settings.Note=null;settings.Observation=-1;
            settings.OriginalInput=null;settings.OriginalResult=null;
            settings.CsvRefresh=source!=null&&mapped==null&&xlsx==null&&legacy==null?
                new CommittedCsv(view,source,request.Start,request.End,request.Bins):null;
            if(legacy==null)
            {
                if(source!=null&&source.Length<=FrozenScienceTable.RetentionLimit&&view.Rows<=4096)
                    settings.OriginalInput=new SeriesInputSnapshot(view,source,mapped,null);
                else if(projection!=null&&projection.Original!=null)
                    settings.OriginalInput=new SeriesInputSnapshot(view,null,null,projection.Original);
                else settings.Note=Caption("Original-value analysis unavailable for this chart (maximum 4096 rows and 2 MiB of retained table input).",
                    "此图不能分析原值（最多保留 4096 行且不超过 2 MiB 的输入）。")+
                    (projection==null||projection.OriginalRefusal==null?"":" "+projection.OriginalRefusal);
            }
            settings.LogY=settings.LogRefused=false;
            settings.Overlay=null;settings.Independent=null;settings.OverlayPoint=-1;
            if(!FiberSurfaceScene.Supports(view))settings.SurfaceMode=false;
            settings.SurfaceStyle=FiberDrawMode.Surface;
            settings.Camera.Reset();
            settings.Channel=Math.Max(0,view.Series.FindIndex(series=>series.Name==oldName));
            PresentScience(doc);
        }
        catch(OperationCanceledException){}
        catch(Exception error)
        {
            if(CurrentScience(request))
                ScienceNote(doc,notLoaded+Path.GetFileName(request.File)+" · "+ScienceError(error)+
                    (settings.View!=null?Caption(" Previous snapshot remains displayed."," 仍显示上一次完成的快照。"):""));
        }
        finally
        {
            if(pendingScience==request)pendingScience=null;
            if(request.Stop.IsCancellationRequested&&doc.Science==settings&&settings.Note==request.Loading)
                ScienceNote(doc,xlsx!=null?Caption("XLSX request canceled. No new snapshot was applied.","已取消读取 XLSX，未显示新快照。"):
                    Caption("CSV request canceled. No new snapshot was applied.","已取消读取 CSV，未显示新快照。"));
            request.Dispose();
            if(!Disposing&&!IsDisposed)RefreshScienceControls();
        }
    }
}
