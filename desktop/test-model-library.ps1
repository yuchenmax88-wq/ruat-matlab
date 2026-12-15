param(
    [string] $AppDirectory = (Join-Path $PSScriptRoot '..\target\ruat-desktop'),
    [string] $OutputDirectory
)
$ErrorActionPreference = 'Stop'
$repo=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$app=[IO.Path]::GetFullPath($AppDirectory)
$exe=Join-Path $app 'RUAT.Workbench.exe'
$cli=Join-Path $app 'ruat.exe'
if (-not $OutputDirectory) { $OutputDirectory=Join-Path $repo ("target/model-library-smoke-"+[Guid]::NewGuid().ToString('N')) }
$out=[IO.Path]::GetFullPath($OutputDirectory)
if(Test-Path -LiteralPath $out){throw 'Select a new test output directory.'}
[void][IO.Directory]::CreateDirectory($out)
$mem=$env:RUAT_DRAFT_DIR
$env:RUAT_DRAFT_DIR=Join-Path $out 'isolated-appdata'
function Quote([string]$v){'"'+$v.TrimEnd('\')+'"'}
function SourceHash([string]$project){
    $info=[Diagnostics.ProcessStartInfo]::new($cli, ("workbench source "+(Quote $project)))
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true
    $p=[Diagnostics.Process]::Start($info)
    try{
        $sha=[Security.Cryptography.SHA256]::Create()
        try { $hash=[BitConverter]::ToString($sha.ComputeHash($p.StandardOutput.BaseStream)).Replace('-','') }
        finally { $sha.Dispose() }
        if(-not $p.WaitForExit(30000) -or $p.ExitCode -ne 0){throw 'Could not extract source bytes.'}
        $hash
    } finally {$p.Dispose()}
}
function RunCli([string[]]$a,[int]$expected){
    $rows=& $cli @a
    if($LASTEXITCODE -ne $expected){throw "CLI $($a[0]) failed; exit = $LASTEXITCODE : $rows"}
    ($rows -join "`n" | ConvertFrom-Json)
}
function SameFile([string]$a,[string]$b){
    if((Get-FileHash -LiteralPath $a).Hash -ne (Get-FileHash -LiteralPath $b).Hash){throw "Different bytes: $a and $b"}
}

try {
    $originalGraph=Join-Path $repo 'projects/minimal.graph'
    $originalRC=Join-Path $repo 'projects/filter.ruat'
    $oldGraph=(Get-FileHash -LiteralPath $originalGraph).Hash
    $oldRC=(Get-FileHash -LiteralPath $originalRC).Hash
    $log=Join-Path $out 'workbench.log'
    $native=Start-Process -FilePath $exe -ArgumentList @('--self-test-model-library',(Quote $out)) -WindowStyle Hidden -PassThru -RedirectStandardError $log
    if(-not $native.WaitForExit(180000)){Stop-Process -Id $native.Id;throw 'Native model library test timed out.'}
    if($native.ExitCode -ne 0){Get-Content -LiteralPath $log;throw "Native model library test failed: $($native.ExitCode)"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'A hidden smoke test touched recovery state.'}
    $graph=Join-Path $out 'gain copy.ruaw'
    $rc=Join-Path $out 'RC 低通 library.ruaw'
    if((SourceHash $graph) -ne $oldGraph -or (SourceHash $rc) -ne $oldRC){throw 'Template copy did not preserve bytes.'}

    $gd=Join-Path $out 'gain CLI original'
    $gc=Join-Path $out 'gain CLI copy'
    $rd=Join-Path $out 'RC CLI original'
    $rcCli=Join-Path $out 'RC CLI copy'
    $g=RunCli @('graph',$originalGraph,$gd) 3
    $gCopy=RunCli @('workbench','run',$graph,$gc) 3
    $r=RunCli @('project',$originalRC,$rd) 0
    $rCopy=RunCli @('workbench','run',$rc,$rcCli) 0
    if($g.final[0].value -ne 6 -or $gCopy.status -ne 'unchecked' -or $r.samples -ne 501 -or $rCopy.point_checks -ne 'pass' -or $rCopy.reference.status -ne 'unchecked'){
        throw 'Legacy or copied status was misreported.'
    }
    SameFile (Join-Path $gd 'waveforms.csv') (Join-Path $gc 'waveforms.csv')
    SameFile (Join-Path $gd 'waveforms.csv') (Join-Path $out 'gain native/waveforms.csv')
    SameFile (Join-Path $rd 'waveforms.csv') (Join-Path $rcCli 'waveforms.csv')
    SameFile (Join-Path $rd 'waveforms.csv') (Join-Path $out 'RC native/waveforms.csv')
    if($oldGraph -ne (Get-FileHash -LiteralPath $originalGraph).Hash -or $oldRC -ne (Get-FileHash -LiteralPath $originalRC).Hash){
        throw 'Bundled source files changed on disk.'
    }
    Write-Output "PASS: real WinForms model library, all nine resources, bilingual search, keyboard/layout, no-clobber, native and CLI CSV parity (PID $($native.Id))."
    exit 0
}
finally { $env:RUAT_DRAFT_DIR=$mem }
