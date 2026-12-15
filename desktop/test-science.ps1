param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$root=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $root 'RUAT.Workbench.exe';$cli=Join-Path $root 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Build both native programs first.'}
$work=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-science-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($work)
$numeric=Join-Path $work '光纤 温度合成.csv';$utc=Join-Path $work '时间偏移 样品.csv';$bad=Join-Path $work '重复时刻.csv'
$a=Join-Path $work '工程甲.graph';$b=Join-Path $work '工程乙.graph';$evidence=Join-Path $work 'science-evidence.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\tests\v06_science_temperature.csv'),$numeric,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\tests\v06_science_utc.csv'),$utc,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
[IO.File]::WriteAllText($bad,("time_s,T[K]|0,1|1,2|1,9|" -replace '\|',[string][char]10),[Text.UTF8Encoding]::new($false))
$inputs=@{}
foreach($file in @($numeric,$utc,$bad,$a,$b)){$inputs[$file]=(Get-FileHash -LiteralPath $file).Hash}
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldTheme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $work 'not-drafts'
    $env:RUAT_LAYOUT_DIR=Join-Path $work 'not-layout'
    $env:RUAT_APPEARANCE_DIR=Join-Path $work 'not-appearance'
    $argv=@('--self-test-science',('"'+$numeric+'"'),('"'+$utc+'"'),('"'+$bad+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$evidence+'"'))
    $child=Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -PassThru
    try{
        if(!$child.WaitForExit(90000)){throw "Native science test timed out: $work"}
        if(Test-Path -LiteralPath $evidence){Get-Content -Encoding UTF8 -LiteralPath $evidence | Select-Object -First 1}
        if($child.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native science failed ($($child.ExitCode)): $work"}
    }finally{if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}}
    $native=Get-Content -Encoding UTF8 -LiteralPath $evidence | Select-Object -Skip 1 -First 1 | ConvertFrom-Json
    $raw=& $cli data $numeric 0 8 8
    if($LASTEXITCODE -ne 0){throw 'Independent public data CLI failed.'}
    $public=$raw | ConvertFrom-Json
    $channel=@($public.series | Where-Object {$_.name -ceq 'T10'})
    if($channel.Count -ne 1 -or $native.name -cne 'T10' -or $native.unit -cne $channel[0].unit -or
        $channel[0].distance_m -ne 10 -or $native.valid -ne ($channel[0].envelope.valid | Measure-Object -Sum).Sum -or
        $native.missing -ne ($channel[0].envelope.missing | Measure-Object -Sum).Sum){throw 'Published plot counts, channel or units differ from public CLI.'}
    $peaks=@($channel[0].envelope | ForEach-Object {if($_.min){$_.min};if($_.max){$_.max}} | Sort-Object time_s,value -Unique)
    $shown=@($native.points | Sort-Object time_s,value)
    if($peaks.Count -ne $shown.Count -or $shown.Count -ne 13){throw 'Native trace did not show exactly the discrete extrema.'}
    for($i=0;$i -lt $peaks.Count;$i++){
        if([double]$peaks[$i].time_s -ne [double]$shown[$i].time_s -or [double]$peaks[$i].value -ne [double]$shown[$i].value){
            throw "Timestamp/value parity failure at point $i."
        }
    }
    "PASS all $($shown.Count) native extrema positions and values exactly match public ruat data (14 valid, 2 missing; degC)."
    foreach($file in $inputs.Keys){
        if((Get-FileHash -LiteralPath $file).Hash -cne $inputs[$file]){throw "Source was altered: $file"}
    }
    if((Test-Path -LiteralPath $env:RUAT_DRAFT_DIR) -or (Test-Path -LiteralPath $env:RUAT_LAYOUT_DIR) -or
        (Test-Path -LiteralPath $env:RUAT_APPEARANCE_DIR)){throw 'Native science preview touched unrelated preferences or recovery.'}
    "Native science evidence: $work"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldTheme
}
