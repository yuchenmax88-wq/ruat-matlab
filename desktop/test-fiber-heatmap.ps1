param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$loc=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $loc 'RUAT.Workbench.exe';$cli=Join-Path $loc 'ruat.exe'
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-fiber-heatmap-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$utf=[Text.UTF8Encoding]::new($false,$true)
function At([string]$leaf){Join-Path $dir $leaf}
function Make([string]$leaf,[string[]]$data){[IO.File]::WriteAllLines((At ($leaf+'.csv')),$data,$utf)}
Make 'irregular' @('idx,"首测, 光纤",第2测,第3测,末测','date,2026-12-15,2026-12-15,2026-12-14,2026-12-15',
    'time,00:00:00,00:00:02+08:00,16:00:07Z,00:00:08','0,1,2,,9','3,3,150,3,5','12,8,,,4')
Make 'singleton' @('idx,一测','date,2026-12-15','time,00:00:00','14,3')
Make 'unobserved' @('idx,A,B,C','date,2026-12-15,2026-12-15,2026-12-15',
    'time,00:00:00,00:00:03,00:00:07','0,150,,-200')
Make 'subpixel' @('idx,A,B,C','date,2026-12-15,2026-12-15,2026-12-15',
    'time,00:00:00,00:00:00.000001,00:00:10','0,1,2,3','20,1,2,3')
Make 'collapsed' @('idx,A,B','date,2026-12-15,2026-12-15','time,00:00:00,00:00:04',
    '0,1,2','5e-324,2,3','1e308,3,4')
$labels=@(0..511 | ForEach-Object {('T{0:D3}' -f $_)}) -join ','
$dates=@(0..511 | ForEach-Object {'2026-12-15'}) -join ','
$times=@(0..511 | ForEach-Object {('00:{0:D2}:{1:D2}Z' -f [int][Math]::Floor($_/60),($_%60))}) -join ','
$lines=@("idx,$labels","date,$dates","time,$times")
for($distance=1;$distance -le 17;$distance++){
    $values=@(0..511 | ForEach-Object {$distance+$_}) -join ','
    $lines+=("$distance,$values")
}
Make 'limit' $lines[0..18]
Make 'over' $lines
$a=At '热图甲.graph';$b=At '热图乙.graph';$e=At 'native-heatmap.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$hash=@{};Get-ChildItem -LiteralPath $dir -File|ForEach-Object {$hash[$_.FullName]=(Get-FileHash -LiteralPath $_.FullName).Hash}
$draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$theme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=At 'no-drafts';$env:RUAT_LAYOUT_DIR=At 'no-layout';$env:RUAT_APPEARANCE_DIR=At 'no-theme'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-fiber-heatmap',('"'+$dir+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$e+'"')) -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(110000)){throw "Native fiber heatmap timed out: $dir"}
        if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8 | Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e)){throw "Native fiber heatmap exit $($p.ExitCode): $dir"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    & node (Join-Path $PSScriptRoot 'test-fiber-heatmap.mjs') $dir $cli
    if($LASTEXITCODE -ne 0){throw "Independent heatmap/CLI disagreement: $dir"}
    foreach($f in $hash.Keys){if((Get-FileHash -LiteralPath $f).Hash -cne $hash[$f]){throw ('Original modified: '+$f)}}
    foreach($path in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $path){throw 'Heatmap must not edit unrelated preference or draft directories.'}
    }
    "Native fiber heatmap evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$theme}
