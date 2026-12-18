param(
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\target\ruat-desktop'),
    [string] $TargetDirectory = (Join-Path $PSScriptRoot '..\target\v05-desktop-cargo'),
    [string] $ReleaseCompilerPackage
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $dev = Join-Path $env:LOCALAPPDATA 'ruat-dev'
    $localCargo = Join-Path $dev 'cargo\bin\cargo.exe'
    if (Test-Path -LiteralPath $localCargo) {
        $env:CARGO_HOME = Join-Path $dev 'cargo'
        $env:RUSTUP_HOME = Join-Path $dev 'rustup'
        $env:Path = (Split-Path -Parent $localCargo) + ';' + $env:Path
    }
}
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path -LiteralPath $csc -PathType Leaf)) { throw 'The x64 .NET Framework compiler is unavailable.' }
$dest = [IO.Path]::GetFullPath($OutputDirectory)
$target = [IO.Path]::GetFullPath($TargetDirectory)
foreach ($name in @('RUAT.Workbench.exe','ruat.exe')) {
    if (Test-Path -LiteralPath (Join-Path $dest $name)) { throw 'Select a fresh output directory; existing programs are not replaced.' }
}
[void][IO.Directory]::CreateDirectory($dest)
$previousRustFlags=$env:CARGO_ENCODED_RUSTFLAGS
$compilerFlags=@()
Push-Location -LiteralPath $root
try {
    $sources = @('AppearanceStore.cs','DebugGraphWorker.cs','DraftStore.cs','Engine.cs','LayoutStore.cs','ModelLibrary.cs','ModelLibraryForm.cs','RecoveryDialog.cs','WavePanel.cs','Workbench.cs','WorkbenchAppStartMeasure.cs','WorkbenchScript.cs','WorkbenchScriptTest.cs','WorkbenchAppearance.cs','WorkbenchAppearanceTest.cs','WorkbenchDatabase.cs','WorkbenchDatabaseTest.cs','WorkbenchDraftCheck.cs','WorkbenchDraftCheckTest.cs','WorkbenchGainProperties.cs','WorkbenchGainPropertiesTest.cs','WorkbenchLayout.cs','WorkbenchLayoutTest.cs','WorkbenchModelLibrary.cs','WorkbenchNativeDebug.cs','WorkbenchNativeDebugTest.cs','WorkbenchRecovery.cs','WorkbenchRecoveryTest.cs','WorkbenchSourceHistory.cs','WorkbenchSourceHistoryTest.cs','WorkbenchSourceTools.cs','WorkbenchSourceToolsTest.cs','WorkbenchTabs.cs','CanvasWorker.cs','CanvasHierarchyFrame.cs','WorkbenchHierarchyNative.cs','CanvasDuplicate.cs','WorkbenchCanvasDuplicateTest.cs','CanvasPanel.cs','CanvasScene.cs','CanvasEditorView.cs','WorkbenchCanvasNative.cs','WorkbenchCanvasNativeTest.cs','CanvasLiveController.cs','CanvasScopeView.cs','CanvasWaveReader.cs','WorkbenchCanvasLive.cs','WorkbenchCanvasLiveTest.cs','WorkbenchTabsTest.cs','WorkbenchWorkspace.cs','WorkbenchWorkspaceMatrix.cs','WorkbenchWorkspaceTest.cs','CategoryPlot.cs','FiberContour3D.cs','FiberContourPanel.cs','FiberContourSnapshot.cs','FiberHeatGrid.cs','FiberHeatmapPanel.cs','FiberPng.cs','FiberSurfacePanel.cs','FiberSurfaceScene.cs','FiberSvg.cs','HistogramPlot.cs','LegacyFiberDialog.cs','MappedTableDialog.cs','NarrowPlotExport.cs','OverlayPlotExport.cs','DualAxisPlotExport.cs','PolarScatter.cs','ScatterFigure.cs','ScatterPlot.cs','ScienceLegacyData.cs','ScienceOverlay.cs','SciencePlotPanel.cs','ScienceProjectClient.cs','WorkbenchCategory.cs','WorkbenchCategoryTest.cs','WorkbenchFiberContour.cs','WorkbenchFiberContourTest.cs','WorkbenchFiberHeatmap.cs','WorkbenchFiberHeatmapTest.cs','WorkbenchFiberPng.cs','WorkbenchFiberPngTest.cs','WorkbenchFiberSurfaceTest.cs','WorkbenchFiberSvgTest.cs','WorkbenchHistogram.cs','WorkbenchHistogramTest.cs','WorkbenchLegacyScienceTest.cs','WorkbenchMappedTest.cs','WorkbenchNarrowExportTest.cs','WorkbenchScatter.cs','WorkbenchScatterTest.cs','WorkbenchScience.cs','CaptureProcessingFrame.cs','WorkbenchScienceProcessing.cs','WorkbenchScienceArchiveHost.cs','WorkbenchScienceOverlay.cs','WorkbenchScienceOverlayTest.cs','WorkbenchScienceProject.cs','WorkbenchScienceTest.cs','WorkbenchWorkbookScienceTest.cs','WorkbookScience.cs','WorkbookScienceProcessing.cs','FrozenScienceTable.cs','OriginalSeriesFrame.cs','WorkbenchOriginalSeries.cs','WorkbenchCsvRefresh.cs','CapturedFiberReport.cs','WorkbenchCsvMonitor.cs') | ForEach-Object { Join-Path $PSScriptRoot $_ }
    $interopSource = Join-Path $root 'tools\xlsx\XlsxPackage.cs'
    foreach ($source in ($sources + $interopSource)) {
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw 'One of the declared Workbench sources is missing.' }
    }
    $libraryManifest = Join-Path $PSScriptRoot 'model-library.tsv'
    $rows = @(Get-Content -Encoding UTF8 -LiteralPath $libraryManifest)
    if ($rows.Count -ne 10 -or $rows[0] -cne 'RUAT-MODEL-LIBRARY 1') { throw 'Invalid V0.5 built-in model roster.' }
    $resources = @("/resource:$libraryManifest,RUAT.ModelLibrary.catalog,private")
    $seen = @{}
    foreach ($row in ($rows | Select-Object -Skip 1)) {
        $fields = $row.Split([char]9)
        if ($fields.Length -ne 11 -or $fields[1] -cnotmatch '\A[a-z][a-z0-9-]{0,39}\.(graph|ruat)\z' -or
            $fields[10] -cnotmatch '\A[A-F0-9]{64}\z' -or $seen.ContainsKey($fields[1])) {
            throw 'Invalid or repeated built-in model asset.'
        }
        $name = $fields[1]
        $path = Join-Path $root ("projects/" + $name)
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -cne $fields[10]) {
            throw "Built-in model asset differs from its published digest: $name"
        }
        $seen[$name] = $true
        $resources += "/resource:$path,RUAT.ModelLibrary.$name,private"
    }

    if($ReleaseCompilerPackage){
        $pkg=(Resolve-Path -LiteralPath $ReleaseCompilerPackage).Path
        $expected='879184C42DDFC747E6D2A1F0F2B43ACB9734BA4E9C0A202CA2B2E5F47ABFF55968B44BECBFFA16EB444DA3C1CE600A6FEBA90DA89AB8060FD391202C8100306D'
        if((Get-FileHash -LiteralPath $pkg -Algorithm SHA512).Hash -ne $expected){
            throw 'Release requires the pinned Microsoft.Net.Compilers.Toolset 4.14.0 package.'
        }
        $rust=@(& rustc -vV)
        if($LASTEXITCODE -or $rust -cnotcontains 'host: x86_64-pc-windows-gnu' -or
            $rust -cnotcontains 'commit-hash: 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf'){
            throw 'Release requires native Rust 1.100.1 x86_64-pc-windows-gnu.'
        }
        $compilerDir=Join-Path $target 'ruat-release-compiler'
        if(Test-Path -LiteralPath $compilerDir){throw 'Release compiler extraction requires a fresh target.'}
        [void][IO.Directory]::CreateDirectory($compilerDir)
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($pkg,$compilerDir)
        $csc=Join-Path $compilerDir 'tasks\net472\csc.exe'
        $sig=Get-AuthenticodeSignature -LiteralPath $csc
        if($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'Microsoft Corporation'){
            throw 'Release C# compiler publisher signature verification failed.'
        }
        $compilerFlags=@('/deterministic+',"/pathmap:$root=V:\ruat-build",
            "/lib:$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319")
        $env:CARGO_ENCODED_RUSTFLAGS=@("--remap-path-prefix=$root=/ruat-build",'-C',
            'link-arg=-Wl,--no-insert-timestamp') -join [char]31
    }
    & cargo build --locked --offline --release --target-dir $target
    if ($LASTEXITCODE -ne 0) { throw 'Rust release build failed.' }
    $app = Join-Path $dest 'RUAT.Workbench.exe'
    & $csc @compilerFlags /nologo /codepage:65001 /langversion:5 /target:winexe /platform:x64 /optimize+ /warnaserror+ "/out:$app" /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Web.Extensions.dll /r:System.IO.Compression.dll $resources $sources $interopSource
    if ($LASTEXITCODE -ne 0) { throw 'Windows workbench compilation failed.' }
    [IO.File]::Copy((Join-Path $target 'release\ruat.exe'), (Join-Path $dest 'ruat.exe'), $false)
    Write-Output $app
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$previousRustFlags
    Pop-Location
}
