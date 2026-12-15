param([Parameter(Mandatory=$true)][string]$AppDirectory)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$loc=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $loc 'RUAT.Workbench.exe';$cli=Join-Path $loc 'ruat.exe'
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-categories-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$utf=[Text.UTF8Encoding]::new($false,$true);$bom=[Text.UTF8Encoding]::new($true,$true)
$inv=[Globalization.CultureInfo]::InvariantCulture
function At([string]$leaf){Join-Path $dir $leaf}
function Rows([string]$leaf,[string[]]$lines){[IO.File]::WriteAllLines((At $leaf),$lines,$utf)}
[IO.File]::WriteAllText((At '类别 & 来源.csv'),(@(
    '编号,"标签, 原始"','1,"冷,区"','2,A','3,"冷,区"','4,a','5,"标签""A"','6,""',('7, '+[char]9),'8,','9," A "','10,A',
    ('11,'+[char]0xE9),('12,e'+[char]0x301),('13, '+[char]0xA0),'14,"冷,区"','15,0','16,00','17," x "','18, x ','19,𠮷',''
)-join ([string][char]13+[char]10)),$bom)
Rows 'changed.csv' @('"标签, 原始",编号','x,y')
Rows 'header-only.csv' @('id,status')
Rows 'all-blank.csv' @('id,status','0,','1,""',('2," '+[char]9+'"'))
Rows 'tab-no-header.tsv' @(
    ('0'+[char]9+'"x'+[char]9+'y"'),('1'+[char]9),('2'+[char]9+'"x'+[char]9+'y"'))
Rows 'too-many.csv' (@('id,status')+@(0..32|ForEach-Object {'r,c'+$_.ToString('D2',$inv)}))
Rows 'wide-label.csv' @('id,status',('r,'+('冷'*32)+'a'))
Rows 'malformed.csv' @('id,status','r,"not closed')
[IO.File]::WriteAllText((At 'over-rows.csv'),'id,status'+[char]10+(('r,value'+[char]10)*100001),$utf)
$s=[IO.File]::Open((At 'over-bytes.csv'),[IO.FileMode]::CreateNew)
try{$s.SetLength(16MB+1)}finally{$s.Dispose()}
$limit=[Collections.Generic.List[string]]::new();$limit.Add('id,status')
for($i=0;$i -lt 100000;$i++){$limit.Add('r,c'+($i%32).ToString('D2',$inv))}
[IO.File]::WriteAllLines((At 'limit.csv'),$limit,$utf)
$a=At '甲.graph';$b=At '乙.graph';$e=At 'native-categories.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$hash=@{};Get-ChildItem -LiteralPath $dir -File|ForEach-Object{$hash[$_.FullName]=(Get-FileHash -LiteralPath $_.FullName).Hash}
$draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$theme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=At 'no-drafts';$env:RUAT_LAYOUT_DIR=At 'no-layout';$env:RUAT_APPEARANCE_DIR=At 'no-theme'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-categories',('"'+$dir+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$e+'"')) -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(90000)){throw "Native categories timed out: $dir"}
        if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8|Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e)){throw "Native categories exit $($p.ExitCode): $dir"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    & node (Join-Path $PSScriptRoot 'test-categories.mjs') $dir $cli
    if($LASTEXITCODE -ne 0){throw "Independent category/CLI disagreement: $dir"}
    foreach($f in $hash.Keys){if((Get-FileHash -LiteralPath $f).Hash -cne $hash[$f]){throw ('Changed original input: '+$f)}}
    foreach($path in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $path){throw 'Categories may not alter drafts or theme/layout storage.'}
    }
    "Native category evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$theme}
