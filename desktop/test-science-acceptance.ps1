#requires -Version 7.2
# 06-A only: place beside the seven original desktop scripts, run from a trusted staged tree.
# pwsh -NoProfile -File ./desktop/test-science-acceptance.ps1 -SelfTest    # no processes or files
# pwsh -NoProfile -File ./desktop/test-science-acceptance.ps1 -AppDirectory <one build> -RunDirectory <new child of Temp>
# Exit 0 = ten bounded rows; 2 = incomplete; 1 = failure. No EdgeSmoke, MATLAB, download, or build.
[CmdletBinding(DefaultParameterSetName='Run')]
param(
    [Parameter(Mandatory,ParameterSetName='Run')][string]$AppDirectory,
    [Parameter(Mandatory,ParameterSetName='Run')][string]$RunDirectory,
    [Parameter(Mandatory,ParameterSetName='Self')][switch]$SelfTest
)
$ErrorActionPreference='Stop'
# Entry, native first line, native file, independent verifier output, per-class keys.
$cases=[ordered]@{
    science=@('science','science-evidence.txt','^PASS all 13 native extrema positions and values exactly match public ruat data ',@('line','logY'))
    scatter=@('XY scatter','native-scatter.txt','^PASS independent XY public CLI and native preview: 4109 exact original paired observations,',@('scatter','polar'))
    categories=@('category','native-categories.txt','^Independent native/public CLI/known-label oracle: 5 fixtures, 100025 source rows, 45 exact category identities;',@('bar'))
    histogram=@('histogram','native-histogram.txt','^PASS independent histogram CLI and native: 100034 raw rows, 100020 included counts, 7 exact reference histograms,',@('histogram'))
    'fiber-heatmap'=@('fiber heatmap','native-heatmap.txt','^Independent native/CLI match: 8226 original physical cells across 6 cases,',@('heatmap'))
    'fiber-contour'=@('fiber contour','native-contour.txt','^Independent native/CLI contour: 8 cases, 15343 segments validated ',@('contour'))
    overlay=@('multichannel overlay','native-overlay.txt','^PASS overlay CLI parity: 14 exact marker positions, 5 valid links ',@('dualY','smallMultiples'))
}
$scope=@{
    line='T10 degC, 14 valid + 2 missing; 13 extrema, no dense/gap bridges'
    logY='Positive single time trace only: 1/10/100, subnormal, gaps, UTC; reject nonpositive and stale linear export'
    scatter='Exact XY only: original row IDs, signed zero and missing pairs; 4096 pair limit'
    polar='Explicit angle units, orientation/wrap, exact source picks, missing/negative policy; no polar export claim'
    bar='Frequency by exact UTF-8 identity only, first physical row; 32 labels, 100000 rows'
    histogram='Explicit equal-width bins, closed last boundary; reconcile outside/missing, ULP and 100000 rows'
    heatmap='Bounded fiber grid only: irregular time/distance, observed/suspect/estimated/missing; 8192 cells'
    contour='Single-level fixed-diagonal fiber triangles; masks, plateau, analytic plane, connectivity'
    dualY='Two independent channels Feed[V],Temp[degC]; shared 4 s, four bins, exact gaps and links'
    smallMultiples='Four panels incl Milli[mV] and all-missing Empty[V]; same time, independent ranges'
}
function Require($ok,[string]$reason){if(!$ok){throw $reason}}
function Evidence($ok,[string]$reason){if(!$ok){throw "pending: $reason"}}
function HashOf($file){(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash}
function Bits($n){
    Require ($n -is [double] -or $n -is [int] -or $n -is [long]) 'Expected a JSON number'
    [BitConverter]::DoubleToInt64Bits([double]$n)
}
function SameNumbers($a,$b){
    Require ($a -is [array] -and $a.Count -eq $b.Count) 'Numeric vector shape differs'
    for($i=0;$i -lt $a.Count;$i++){Require ((Bits $a[$i]) -eq (Bits $b[$i])) "Value mismatch at index $i"}
}
# Compare each new channel to the retained PUBLIC CLI packet written by test-overlay-export.
# The old Feed/Ref overlay alone is not evidence for either new view.
function CheckAxes($key,$view,$ref){
    $names=@('Feed','Temp','Milli','Empty');$units=@('V','degC','mV','V')
    $n=if($key -ceq 'dualY'){2}else{4}
    $minimum=if($n -eq 2){13}else{30}
    Require ($view.checks -ge $minimum -and $view.series.Count -eq $n -and $ref.series.Count -eq 8 -and
        $view.axis -ceq 'numeric_seconds' -and $view.axis -ceq $ref.time_axis -and $ref.rows -eq 9) 'Wrong series count, axis, rows or no dedicated checks'
    SameNumbers @($view.start,$view.end,$ref.window.start_s,$ref.window.end_s) @(0,4,0,4)
    for($j=0;$j -lt $n;$j++){
        $s=$view.series[$j];$m=$ref.series[@(0,5,6,7)[$j]]
        Require ($s.name -ceq $names[$j] -and $s.unit -ceq $units[$j] -and $s.name -ceq $m.name -and
            $s.unit -ceq $m.unit -and $m.envelope.Count -eq 4) 'Wrong channel or unit'
        SameNumbers @($s.valid,$s.missing) @($m.statistics.valid,$m.statistics.missing)
        SameNumbers @($s.valid,$s.missing) @(@(8,9,9,0)[$j],@(1,0,0,9)[$j])
        $gaps=@();$prev=$null;$pi=0;$li=0
        for($b=0;$b -lt 4;$b++){
            $e=$m.envelope[$b]
            if($e.missing){$gaps+=$b;$prev=$null}
            if(!$e.valid){continue}
            $pts=@($e.min,$e.max|Sort-Object time_s -Unique)
            $kind=if($e.missing){'MixedGap'}elseif($e.valid -eq $pts.Count){'Exact'}else{'Envelope'}
            foreach($p in $pts){
                $marker=$s.points[$pi++]
                Require ($marker.kind -ceq $kind -and $marker.bin -eq $b) 'Wrong bin or point kind'
                SameNumbers @($marker.t,$marker.v) @($p.time_s,$p.value)
                if($kind -cne 'Exact'){$prev=$null;continue}
                if($null -ne $prev){SameNumbers $s.lines[$li++] @($prev.time_s,$prev.value,$p.time_s,$p.value)}
                $prev=$p
            }
        }
        SameNumbers $s.gaps $gaps
        Require ($s.points -is [array] -and $s.lines -is [array] -and $s.points.Count -eq $pi -and $s.lines.Count -eq $li -and
            $s.Contains('min') -and $s.Contains('max')) 'Extra links/points or missing range'
        if($pi){SameNumbers @($s.min,$s.max) @(@(1,20,1000)[$j],@(100,28,9000)[$j])}
        else{Require ($null -eq $s.min -and $null -eq $s.max) 'Empty panel must not invent a range'}
    }
}
function CheckClass($key,$d,$folder,$total){
    $k=$null
    if($key -cin 'logY','polar','dualY','smallMultiples'){
        Evidence ($d.Contains($key)) "no dedicated $key result"
        $v=$d[$key]
        $k=if($key -ceq 'polar'){$v.assertions}else{$v.checks}
        Require (($k -is [long] -or $k -is [int]) -and $k -gt 0 -and $k -lt $total) 'Invalid per-class assertion count'
    }
    switch($key){
        line {Require ($d.name -ceq 'T10' -and $d.unit -ceq 'degC' -and $d.valid -eq 14 -and $d.missing -eq 2 -and $d.points.Count -eq 13) 'Wrong T10 trace'}
        scatter {Require ($d.mixed.pairs.Count -eq 7 -and $d.limit.pairs.Count -eq 4096 -and $d.empty.pairs.Count -eq 0) 'Wrong original XY pairs'}
        bar {Require ($d.mixed.categories.Count -eq 12 -and $d.mixed.missing -eq 3 -and $d.limit.categories.Count -eq 32) 'Wrong category identities'}
        histogram {SameNumbers $d.exact.counts @(3,2,1,3);SameNumbers @($d.exact.missing,$d.exact.below,$d.exact.above,$d.limit.rows) @(2,2,1,100000)}
        heatmap {Require ($d.limit.cells.Count -eq 8192 -and $d.irregular.cells.Count -eq 12) 'Wrong heat grid';SameNumbers @($d.irregular.observed,$d.irregular.suspect,$d.irregular.estimated,$d.irregular.missing) @(8,1,1,2)}
        contour {SameNumbers @($d.plane.paths,$d.plane.segments.Count,$d.mask.masked,$d.plateau.plateau_triangles,$d.limit.segments.Count) @(1,4,4,2,15330)}
        logY {
            Require ($k -ge 29) 'Incomplete dedicated log-Y assertions'
            $f=@(Get-ChildItem -LiteralPath $folder -File|Where-Object Name -CMatch '^science-evidence\.txt-[a-f0-9]{32}\.csv$')
            Evidence ($f.Count -eq 1) 'missing unique log-Y input'
            $stem=Join-Path $folder $f[0].BaseName
            Require ((HashOf "$stem.csv") -ceq '024402A14CCD1A27EE0F668B7DBBE310F0639CB66D19E81C1FBEE39B0D3BAA92' -and
                (HashOf "$stem-utc.csv") -ceq '81A899505E662CF0B4793EF2D99FDB419E7D643D52D25588AF89911D8E285890' -and
                (Get-Item -LiteralPath "$stem-linear.svg").Length -gt 100 -and !(Test-Path -LiteralPath "$stem-stale.png")) 'Log-Y fixtures or export guard differ'
        }
        polar {
            $groups='explicit-units,orientation-and-wrap,source-row-exact-pick,frozen-without-source,negative-and-missing,xy-unchanged'
            Require ($v.status -ceq 'pass' -and $k -ge 28 -and $v.groups -is [array] -and $v.groups.Count -eq 6 -and
                (($v.groups|Sort-Object) -join ',') -ceq (($groups.Split(',')|Sort-Object) -join ',')) 'Incomplete polar groups'
            SameNumbers $v.rows @(2,3,4,5,6,7,10,11)
        }
        {$_ -cin 'dualY','smallMultiples'} {
            $packet=Join-Path $folder 'overlay-cli.json'
            Evidence (Test-Path -LiteralPath $packet -PathType Leaf) 'missing independent CLI reference'
            $all=Get-Content -LiteralPath $packet -Raw -Encoding utf8|ConvertFrom-Json -AsHashtable
            CheckAxes $key $v $all[0]
        }
    }
    if($k){"$key dedicated checks: $k"}else{"verified native data + public CLI oracle"}
}
function CheckHeader($cfg,$hdr,$log){
    $rx='^PASS native '+[regex]::Escape($cfg[0])+' assertions: ([1-9][0-9]*)$'
    Evidence ($hdr -cmatch $rx) 'no native per-suite PASS count'
    $total=[int]$Matches[1]
    Require (@($log -ceq $hdr).Count -eq 1) 'Native file and printed first line do not agree'
    $oracle=@($log -cmatch $cfg[2])
    if(!$oracle.Count){
        $prefix=($cfg[2] -split '[0-9]',2)[0]
        Require (!@($log -cmatch $prefix).Count) 'Independent verifier reported different counts'
        throw 'pending: missing independent verifier output'
    }
    Require ($oracle.Count -eq 1) 'Ambiguous independent verifier output'
    @{total=$total;oracle=$oracle[0]}
}
function FailureState($why){if($why.StartsWith('pending: ')){'pending'}else{'failed'}}
function AssertReject([scriptblock]$test,$state){
    try{& $test|Out-Null}catch{Require ((FailureState $_.Exception.Message) -ceq $state) 'Wrong failure category';return}
    throw 'False green in parser self-test'
}
# Do not reuse an evidence tree, follow a linked Temp child, or accept an arbitrary output directory.
function LocalPath([string]$path){
    Require ($path -match '^[a-z]:[\\/]' -and $path.Substring(2) -notmatch '[:*?"<>|]' -and
        $path -notmatch '(^|[\\/])\.{1,2}([\\/]|$)|[. ]([\\/]|$)') 'Use absolute local Windows paths without traversal'
    [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($path))
}
function Plain($path){
    $item=Get-Item -LiteralPath $path -Force
    Require (!(($item.Attributes -band [IO.FileAttributes]::ReparsePoint))) "Unexpected link: $path"
}
if($PSCmdlet.ParameterSetName -eq 'Self'){
    Require $SelfTest.IsPresent 'Use -SelfTest explicitly'
    $ids=@($cases.Values|ForEach-Object {$_[3]}|Sort-Object -Unique)
    Require ($cases.Count -eq 7 -and $ids.Count -eq 10 -and $scope.Count -eq 10) 'Matrix shape'
    foreach($id in $ids){Require $scope.Contains($id) "Unscoped $id"}
    $h='PASS native science assertions: 56';$o='PASS all 13 native extrema positions and values exactly match public ruat data (14 valid, 2 missing; degC).'
    $c=CheckHeader $cases.science $h @($h,$o)
    Require ($c.total -eq 56 -and $c.oracle -ceq $o) 'Header contract'
    AssertReject {CheckHeader $cases.science $h @($h)} pending
    AssertReject {CheckHeader $cases.science $h @($o)} failed
    AssertReject {CheckHeader $cases.science $h @($h,$o.Replace('13','12'))} failed
    foreach($id in @('logY','dualY','smallMultiples','polar')){AssertReject {CheckClass $id @{} '' 999} pending}
    $mock=@{polar=@{status='pass';assertions=28;rows=@(2,3,4,5,6,7,10,11);groups=@('explicit-units','orientation-and-wrap','source-row-exact-pick','frozen-without-source','negative-and-missing','xy-unchanged')}}
    CheckClass polar $mock '' 40|Out-Null
    $mock.polar.rows[6]=9;AssertReject {CheckClass polar $mock '' 40} failed
    AssertReject {SameNumbers @(-0.0) @(0.0)} failed
    AssertReject {CheckClass logY @{logY=@{checks=1}} '' 56} failed
    Require ((LocalPath 'C:\test runner\') -ceq 'C:\test runner') 'Bad canonical path'
    AssertReject {LocalPath 'C:\unsafe\..\outside'} failed
    AssertReject {LocalPath '\\host\external\test'} failed
    AssertReject {CheckAxes dualY @{checks=1;series=@()} @{}} failed
    'SELFTEST ONLY: matrix, headers, missing results, polar identities, bit equality and rejection paths. No applications run; no chart credited.'
    return
}

$base=LocalPath ([IO.Path]::GetTempPath())
$dest=LocalPath $RunDirectory
$build=LocalPath $AppDirectory
Require ($dest.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase) -and !(Test-Path -LiteralPath $dest)) 'RunDirectory must be a new child of Temp'
$parent=[IO.Path]::GetDirectoryName($dest)
while($parent -ine $base){Plain $parent;$parent=[IO.Path]::GetDirectoryName($parent)}
Plain $base;Plain $build
$programs=@('RUAT.Workbench.exe','ruat.exe')
$hashes=[ordered]@{}
foreach($p in $programs){$file=Join-Path $build $p;Plain $file;$hashes[$p]=HashOf $file}
$fixed=@{
    '..\projects\minimal.graph'='952E6122F111A7DF8F625EA818D7DEF886F586F267E6D7755E058893E5EB549D'
    '..\tests\v06_science_temperature.csv'='957F82B587CF5B00765957EE4FD463B27F91E0F98CE927A63C1F8C8D6CA744C1'
    '..\tests\v06_science_utc.csv'='B2D3088160F3A742296B9629A24EB8B1795813D88348C3D37E094568A067742C'
}
function StillSame(){
    foreach($p in $programs){Require ((HashOf (Join-Path $build $p)) -ceq $hashes[$p]) "Build drift: $p"}
}
function RunSuite($suite,$cfg){
    $dir=Join-Path $dest $suite
    [void](New-Item -ItemType Directory -Path $dir)
    $entry="test-$suite.ps1";$needs=@($entry,'..\projects\minimal.graph')
    if($suite -ceq 'science'){$needs+=@('..\tests\v06_science_temperature.csv','..\tests\v06_science_utc.csv')}
    if($suite -cin 'scatter','categories','histogram','fiber-heatmap','fiber-contour'){$needs+="test-$suite.mjs"}
    if($suite -cin 'scatter','overlay'){$needs+=@("test-$suite-export.ps1","test-$suite-export.mjs")}
    $proof=[ordered]@{suite=$suite;required=$needs;sha256=[ordered]@{};directory=$dir;log='verification.log'}
    $log=[Collections.Generic.List[string]]::new();$rows=@()
    $beforeTmp=$env:TMP;$beforeTemp=$env:TEMP
    try{
        StillSame
        foreach($name in $needs){
            $file=Join-Path $PSScriptRoot $name
            Evidence (Test-Path -LiteralPath $file -PathType Leaf) "missing prerequisite: $name"
            Plain $file;$proof.sha256[$name]=HashOf $file
            if($fixed.Contains($name)){
                Require ((Get-Item -LiteralPath $file).Length -lt 8192) "Not a bounded fixture: $name"
                $text=[IO.File]::ReadAllText($file).Replace(([string][char]13+[char]10),[string][char]10)
                $identity=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text)))
                Require ($identity -ceq $fixed[$name]) "Not the approved synthetic fixture: $name"
            }
        }
        if($suite -cne 'science'){Evidence ($null -ne (Get-Command node -CommandType Application -ErrorAction SilentlyContinue)) 'node missing'}
        $env:TMP=$dir;$env:TEMP=$dir
        Require ((LocalPath ([IO.Path]::GetTempPath())) -ieq $dir) 'Temporary directory redirect failed'
        & (Join-Path $PSScriptRoot $entry) -AppDirectory $build | ForEach-Object {$log.Add([string]$_)}
        Require $? 'Suite invocation failed'
        StillSame
        foreach($name in $needs){Require ((HashOf (Join-Path $PSScriptRoot $name)) -ceq $proof.sha256[$name]) "Changed prerequisite: $name"}
        $folder=@(Get-ChildItem -LiteralPath $dir -Directory | Where-Object Name -CMatch "^ruat-native-$suite-[0-9a-f]{10}$")
        Evidence ($folder.Count -eq 1) 'expected exactly one fresh suite folder'
        $folder=$folder[0].FullName;Plain $folder
        $path=Join-Path $folder $cfg[1];$proof.native=$path
        Evidence (Test-Path -LiteralPath $path -PathType Leaf) 'no native file'
        Plain $path;Require ((Get-Item -LiteralPath $path).Length -le 16MB) 'Oversize evidence'
        $proof.nativeSha256=HashOf $path
        $lines=[IO.File]::ReadAllLines($path,[Text.UTF8Encoding]::new($false,$true))
        Evidence ($lines.Length -ge 2) 'missing native result records'
        Require ($lines.Length -eq 2) 'unexpected trailing native output'
        $proof.header=$lines[0];$head=CheckHeader $cfg $lines[0] $log.ToArray();$proof.oracle=$head.oracle
        $data=ConvertFrom-Json -InputObject $lines[1] -AsHashtable -Depth 32
        Require ($data -is [Collections.IDictionary]) 'Expected a native evidence object'
        foreach($key in $cfg[3]){
            $status='passed'
            try{$reason=CheckClass $key $data $folder $head.total}
            catch{$reason=$_.Exception.Message;$status=FailureState $reason}
            $rows+=@{id=$key;suite=$suite;scope=$scope[$key];status=$status;reason=$reason}
        }
    }catch{
        $why=$_.Exception.Message;$log.Add($why);$rows=@()
        foreach($key in $cfg[3]){$rows+=@{id=$key;suite=$suite;scope=$scope[$key];status=(FailureState $why);reason=$why}}
    }finally{
        $env:TMP=$beforeTmp;$env:TEMP=$beforeTemp
        $trace=Join-Path $dir 'verification.log'
        [IO.File]::WriteAllLines($trace,$log)
        $proof.logSha256=HashOf $trace
    }
    @{proof=$proof;rows=$rows}
}
[void](New-Item -ItemType Directory -Path $dest)
Plain $dest
$report=[ordered]@{schema='ruat-06a/1';appDirectory=$build;runDirectory=$dest;appSha256=$hashes;runnerSha256=(HashOf $PSCommandPath)
    started=[DateTime]::UtcNow.ToString('o');scope='Synthetic bounded 2D only; no overall V0.6, MATLAB, Edge, general chart or export parity';suites=@();rows=@()}
foreach($suite in $cases.Keys){
    $part=RunSuite $suite $cases[$suite];$report.suites+=$part.proof;$report.rows+=$part.rows
}
try{StillSame}catch{foreach($r in $report.rows){$r.status='failed';$r.reason=$_.Exception.Message}}
Require ($report.rows.Count -eq 10 -and @($report.rows.id|Sort-Object -Unique).Count -eq 10) 'Incomplete matrix'
$report.finished=[DateTime]::UtcNow.ToString('o')
$report.passed=@($report.rows|Where-Object status -eq passed).Count
$report.failed=@($report.rows|Where-Object status -eq failed).Count
$report.pending=@($report.rows|Where-Object status -eq pending).Count
$out=Join-Path $dest 'acceptance.json'
$report|ConvertTo-Json -Depth 10|Out-File -LiteralPath $out -NoClobber -Encoding utf8
$report.rows|ForEach-Object {"$($_.id): $($_.status) | $($_.reason)"}
"06-A bounded: $($report.passed)/10 passed, $($report.failed) failed, $($report.pending) pending. $out"
if($report.failed){exit 1}
if($report.passed -ne 10){exit 2}
exit 0
