param(
    [string] $AppDirectory = (Join-Path $PSScriptRoot '..\target\ruat-desktop')
)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-tabs-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
$a=Join-Path $folder 'A'
$b=Join-Path $folder 'B'
$out=Join-Path $folder 'results'
foreach($dir in @($a,$b,$out)){[void][IO.Directory]::CreateDirectory($dir)}
$first=Join-Path $a 'model.graph'
$second=Join-Path $b 'model.graph'
$template=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'))
[IO.File]::WriteAllText($first,$template,[Text.UTF8Encoding]::new($false))
[IO.File]::WriteAllText($second,$template.Replace('gain V 3','gain V 5'),[Text.UTF8Encoding]::new($false))
$prior=$env:RUAT_DRAFT_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'drafts'
    $arguments=@('--self-test-tabs',('"'+$first+'"'),('"'+$second+'"'),('"'+$out+'"'))
    $p=Start-Process -FilePath $app -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    $evidence=Join-Path $out 'tab-evidence.txt'
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native tabs self-test failed ($($p.ExitCode)): $folder"}
    $saved=Join-Path $out 'saved A.ruaw'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-reopen',('"'+$saved+'"')) -WindowStyle Hidden -Wait -PassThru
    if($p.ExitCode -ne 0){throw "The saved tab would not independently reopen: $folder"}
    "PASS second-process reopen of edited tab; artifacts: $folder"
}finally{
    $env:RUAT_DRAFT_DIR=$prior
}

