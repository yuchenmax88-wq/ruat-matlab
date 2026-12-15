param(
    [Parameter(Mandatory=$true)][string] $AppDirectory,
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string] $AppSha256,
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string] $CliSha256
)
# Single synthetic V0.5 trace. Run only with an approved real Workbench + Rust
# pair; explicitly supply the full hashes of the exact candidate on both sides.
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$utf8=[Text.UTF8Encoding]::new($false,$true)
$lf=[string][char]10
$tab=[string][char]9
$crlf=[string][char]13+[char]10
$ordinal=[StringComparison]::OrdinalIgnoreCase

function Assert-LocalPlain([string]$Path) {
    if ($Path -notmatch '^[A-Za-z]:\\') { throw "A native absolute local path is required: $Path" }
    $absolute=[IO.Path]::GetFullPath($Path)
    if ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($absolute)).DriveType -ne [IO.DriveType]::Fixed) {
        throw "No network or removable filesystem for this trace: $absolute"
    }
    for($p=$absolute;!([String]::IsNullOrEmpty($p));$p=[IO.Path]::GetDirectoryName($p)){
        if(Test-Path -LiteralPath $p){
            $item=Get-Item -Force -LiteralPath $p
            if(($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0){throw "Redirected path: $p"}
        }
    }
    return $absolute
}

function Child([string]$Path) {
    $absolute=Assert-LocalPlain $Path
    if(!$absolute.StartsWith($prefix,$ordinal)){throw "Not in the private fixture: $absolute"}
    return $absolute
}

