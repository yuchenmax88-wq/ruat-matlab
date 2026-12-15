param(
    [Parameter(Mandatory=$true)][string] $ExtractDirectory,
    [Parameter(Mandatory=$true)][string] $OutputDirectory,
    [Parameter(Mandatory=$true)][string] $PackagePath,
    [ValidateRange(4,25)][int] $Samples=9
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'portable-common.ps1')
$src=Local-PortablePath (Resolve-Path -LiteralPath $ExtractDirectory).Path
$out=Local-PortablePath $OutputDirectory
$archive=Local-PortablePath (Resolve-Path -LiteralPath $PackagePath).Path
$app=Join-Path $src 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath (Join-Path $src 'ruat.exe') -PathType Leaf)){throw 'Use a verified extracted package.'}
if(Test-Path -LiteralPath $out){throw 'Measurement output must be a new directory.'}
if(!(Test-Path -LiteralPath ([IO.Path]::GetDirectoryName($out)) -PathType Container)){throw 'Measurement parent must exist.'}

function Confirm-NoCompiler {
    $active=@(Get-Process -Name cargo,rustc,csc,msbuild,link -ErrorAction SilentlyContinue)
    if($active.Count){throw 'Do not measure while compilers/linkers are running on this computer.'}
}

function Stats([double[]] $Values){
    $ordered=@($Values|Sort-Object)
    $count=$ordered.Count
    $half=[int][Math]::Floor($count/2)
    $median=if($count%2){$ordered[$half]}else{($ordered[$half-1]+$ordered[$half])/2}
    return [pscustomobject]@{
        n=$count
        min=$ordered[0]
        median=$median
        p90_nearest_rank=$ordered[[int][Math]::Ceiling(.90*$count)-1]
        max=$ordered[$count-1]
    }
}

Confirm-NoCompiler
[void][IO.Directory]::CreateDirectory($out)
$started=[DateTime]::UtcNow.ToString('o')
$drafts=Join-Path $out 'unused-drafts'
$layout=Join-Path $out 'unused-layout'
$oldDraft=$env:RUAT_DRAFT_DIR
$oldLayout=$env:RUAT_LAYOUT_DIR
$data=@()
try{
    $env:RUAT_DRAFT_DIR=$drafts
    $env:RUAT_LAYOUT_DIR=$layout
    for($i=1;$i -le $Samples;$i++){
        Confirm-NoCompiler
        $slot=Join-Path $out ('sample-{0:00}.json' -f $i)
        $p=Start-Process -FilePath $app -ArgumentList @('--measure',('"'+$slot+'"')) -WindowStyle Hidden -PassThru
        try{
            if(!$p.WaitForExit(45000)){
                try{$p.Kill()}catch [InvalidOperationException] {}
                throw "Measurement process $i exceeded the 45-second limit."
            }
            if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $slot -PathType Leaf)){throw "Measurement sample $i did not complete."}
            $record=Get-Content -Encoding UTF8 -Raw -LiteralPath $slot|ConvertFrom-Json
            if($record.schema -ne 2 -or $record.pid -ne $p.Id -or $record.startup_to_shown_ms -lt 0 -or
                $record.idle_requested_ms -ne 1250 -or $record.idle_elapsed_ms -lt 1000 -or
                $record.idle_working_set_bytes -le 0 -or $record.idle_private_bytes -le 0){throw "Invalid native telemetry in sample $i."}
            $tag=if($i -eq 1){'first_observed_cache_unknown'}else{'repeat_cache_uncontrolled'}
            $data += [pscustomobject]@{
                index=$i; cohort=$tag; pid=$record.pid
                startup_to_shown_ms=$record.startup_to_shown_ms;idle_elapsed_ms=$record.idle_elapsed_ms
                idle_working_set_bytes=$record.idle_working_set_bytes;idle_private_bytes=$record.idle_private_bytes
                peak_working_set_bytes=$record.peak_working_set_bytes
            }
        }finally{$p.Dispose()}
        Start-Sleep -Milliseconds 150
    }
    Confirm-NoCompiler
    if((Test-Path -LiteralPath $drafts) -or (Test-Path -LiteralPath $layout)){throw 'Measurement accessed isolated preference storage unexpectedly.'}
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft
    $env:RUAT_LAYOUT_DIR=$oldLayout
}

$repeat=@($data|Select-Object -Skip 1)
$os=Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$cpu=Get-ItemPropertyValue -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0' -Name ProcessorNameString
$framework=Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full' -Name Release
$info=[ordered]@{
    schema=1
    started_utc=$started
    os=[ordered]@{ kernel=[Environment]::OSVersion.Version.ToString();build=$os.CurrentBuildNumber;
        revision=$os.UBR;display_version=$os.DisplayVersion;edition=$os.EditionID;
        architecture=[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString() }
    cpu=$cpu
    runtime_visible_logical_processors=[Environment]::ProcessorCount
    dotnet_framework_release=$framework
    zip_sha256=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash
    zip_bytes=(Get-Item -LiteralPath $archive).Length
    stage='Empty WinForms process creation to Shown, Opacity=0. No project/model loaded. Idle snapshot after approximately 1.25 seconds.'
    limitations='Sequential runs, caches not reset or measured. No compiler processes observed at sampling checks; other workload uncontrolled. No time-to-interactive, process tree, large-project, installer, or other-device claims.'
    all=[ordered]@{
        startup_to_shown_ms=Stats @($data.startup_to_shown_ms)
        idle_working_set_bytes=Stats @($data.idle_working_set_bytes)
        idle_private_bytes=Stats @($data.idle_private_bytes)
        idle_elapsed_ms=Stats @($data.idle_elapsed_ms)
    }
    repeated_only=[ordered]@{
        startup_to_shown_ms=Stats @($repeat.startup_to_shown_ms)
        idle_working_set_bytes=Stats @($repeat.idle_working_set_bytes)
        idle_private_bytes=Stats @($repeat.idle_private_bytes)
    }
    samples=$data
}
$summary=Join-Path $out 'measurement.json'
$json=$info | ConvertTo-Json -Depth 8
[IO.File]::WriteAllText($summary,$json+[char]10,$PortableUtf8)
$json

