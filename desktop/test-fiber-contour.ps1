param([Parameter(Mandatory=$true)][string]$AppDirectory)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$loc=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $loc 'RUAT.Workbench.exe';$cli=Join-Path $loc 'ruat.exe'
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-fiber-contour-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$utf=[Text.UTF8Encoding]::new($false,$true)
function At([string]$leaf){Join-Path $dir $leaf}
function Make([string]$leaf,[string[]]$data){[IO.File]::WriteAllLines((At ($leaf+'.csv')),$data,$utf)}
$base2=@('idx,A,B','date,2026-12-15,2026-12-14','time,00:00:00,16:00:07Z')
$base3=@('idx,"首测, 温度",第二,末测','date,2026-12-15,2026-12-15,2026-12-14','time,00:00:00,00:00:02+08:00,16:00:08Z')
Make 'plane' ($base3+@('0,0,2,8','3,6,8,14','12,24,26,32'))
Make 'checker' ($base2+@('0,0,4','12,4,0'))
Make 'exact' ($base2+@('0,0,1','12,-1,0'))
Make 'vertex' ($base3+@('0,-1,0,1','3,-1,0,1','12,-1,0,1'))
Make 'plateau' ($base2+@('0,5,5','12,5,5'))
Make 'mask' @('idx,A,B,C,D,E,F,G','date,2026-12-15,2026-12-15,2026-12-15,2026-12-15,2026-12-15,2026-12-15,2026-12-15',
    'time,00:00:00,00:00:02,00:00:07,00:00:09,00:00:15,00:00:20,00:00:50','0,0,0,,0,150,0,0','3,4,4,,4,4,4,4')
Make 'singleton' @('idx,A','date,2026-12-15','time,00:00:00','0,5')
$labels=@(0..511 | ForEach-Object {('T{0:D3}' -f $_)}) -join ','
$dates=@(0..511 | ForEach-Object {'2026-12-15'}) -join ','
$times=@(0..511 | ForEach-Object {('00:{0:D2}:{1:D2}Z' -f [int][Math]::Floor($_/60),($_%60))}) -join ','
$lines=@("idx,$labels","date,$dates","time,$times")
for($distance=1;$distance -le 17;$distance++){
    $values=@(0..511 | ForEach-Object {($distance+$_)%2}) -join ','
    $lines+=("$distance,$values")
}
Make 'limit' $lines[0..18]
Make 'over' $lines
$a=At '等高线甲.graph';$b=At '等高线乙.graph';$e=At 'native-contour.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$hash=@{};Get-ChildItem -LiteralPath $dir -File|ForEach-Object {$hash[$_.FullName]=(Get-FileHash -LiteralPath $_.FullName).Hash}
$draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$theme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=At 'no-drafts';$env:RUAT_LAYOUT_DIR=At 'no-layout';$env:RUAT_APPEARANCE_DIR=At 'no-theme'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-fiber-contour',('"'+$dir+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$e+'"')) -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(120000)){throw "Native fiber contour timed out: $dir"}
        if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8 | Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e)){throw "Native fiber contour exit $($p.ExitCode): $dir"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    & node (Join-Path $PSScriptRoot 'test-fiber-contour.mjs') $dir $cli
    if($LASTEXITCODE -ne 0){throw "Independent contour/CLI disagreement: $dir"}
    foreach($f in $hash.Keys){if((Get-FileHash -LiteralPath $f).Hash -cne $hash[$f]){throw ('Original modified: '+$f)}}
    foreach($path in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $path){throw 'Contour must not edit unrelated preference or draft directories.'}
    }
    "Native fiber contour evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$theme}