function Sha([string]$Path){ (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash }
function Assert-Shas {
    foreach($item in $immutable.GetEnumerator()){
        if(!(Test-Path -LiteralPath $item.Key -PathType Leaf) -or (Sha (Assert-LocalPlain $item.Key)) -ne $item.Value){
            throw "Frozen input or candidate changed: $($item.Key)"
        }
    }
}

function Write-New([string]$path,[byte[]]$data) {
    $path=Child $path
    $file=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{ $file.Write($data,0,$data.Length);$file.Flush($true) }
    finally{ $file.Dispose() }
}

function Equal-Bytes([byte[]]$left,[byte[]]$right,[string]$why) {
    if([Convert]::ToBase64String($left) -cne [Convert]::ToBase64String($right)){throw $why}
}

function Archive-Line([byte[]]$bytes,[ref]$cursor) {
    $start=[int]$cursor.Value
    while($cursor.Value -lt $bytes.Length -and $bytes[$cursor.Value] -ne 10){
        if($cursor.Value-$start -ge 80 -or $bytes[$cursor.Value] -lt 32 -or $bytes[$cursor.Value] -gt 126){
            throw 'Invalid synthetic archive frame header.'
        }
        $cursor.Value++
    }
    if($cursor.Value -ge $bytes.Length){throw 'Unterminated archive frame header.'}
    $count=$cursor.Value-$start
    $cursor.Value++
    return [Text.Encoding]::ASCII.GetString($bytes,$start,$count)
}

# Test-only payload extraction: exact UTF8 length framing, no generic
# model/workspace parser or re-serialization for assertions.
function Synthetic-Assets([string]$path) {
    $path=Child $path
    $item=Get-Item -LiteralPath $path
    if($item.PSIsContainer -or $item.Length -gt 1048576){throw 'Not the small synthetic archive.'}
    [byte[]]$bytes=[IO.File]::ReadAllBytes($path)
    $at=0
    if((Archive-Line $bytes ([ref]$at)) -cne 'ruat-workbench 1'){throw 'Wrong synthetic archive version.'}
    $parts=[ordered]@{}
    foreach($role in @('model','workspace')){
        $header=Archive-Line $bytes ([ref]$at)
        if($header -cnotmatch "^$role ([1-9][0-9]{0,6})$"){throw "Wrong, extra or reversed asset role: $header"}
        $length=[int]$Matches[1]
        if($length -gt $bytes.Length-$at-1){throw 'Truncated asset bytes.'}
        $payload=[byte[]]::new($length)
        [Array]::Copy($bytes,$at,$payload,0,$length)
        $at+=$length
        if($bytes[$at] -ne 10){throw 'Missing exact asset delimiter.'}
        $at++
        [void]$utf8.GetCharCount($payload)
        $parts[$role]=$payload
    }
    if((Archive-Line $bytes ([ref]$at)) -cne 'end' -or $at -ne $bytes.Length){throw 'Unexpected reference or unrelated trailing asset.'}
    return $parts
}

function Independent-Ans([string]$archive,[string]$expected) {
    [void](Synthetic-Assets $archive)
    $start=[Diagnostics.ProcessStartInfo]::new($cli)
    $start.Arguments='workbench session-workspace "show ans"'
    $start.WorkingDirectory=$run
    $start.UseShellExecute=$false;$start.CreateNoWindow=$true
    $start.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
    $start.RedirectStandardInput=$true;$start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true
    $start.StandardOutputEncoding=$utf8;$start.StandardErrorEncoding=$utf8
    $process=[Diagnostics.Process]::Start($start)
    try{
        $stdout=$process.StandardOutput.ReadToEndAsync()
        $stderr=$process.StandardError.ReadToEndAsync()
        $bytes=[IO.File]::ReadAllBytes((Child $archive))
        $pipe=$process.StandardInput.BaseStream
        $pipe.Write($bytes,0,$bytes.Length)
        $pipe.Dispose()
        if(!$process.WaitForExit(15000)){throw 'Independent saved ans query timed out.'}
        $out=$stdout.GetAwaiter().GetResult()
        $err=$stderr.GetAwaiter().GetResult()
        if($process.ExitCode -ne 0 -or $err){throw "Independent ans query failed: $err"}
        $value=$out|ConvertFrom-Json
        if($value.schema -ne 1 -or $value.operation -cne 'workspace-query' -or $value.status -cne 'ok' -or
            $value.origin -cne 'attached' -or $value.result.kind -cne 'slice' -or
            $value.result.item.name -cne 'ans' -or $null -ne $value.result.item.unit -or
            $value.result.rows -ne 1 -or $value.result.cols -ne 1 -or @($value.result.real).Count -ne 1 -or
            $value.result.real[0] -cne $expected){throw "Actual saved ans is not $expected."}
        Write-Host "PASS independent saved ans $expected with unknown unit: $([IO.Path]::GetFileName($archive))"
    }finally{
        if(!$process.HasExited){$process.Kill();[void]$process.WaitForExit(5000)}
        $process.Dispose()
    }
}

function Native([string]$mode,[string]$evidence) {
    Assert-Shas
    $evidence=Child $evidence
    if(Test-Path -LiteralPath $evidence){throw 'Native evidence creation is new-only.'}
    $arguments=@('--self-test-gain',$mode,('"' + $a + '"'),('"' + $b + '"'),
        ('"' + $aModel + '"'),('"' + $a1 + '"'),('"' + $evidence + '"'))
    $child=Start-Process -FilePath $app -ArgumentList $arguments -WorkingDirectory $run -WindowStyle Hidden -PassThru
    try{
        if(!$child.WaitForExit(90000)){throw "Native trace timed out: $mode"}
        if(!(Test-Path -LiteralPath $evidence -PathType Leaf)){throw "Missing native evidence: $mode (exit $($child.ExitCode))"}
        $notes=[IO.File]::ReadAllLines((Child $evidence),$utf8)
        $notes|ForEach-Object{Write-Host $_}
        if($child.ExitCode -ne 0 -or $notes.Length -lt 2 -or $notes[0] -cne "Mode: $mode; PID: $($child.Id)" -or
            !($notes[-1] -cmatch '^PASS native V0.5 trace trace-(exercise|reopen) assertions: [1-9][0-9]*$')){
            throw "Missing full native completion: $mode"
        }
        return $child.Id
    }finally{
        if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}
        $child.Dispose()
    }
}



