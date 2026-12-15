param(
    [Parameter(Mandatory=$true)][string] $AppDirectory
)
$ErrorActionPreference='Stop'
$dir=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $dir 'RUAT.Workbench.exe'
$ruat=Join-Path $dir 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $ruat -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-workspace-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($folder)
$aGraph=Join-Path $folder 'a.graph'
$bGraph=Join-Path $folder 'b.graph'
$aWs=Join-Path $folder 'a.workspace'
$bWs=Join-Path $folder 'b.workspace'
$first=Join-Path $folder 'a.ruaw'
$second=Join-Path $folder 'b.ruaw'
$evidence=Join-Path $folder 'workspace-evidence.txt'
$u8=[Text.UTF8Encoding]::new($false)
$n=[string][char]10
$t=[string][char]9
$model=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$u8)
[IO.File]::WriteAllText($aGraph,$model,$u8)
[IO.File]::WriteAllText($bGraph,$model.Replace('gain V 3','gain V 5'),$u8)
$big=(1..100) -join ','
$aLines=@('ruat-workspace 2',(@('var','M','10','10',$big) -join $t),(@('var','Tiny','1','2','-0,5e-324') -join $t),(@('complex','Z','2','3','1,2,3,4,5,6','-1,-2,-3,-4,-5,-6') -join $t),('history'+$t+'Injected = 99'),'')
$bLines=@('ruat-workspace 1',(@('var','Z','1','1','17') -join $t),'')
[IO.File]::WriteAllText($aWs,($aLines -join $n),$u8)
[IO.File]::WriteAllText($bWs,($bLines -join $n),$u8)
& $ruat workbench pack $aGraph $first --workspace $aWs
if($LASTEXITCODE){throw 'Could not create synthetic A workspace.'}
& $ruat workbench pack $bGraph $second --workspace $bWs
if($LASTEXITCODE){throw 'Could not create synthetic B workspace.'}
$prior=$env:RUAT_DRAFT_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'drafts'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-workspace',('"'+$first+'"'),('"'+$second+'"'),('"'+$aGraph+'"'),('"'+$evidence+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native workspace self-test failed ($($p.ExitCode)): $folder"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Inspection harness unexpectedly created recovery storage.'}
    "Native workspace artifacts: $folder"
}finally{
    $env:RUAT_DRAFT_DIR=$prior
}
