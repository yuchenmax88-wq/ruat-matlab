param([Parameter(Mandatory=$true)][string]$AppDirectory,[switch]$EdgeSmoke)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$appDir=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $appDir 'RUAT.Workbench.exe';$cli=Join-Path $appDir 'ruat.exe'
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-scatter-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$utf=[Text.UTF8Encoding]::new($false,$true)
$bom=[Text.UTF8Encoding]::new($true,$true)
$inv=[Globalization.CultureInfo]::InvariantCulture
function At([string]$name){Join-Path $dir $name}
[IO.File]::WriteAllText((At '配对 & XY.csv'),(@(
    '"编号 note","感应, X","输出 ""Y"""',
    '"row, text",2,10','second,-1,7','keep,2,-5','duplicate,2,10','missing,,11',
    'missing,0,','both,,','later,5,5','signed,-0,7','tiny,5e-324,-2e-35',''
)-join ([string][char]13+[char]10)),$bom)
[IO.File]::WriteAllLines((At 'changed.csv'),@('"编号 note","输出 ""Y""","感应, X"','note,10,2'),$utf)
$t=[char]9
[IO.File]::WriteAllLines((At 'constant.tsv'),@("1.25${t}7","1.25${t}7","1.25${t}7"),$utf)
[IO.File]::WriteAllLines((At 'empty.csv'),@('x,y',',7','7,',','),$utf)
[IO.File]::WriteAllLines((At 'extreme.csv'),@('x;y','-1.7976931348623157e308;1.7976931348623157e308',
    '1.7976931348623157e308;-1.7976931348623157e308','0;0'),$utf)
[IO.File]::WriteAllLines((At 'bad.csv'),@('x,y',',NaN'),$utf)
[IO.File]::WriteAllLines((At 'underflow.csv'),@('x,y','1,-1e-999'),$utf)
[IO.File]::WriteAllLines((At 'width.csv'),@('x,y','1,2,3'),$utf)
[IO.File]::WriteAllLines((At 'quote.csv'),@('x,y','1,"2','3"'),$utf)
[IO.File]::WriteAllBytes((At 'utf8-bad.csv'),[byte[]]@(120,44,121,10,49,44,255,10))
[IO.File]::WriteAllText((At 'over-rows.csv'),"x,y"+[char]10+((','+[char]10)*100001),$utf)
$stream=[IO.File]::Open((At 'over-bytes.csv'),[IO.FileMode]::CreateNew)
try{$stream.SetLength(16MB+1)}finally{$stream.Dispose()}
$limit=[Collections.Generic.List[string]]::new()
$limit.Add('x,y')
foreach($i in 0..4095){$limit.Add((($i%17-8).ToString($inv))+','+($i.ToString($inv)))}
[IO.File]::WriteAllLines((At 'limit.csv'),$limit,$utf)
$limit.Add('5,5')
[IO.File]::WriteAllLines((At 'over-pairs.csv'),$limit,$utf)
$a=At '甲.graph';$b=At '乙.graph';$result=At 'native-scatter.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$hash=@{}
Get-ChildItem -LiteralPath $dir -File|ForEach-Object{$hash[$_.FullName]=(Get-FileHash -LiteralPath $_.FullName).Hash}
$draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$appearance=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=At 'not-drafts';$env:RUAT_LAYOUT_DIR=At 'not-layout';$env:RUAT_APPEARANCE_DIR=At 'not-appearance'
    $arg=@('--self-test-scatter',('"'+$dir+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$result+'"'))
    $p=Start-Process -FilePath $app -ArgumentList $arg -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(90000)){throw "Native scatter timed out: $dir"}
        if(Test-Path -LiteralPath $result){Get-Content -LiteralPath $result -Encoding UTF8|Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $result)){throw "Native scatter exit $($p.ExitCode): $dir"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    & node (Join-Path $PSScriptRoot 'test-scatter.mjs') $dir $cli
    if($LASTEXITCODE -ne 0){throw "Independent scatter CLI/native parity failed: $dir"}
    & (Join-Path $PSScriptRoot 'test-scatter-export.ps1') -RunDirectory $dir -Cli $cli -EdgeSmoke:$EdgeSmoke
    foreach($f in $hash.Keys){if((Get-FileHash -LiteralPath $f).Hash -cne $hash[$f]){throw ('Original input changed: '+$f)}}
    foreach($folder in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $folder){throw 'Scatter unexpectedly wrote unrelated local settings.'}
    }
    "Native scatter evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$appearance}

