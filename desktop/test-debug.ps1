param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-debug-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$a=Join-Path $dir 'mixed clock.graph';$b=Join-Path $dir 'independent.graph'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\tests\v05_session_multirate.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$evidence=Join-Path $dir 'debug-evidence.txt'
$old=$env:RUAT_DRAFT_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $dir 'unused-drafts'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-debug',('"'+$a+'"'),('"'+$b+'"'),('"'+$evidence+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native debugger test failed ($($p.ExitCode)). $dir"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Debugger unexpectedly wrote recovery storage.'}
    "Native debugger evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$old}

