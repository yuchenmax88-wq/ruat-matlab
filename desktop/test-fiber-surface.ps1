param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$root=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $root 'RUAT.Workbench.exe';$cli=Join-Path $root 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Build both native programs first.'}
$run=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-fiber-surface-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($run)
$wide=Join-Path $run '光纤 三维样例.csv';$over=Join-Path $run '只支持二维的样例.csv'
$a=Join-Path $run '工程甲.graph';$b=Join-Path $run '工程乙.graph'
$evidence=Join-Path $run 'fiber-surface-evidence.txt';$bitmap=Join-Path $run 'synthetic-test-paint.png'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\tests\v06_legacy_native_wide.csv'),$wide,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$b,$false)
$labels=@(0..511 | ForEach-Object {('T{0:D3}' -f $_)}) -join ','
$dates=@(0..511 | ForEach-Object {'2026-12-14'}) -join ','
$times=@(0..511 | ForEach-Object {('00:{0:D2}:{1:D2}Z' -f [int][Math]::Floor($_/60),($_%60))}) -join ','
$lines=@("label,$labels","date,$dates","clock,$times")
for($distance=1;$distance -le 17;$distance++){
    $values=@(0..511 | ForEach-Object {$distance+$_}) -join ','
    $lines+=("$distance,$values")
}
[IO.File]::WriteAllLines($over,$lines,[Text.UTF8Encoding]::new($false,$true))
$inputs=@{}
foreach($file in @($wide,$over,$a,$b)){$inputs[$file]=(Get-FileHash -LiteralPath $file).Hash}
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldTheme=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $run 'not-drafts'
    $env:RUAT_LAYOUT_DIR=Join-Path $run 'not-layout'
    $env:RUAT_APPEARANCE_DIR=Join-Path $run 'not-appearance'
    $argv=@('--self-test-fiber-surface',('"'+$wide+'"'),('"'+$over+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$evidence+'"'),('"'+$bitmap+'"'))
    $child=Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -PassThru
    try{
        if(!$child.WaitForExit(90000)){throw "Native fiber surface test timed out: $run"}
        if(Test-Path -LiteralPath $evidence){Get-Content -Encoding UTF8 -LiteralPath $evidence | Select-Object -First 1}
        if($child.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence) -or !(Test-Path -LiteralPath $bitmap)){
            throw "Native fiber surface failed ($($child.ExitCode)): $run"
        }
    }finally{if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}}
    $picks=@(Get-Content -Encoding UTF8 -LiteralPath $evidence | Select-Object -Skip 1 -First 1 | ConvertFrom-Json)
    $result=& $cli legacy-fiber $wide 10 68 '+08:00' degC '-' 6 0 100
    if($LASTEXITCODE -ne 0){throw 'Independent legacy-fiber CLI failed.'}
    $canonical=@($result | ConvertFrom-Csv)
    if($picks.Count -ne 3 -or $canonical.Count -ne 236){throw 'Expected three selected source cells from the 59 × 4 grid.'}
    foreach($pick in $picks){
        $other=@($canonical | Where-Object {
            [int]$_.source_sheet_row -eq [int]$pick.row -and [double]$_.time_s -eq [double]$pick.time_s
        })
        if($other.Count -ne 1 -or $other[0].origin -cne $pick.origin -or $other[0].unit -cne $pick.unit -or
            [double]$other[0].distance_m -ne [double]$pick.distance_m){throw '3D picks lost exact physical identity or provenance.'}
        foreach($field in @('original','projected','left_s','right_s')){
            if($null -eq $pick.$field){if(![string]::IsNullOrEmpty($other[0].$field)){throw "3D pick lost $field."}}
            elseif([string]::IsNullOrEmpty($other[0].$field) -or
                [BitConverter]::DoubleToInt64Bits([double]$pick.$field) -ne [BitConverter]::DoubleToInt64Bits([double]$other[0].$field)){
                throw "3D pick mismatched $field."
            }
        }
    }
    'PASS native 3D source cell readouts: suspect, explicit estimate, and missing agree exactly with the public CLI.'
    foreach($source in $inputs.Keys){
        if((Get-FileHash -LiteralPath $source).Hash -cne $inputs[$source]){throw "Source was altered: $source"}
    }
    if((Test-Path -LiteralPath $env:RUAT_DRAFT_DIR) -or (Test-Path -LiteralPath $env:RUAT_LAYOUT_DIR) -or
        (Test-Path -LiteralPath $env:RUAT_APPEARANCE_DIR)){throw 'The native surface touched unrelated preferences or recovery.'}
    "Native fiber surface evidence: $run"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldTheme
}
