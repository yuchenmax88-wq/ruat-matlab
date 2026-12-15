param([Parameter(Mandatory=$true)][string]$AppDirectory,[switch]$EdgeSmoke)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$loc=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $loc 'RUAT.Workbench.exe';$cli=Join-Path $loc 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Build the native overlay preview first.'}
$run=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-overlay-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($run)
$utf=[Text.UTF8Encoding]::new($false,$true)
$numeric=Join-Path $run '两条 & 叠图.csv';$empty=Join-Path $run '仅缺测 UTC.csv';$dense=Join-Path $run '完整上限.csv'
$a=Join-Path $run '测试甲.graph';$b=Join-Path $run '测试乙.graph';$e=Join-Path $run 'native-overlay.txt'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
[IO.File]::WriteAllLines($numeric,@(
    'time_s,Feed[V],Ref[V],Backup[V],Aux[V],Extra[V],Temp[degC],Milli[mV],Empty[V]',
    '0,1,1,12,4,1,20,1000,','0.1,2,1,13,5,2,21,2000,','1,100,0,14,6,3,22,3000,',
    '1.2,3,5,15,7,4,23,4000,','1.3,4,6,16,8,5,24,5000,','2,,20,17,9,6,25,6000,',
    '2.4,8,21,18,10,7,26,7000,','3,9,150,19,11,8,27,8000,','4,10,1,20,12,9,28,9000,'
),$utf)
[IO.File]::WriteAllLines($empty,@('timestamp,A[K],B[K]','2026-12-15T08:00:00+08:00,,','2026-12-15T00:00:00.5Z,,'),$utf)
$bounds=@('time_s,A[V],B[V],C[V],D[V]')
$invariant=[Globalization.CultureInfo]::InvariantCulture
$bounds+=@(0..511|ForEach-Object { (([double]$_/2).ToString($invariant))+','+$_+','+($_+600)+','+($_+1200)+','+($_+1800) })
[IO.File]::WriteAllLines($dense,$bounds,$utf)
$before=@{}
foreach($file in @($numeric,$empty,$dense,$a,$b)){$before[$file]=(Get-FileHash -LiteralPath $file).Hash}
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldAppearance=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $run 'unused-drafts';$env:RUAT_LAYOUT_DIR=Join-Path $run 'unused-layout'
    $env:RUAT_APPEARANCE_DIR=Join-Path $run 'unused-appearance'
    $arg=@('--self-test-overlay',('"'+$numeric+'"'),('"'+$empty+'"'),('"'+$dense+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$run+'"'),('"'+$e+'"'))
    $p=Start-Process -FilePath $app -ArgumentList $arg -WindowStyle Hidden -PassThru
    try{
        if(!$p.WaitForExit(90000)){throw "Native overlay timed out: $run"}
        if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8|Select-Object -First 1}
        if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e)){throw "Native overlay exit $($p.ExitCode): $run"}
    }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
    $native=Get-Content -LiteralPath $e -Encoding UTF8 | Select-Object -Skip 1 -First 1|ConvertFrom-Json
    $reference=& $cli data $numeric 0 4 4
    if($LASTEXITCODE -ne 0){throw 'Public numeric CLI failed.'}
    $regular=$reference|ConvertFrom-Json
    if($native.axis -cne $regular.time_axis -or $native.start -ne $regular.window.start_s -or $native.end -ne $regular.window.end_s -or
        $native.series.Count -ne 2 -or $native.min -ne 0 -or $native.max -ne 150){throw 'Wrong common time/value domain.'}
    $points=0;$segments=0
    foreach($series in $native.series){
        $model=@($regular.series|Where-Object {$_.name -ceq $series.name})
        if($model.Count -ne 1 -or $model[0].unit -cne $native.unit -or $series.valid -ne $model[0].statistics.valid -or
            $series.missing -ne $model[0].statistics.missing){throw 'Different unit or counts from public channel.'}
        $pts=@();$links=@();$gaps=@();$prior=$null
        for($j=0;$j -lt $model[0].envelope.Count;$j++){
            $bin=$model[0].envelope[$j]
            if($bin.missing){$gaps+=@($j);$prior=$null}
            if(!$bin.valid){continue}
            $retained=if($bin.min.time_s -eq $bin.max.time_s){@($bin.min)}else{@($bin.min,$bin.max)|Sort-Object time_s}
            $kind=if($bin.missing){'MixedGap'}elseif($bin.valid -eq 1 -or ($bin.valid -eq 2 -and $retained.Count -eq 2)){'Exact'}else{'Envelope'}
            foreach($point in $retained){$pts+=@([ordered]@{t=$point.time_s;v=$point.value;kind=$kind;bin=$j})}
            if($kind -ne 'Exact'){$prior=$null;continue}
            if($null -ne $prior){$links+=,@($prior.time_s,$prior.value,$retained[0].time_s,$retained[0].value)}
            if($retained.Count -eq 2){$links+=,@($retained[0].time_s,$retained[0].value,$retained[1].time_s,$retained[1].value)}
            $prior=$retained[-1]
        }
        if($series.points.Count -ne $pts.Count -or $series.lines.Count -ne $links.Count -or
            ($series.gaps -join ',') -cne ($gaps -join ',')){throw 'Wrong split or gap marker budget.'}
        for($i=0;$i -lt $pts.Count;$i++){
            $a0=$series.points[$i];$b0=$pts[$i]
            if($a0.kind -cne $b0.kind -or $a0.bin -ne $b0.bin -or
                [BitConverter]::DoubleToInt64Bits([double]$a0.t) -ne [BitConverter]::DoubleToInt64Bits([double]$b0.t) -or
                [BitConverter]::DoubleToInt64Bits([double]$a0.v) -ne [BitConverter]::DoubleToInt64Bits([double]$b0.v)){throw 'Actual marker differs from public extrema/times.'}
        }
        for($j=0;$j -lt $links.Count;$j++){if(($series.lines[$j] -join ',') -cne ($links[$j] -join ',')){throw 'Renderer links across an unverified section.'}}
        $points+=$pts.Count;$segments+=$links.Count
    }
    if(Test-Path -LiteralPath (Join-Path $run 'must-not-export.svg')){throw 'Overlay accidentally wrote a misleading single image.'}
    foreach($file in $before.Keys){if((Get-FileHash -LiteralPath $file).Hash -cne $before[$file]){throw "Changed source: $file"}}
    foreach($dir in @($env:RUAT_DRAFT_DIR,$env:RUAT_LAYOUT_DIR,$env:RUAT_APPEARANCE_DIR)){
        if(Test-Path -LiteralPath $dir){throw 'Overlay unexpectedly touched user state.'}
    }
    "PASS overlay CLI parity: $points exact marker positions, $segments valid links and channel-specific missing lanes. UTC/missing-only and 2048 marker cap passed natively."
    & (Join-Path $PSScriptRoot 'test-overlay-export.ps1') -RunDirectory $run -Cli $cli -Numeric $numeric -Empty $empty -Dense $dense -EdgeSmoke:$EdgeSmoke
    "Native overlay evidence: $run"
}finally{$env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldAppearance}