function Exact-Double([object]$raw,[double]$want,[string]$label) {
    $v=if($raw -is [string]){
        [double]::Parse($raw,[Globalization.NumberStyles]::Float,[Globalization.CultureInfo]::InvariantCulture)
    }else{[double]$raw}
    if([BitConverter]::DoubleToInt64Bits($v) -ne [BitConverter]::DoubleToInt64Bits($want)){
        throw "$label expected $want, got $v"
    }
}
function Checked-Wave([string]$path,[string]$case,[double]$y) {
    $path=Child $path
    [void](Synthetic-Assets $path)
    $dest=Child (Join-Path $run $case)
    if(Test-Path -LiteralPath $dest){throw "Independent export directory exists: $dest"}
    $raw=& $cli workbench run $path $dest
    $status=$LASTEXITCODE
    $report=$raw|ConvertFrom-Json
    if($status -ne 3 -or $report.kind -cne 'ruat-workbench-run' -or $report.status -cne 'unchecked' -or
        $report.point_checks -cne 'unchecked' -or $report.reference.status -cne 'unchecked' -or
        $report.preview.samples -ne 4 -or @($report.preview.time_s).Count -ne 4 -or
        @($report.preview.channels).Count -ne 2){throw "$case did not produce a full unchecked/3, two-channel four-point trace."}
    [double[]]$times=@(0.0,0.1,0.2,0.3)
    $csv=Join-Path $dest 'waveforms.csv'
    $file=Get-Item -LiteralPath (Child $csv)
    if($file.PSIsContainer -or $file.Length -gt 4096){throw 'Unexpected exported synthetic waveform.'}
    $lines=[IO.File]::ReadAllLines($csv,$utf8)
    if($lines.Count -ne 5 -or $lines[0] -cne 'time_s,y_V,z_V'){throw "Bad wave csv lengths or units in $case."}
    $channelY=@($report.preview.channels|Where-Object {$_.name -ceq 'y'})
    $channelZ=@($report.preview.channels|Where-Object {$_.name -ceq 'z'})
    foreach($selected in @($channelY[0],$channelZ[0])){
        if($null -eq $selected -or $selected.unit -cne 'V' -or @($selected.values).Count -ne 4){
            throw 'Wrong expected scope or volts in CLI preview.'
        }
    }
    for($i=0;$i -lt 4;$i++){
        $row=$lines[$i+1].Split(',')
        if($row.Length -ne 3){throw "Malformed CLI waveform $case row $i."}
        Exact-Double $row[0] $times[$i] "$case CSV time $i"
        Exact-Double $row[1] $y "$case CSV y $i V"
        Exact-Double $row[2] 6.0 "$case CSV z $i V"
        Exact-Double $report.preview.time_s[$i] $times[$i] "$case preview time $i"
        Exact-Double $channelY[0].values[$i] $y "$case preview y $i V"
        Exact-Double $channelZ[0].values[$i] 6.0 "$case preview z $i V"
    }
    $exportJson=Child (Join-Path $dest 'result.json')
    if(!(Test-Path -LiteralPath $exportJson -PathType Leaf)){throw "Missing actual CLI result.json for $case"}
    Write-Host "PASS ${case}: four exact times, y=$y V and z=6 V in both full export and preview; unchecked/3."
    return [ordered]@{status=$status;csv_sha256=(Sha $csv);result_sha256=(Sha $exportJson)}
}

$root=Assert-LocalPlain $AppDirectory
$app=Assert-LocalPlain (Join-Path $root 'RUAT.Workbench.exe')
$cli=Assert-LocalPlain (Join-Path $root 'ruat.exe')
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf) -or
    (Sha $app) -ne $AppSha256 -or (Sha $cli) -ne $CliSha256){throw 'The app/CLI pair does not match the requested source snapshot.'}
