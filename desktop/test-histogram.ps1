param([Parameter(Mandatory=$true)][string]$AppDirectory,[string]$MatlabReference)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$loc=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $loc 'RUAT.Workbench.exe';$cli=Join-Path $loc 'ruat.exe'
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-histogram-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$utf=[Text.UTF8Encoding]::new($false,$true);$bom=[Text.UTF8Encoding]::new($true,$true)
$inv=[Globalization.CultureInfo]::InvariantCulture
function At([string]$leaf){Join-Path $dir $leaf}
[IO.File]::WriteAllText((At '实际 & 箱边界.csv'),(@(
    '"编号, 来源","电压 ""读数"""','note,-1','subnormal,-5e-324','negzero,-0','zero,0','below1,0.9999999999999999','edge1,1',
    'above1,1.0000000000000002','edge2,2','edge3,3','below4,3.9999999999999996','last,4','above4,4.000000000000001','missing,','also, ',''
)-join ([string][char]13+[char]10)),$bom)
[IO.File]::WriteAllLines((At 'changed.csv'),@('"电压 ""读数""","编号, 来源"','1,0'),$utf)
[IO.File]::WriteAllLines((At 'ulp.csv'),@('id,signal','a,0.9999999999999999','b,1','c,1.0000000000000002','d,1.0000000000000004','e,1.0000000000000007','f,'),$utf)
$constant=@(0..2|ForEach-Object {'r'+[char]9+'1.25'})
[IO.File]::WriteAllLines((At 'constant.tsv'),$constant,$utf)
[IO.File]::WriteAllLines((At 'empty.csv'),@('id,signal','a,','b,','c,'),$utf)
[IO.File]::WriteAllLines((At 'outside.csv'),@('id,signal','a,-1','b,5','c,'),$utf)
[IO.File]::WriteAllLines((At 'extreme.csv'),@('id,signal','a,-1.7976931348623157e308','b,-1','c,0','d,1','e,1.7976931348623157e308'),$utf)
[IO.File]::WriteAllLines((At 'bad.csv'),@('id,signal','r,NaN'),$utf)
[IO.File]::WriteAllLines((At 'underflow.csv'),@('id,signal','r,1e-999'),$utf)
[IO.File]::WriteAllText((At 'over-rows.csv'),'id,signal'+[char]10+(('r,1'+[char]10)*100001),$utf)
$s=[IO.File]::Open((At 'over-bytes.csv'),[IO.FileMode]::CreateNew)
try{$s.SetLength(16MB+1)}finally{$s.Dispose()}
$limit=[Collections.Generic.List[string]]::new()
$limit.Add('id,signal')
for($i=0;$i -lt 100000;$i++){$limit.Add('r,'+($i%4).ToString($inv))}
[IO.File]::WriteAllLines((At 'limit.csv'),$limit,$utf)
$a=At '甲.graph';$b=At '乙.graph';$e=At 'native-histogram.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$hash=@{};Get-ChildItem -LiteralPath $dir -File|ForEach-Object{$hash[$_.FullName]=(Get-FileHash -LiteralPath $_.FullName).Hash}
$draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$theme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=At 'no-drafts';$env:RUAT_LAYOUT_DIR=At 'no-layout';$env:RUAT_APPEARANCE_DIR=At 'no-theme'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-histogram',('"'+$dir+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$e+'"')) -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(90000)){throw "Native histogram timed out: $dir"}
        if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8|Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e)){throw "Native histogram exit $($p.ExitCode): $dir"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    $checkArgs=@((Join-Path $PSScriptRoot 'test-histogram.mjs'),$dir,$cli)
    if($MatlabReference){$checkArgs+=((Resolve-Path -LiteralPath $MatlabReference).Path)}
    & node @checkArgs
    if($LASTEXITCODE -ne 0){throw "Independent histogram/CLI disagreement: $dir"}
    foreach($f in $hash.Keys){if((Get-FileHash -LiteralPath $f).Hash -cne $hash[$f]){throw ('Changed original input: '+$f)}}
    foreach($path in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $path){throw 'Histograms may not alter draft or theme/layout storage.'}
    }
    "Native histogram evidence: $dir"
}finally{$env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$theme}