$temp=Assert-LocalPlain ([IO.Path]::GetTempPath())
$run=Assert-LocalPlain (Join-Path $temp ('ruat-v05-loop-'+[Guid]::NewGuid().ToString('N')))
if(!([IO.Path]::GetDirectoryName($run) -ieq $temp.TrimEnd('\')) -or (Test-Path -LiteralPath $run)){
    throw 'Need a previously absent direct child of the fixed-volume Temp.'
}
[void][IO.Directory]::CreateDirectory($run)
$prefix=$run.TrimEnd('\')+'\'
[void](Assert-LocalPlain $run)

function New-ChildDir([string]$leaf) {
    $path=Child (Join-Path $run $leaf)
    if(Test-Path -LiteralPath $path){throw "Fixture subdirectory already exists: $path"}
    [void][IO.Directory]::CreateDirectory($path)
    return (Child $path)
}
$da=New-ChildDir 'A original'
$db=New-ChildDir 'B independent'
$dc=New-ChildDir 'A1 moved'
$a=Child (Join-Path $da 'same name.ruaw')
$b=Child (Join-Path $db 'same name.ruaw')
$a1=Child (Join-Path $dc 'A1 after native Gain edit.ruaw')
$aModel=Child (Join-Path $da 'original model.graph')
$bModel=Child (Join-Path $db 'original model.graph')
$aWs=Child (Join-Path $da 'saved workspace.workspace')
$bWs=Child (Join-Path $db 'saved workspace.workspace')
$factor='gain V'+$tab+'3  # 旧值'
$replacement='gain V'+$tab+'4.25  # 旧值'
$line='  block triple'+$tab+$factor+'；𠮷，只改字面数'
$model=(@('# synthetic graph with Unicode and CRLF 𠮷','ruat-graph 1','time 0.1 0.3',
    'block u constant mV 2000','block untouched gain V 3 # unchanged z',$line,
    'block y scope V','block z scope V','wire u untouched','wire u triple',
    'wire triple y','wire untouched z') -join $crlf)+$crlf
$bSource=$model.Replace($factor,'gain V'+$tab+'5  # B独立')
if($model -ceq $bSource){throw 'B must be an independent graph fixture.'}
$withBom=[Text.UTF8Encoding]::new($true,$true)
[byte[]]$aModelBytes=$withBom.GetPreamble()+$utf8.GetBytes($model)
[byte[]]$bModelBytes=$withBom.GetPreamble()+$utf8.GetBytes($bSource)
[byte[]]$aWorkspaceBytes=$utf8.GetBytes((@('ruat-workspace 2',
    (@('var','Big','2','2','1,2,3,4') -join $tab),
    (@('var','ans','1','1','17') -join $tab),
    ('history'+$tab+'Injected = 99'),'') -join $lf))
[byte[]]$bWorkspaceBytes=$utf8.GetBytes((@('ruat-workspace 2',
    (@('var','Big','2','2','12,13,14,15') -join $tab),
    (@('var','ans','1','1','71') -join $tab),
    ('history'+$tab+'Injected = 106'),'') -join $lf))
Write-New $aModel $aModelBytes;Write-New $bModel $bModelBytes
Write-New $aWs $aWorkspaceBytes;Write-New $bWs $bWorkspaceBytes

$immutable=[ordered]@{}
$immutable[$app]=$AppSha256.ToUpperInvariant()
$immutable[$cli]=$CliSha256.ToUpperInvariant()
foreach($input in @($aModel,$bModel,$aWs,$bWs)){$immutable[$input]=Sha $input}
Assert-Shas
foreach($fixture in @(@{model=$aModel;workspace=$aWs;project=$a},@{model=$bModel;workspace=$bWs;project=$b})){
    if(Test-Path -LiteralPath $fixture.project){throw 'Synthetic pack will create only a new project.'}
    $packText=& $cli workbench pack $fixture.model $fixture.project --workspace $fixture.workspace
    $packExit=$LASTEXITCODE
    $packText|Write-Host
    if($packExit -ne 0){throw "Could not prepare the genuine graph and attached workspace package (exit $packExit)."}
    $immutable[$fixture.project]=Sha $fixture.project
}
$aPack=Synthetic-Assets $a
$bPack=Synthetic-Assets $b
Equal-Bytes $aPack.model $aModelBytes 'A model bytes changed when initially packed.'
Equal-Bytes $bPack.model $bModelBytes 'B model bytes changed when initially packed.'
Equal-Bytes $aPack.workspace $aWorkspaceBytes 'A workspace bytes changed when initially packed.'
Equal-Bytes $bPack.workspace $bWorkspaceBytes 'B workspace bytes changed when initially packed.'

$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldAppearance=$env:RUAT_APPEARANCE_DIR
try{
    $env:RUAT_DRAFT_DIR=Child (Join-Path $run 'only local synthetic drafts')
    $env:RUAT_LAYOUT_DIR=Child (Join-Path $run 'isolated no layout writes')
    $env:RUAT_APPEARANCE_DIR=Child (Join-Path $run 'isolated no appearance writes')
    $beforePid=Native 'trace-exercise' (Child (Join-Path $run 'trace-exercise.txt'))
    $a1Pack=Synthetic-Assets $a1
    [byte[]]$expectedModel=$utf8.GetBytes($utf8.GetString($aModelBytes).Replace($factor,$replacement))
    if([Convert]::ToBase64String($expectedModel) -ceq [Convert]::ToBase64String($aModelBytes)){
        throw 'Synthetic single-token replacement expectation was not constructed.'
    }
    Equal-Bytes $a1Pack.model $expectedModel 'A1 changed a different model byte than the single literal.'
    Equal-Bytes $a1Pack.workspace $aWorkspaceBytes 'A1 changed the independent workspace, ans or inert history bytes.'
    $immutable[$a1]=Sha $a1
    $afterPid=Native 'trace-reopen' (Child (Join-Path $run 'trace-reopen.txt'))
    if($beforePid -eq $afterPid){throw 'New-process reopen did not produce the independent recorded process identity.'}

    $before=Checked-Wave $a 'A CLI original' 6
    $after=Checked-Wave $a1 'A1 CLI native edit' 8.5
    $aside=Checked-Wave $b 'B CLI unchanged' 10
    Independent-Ans $a '17'
    Independent-Ans $a1 '17'
    Independent-Ans $b '71'
    Assert-Shas
    if((Test-Path -LiteralPath $env:RUAT_LAYOUT_DIR) -or (Test-Path -LiteralPath $env:RUAT_APPEARANCE_DIR)){
        throw 'The trace unexpectedly wrote non-project preferences.'
    }
    $summary=[ordered]@{
        status='pass';test='one synthetic graph+attached-workspace V0.5 native flow';native_pids=@($beforePid,$afterPid)
        workbench_sha256=$immutable[$app];cli_sha256=$immutable[$cli]
        A_sha256=$immutable[$a];A1_sha256=$immutable[$a1];B_sha256=$immutable[$b];workspace_fixture_sha256=$immutable[$aWs]
        native_exercise_sha256=(Sha (Join-Path $run 'trace-exercise.txt'));native_reopen_sha256=(Sha (Join-Path $run 'trace-reopen.txt'))
        A_CLI=$before;A1_CLI=$after;B_CLI=$aside
    }
    $summaryFile=Child (Join-Path $run 'v05-loop-evidence.json')
    Write-New $summaryFile ($utf8.GetBytes(($summary|ConvertTo-Json -Depth 5)+$lf))
    "PASS V0.5 same-project loop [$run] evidence sha256 $(Sha $summaryFile)"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft
    $env:RUAT_LAYOUT_DIR=$oldLayout
    $env:RUAT_APPEARANCE_DIR=$oldAppearance
}

# An unchecked successful CLI run reports 3. Never propagate that as the harness result.
exit 0
