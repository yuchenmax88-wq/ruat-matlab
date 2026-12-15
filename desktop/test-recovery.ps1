param(
    [string] $AppDirectory = (Join-Path $PSScriptRoot '..\target\ruat-desktop'),
    [string] $TestDirectory
)
$ErrorActionPreference = 'Stop'
if (-not $TestDirectory) {
    $TestDirectory = Join-Path $PSScriptRoot ("..\target\recovery-smoke-" + [Guid]::NewGuid().ToString('N'))
}
$runRoot = [IO.Path]::GetFullPath($TestDirectory)
if (Test-Path -LiteralPath $runRoot) { throw 'Choose a new, empty test path (no overwrite).' }
[void][IO.Directory]::CreateDirectory($runRoot)
$srcRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$bin = Join-Path ([IO.Path]::GetFullPath($AppDirectory)) 'RUAT.Workbench.exe'
$cli = Join-Path ([IO.Path]::GetFullPath($AppDirectory)) 'ruat.exe'
$memo = $env:RUAT_DRAFT_DIR
$env:RUAT_DRAFT_DIR = Join-Path $runRoot 'AppData replacement'
$utf8 = [Text.UTF8Encoding]::new($false)

function Quote([string] $value) { '"' + $value.TrimEnd('\') + '"' }
function Native([string[]] $One, [string] $Label) {
    $log = Join-Path $runRoot ('process-' + [Guid]::NewGuid().ToString('N') + '.log')
    $p = Start-Process -FilePath $bin -ArgumentList $One -WindowStyle Hidden -PassThru -RedirectStandardError $log
    if (-not $p.WaitForExit(90000)) {
        Stop-Process -Id $p.Id
        throw "Native smoke test timed out: $Label"
    }
    if ($p.ExitCode -ne 0) {
        Get-Content -Encoding UTF8 -LiteralPath $log
        throw "Native smoke test failed: $Label (exit=$($p.ExitCode))"
    }
    Write-Output "PASS $Label (new PID $($p.Id))"
}
function AssertSame([string] $left, [string] $right) {
    if ((Get-FileHash -LiteralPath $left).Hash -ne (Get-FileHash -LiteralPath $right).Hash) {
        throw "Different bytes: $left versus $right"
    }
}
try {
    $first = Join-Path $runRoot 'first location'
    $second = Join-Path $runRoot 'second location'
    [void][IO.Directory]::CreateDirectory($first)
    [void][IO.Directory]::CreateDirectory($second)
    $a = Join-Path $first 'same graph.graph'
    $b = Join-Path $second 'same graph.graph'
    $graph = Join-Path $srcRoot 'projects/minimal.graph'
    [IO.File]::Copy($graph,$a)
    [IO.File]::Copy($graph,$b)
    Native @('--self-test-draft',(Quote $a),'write') 'debounced draft with atomic second revision'
    Native @('--self-test-draft',(Quote $b),'none') 'same leaf name in another folder cannot see the draft'
    [IO.File]::AppendAllText($a, [Environment]::NewLine + '# Changed original before recovery', $utf8)
    Native @('--self-test-draft',(Quote $a),'stale') 'changed original leaves prior draft viewable but not restorable'
    [IO.File]::WriteAllBytes($a,[IO.File]::ReadAllBytes($graph))
    $outputGraph = Join-Path $runRoot 'recovered graph.ruaw'
    Native @('--self-test-draft',(Quote $a),'recover',(Quote $outputGraph),(Quote (Join-Path $runRoot 'recovered graph waves'))) 'deliberate restore and new-file save'
    Native @('--self-test-reopen',(Quote $outputGraph)) 'saved graph opens in a third process'
    Native @('--self-test-draft',(Quote $a),'none') 'successful save clears exactly the consumed copies'
    AssertSame $a $graph
    Native @('--self-test-draft',(Quote $b),'invalid-write') 'invalid source text has a private copy'
    $invalidOutput=Join-Path $runRoot 'invalid must not save.ruaw'
    Native @('--self-test-draft',(Quote $b),'invalid-recover',(Quote $invalidOutput)) 'invalid draft can be recovered but not saved as a valid project'
    if (Test-Path -LiteralPath $invalidOutput) { throw 'Invalid source was saved as a project.' }
    Native @('--self-test-draft',(Quote $b),'discard') 'remove only one selected recovery revision'
    AssertSame $a $graph
    AssertSame $b $graph

    $rc = Join-Path $runRoot 'locked RC.ruat'
    $original = Join-Path $srcRoot 'projects/filter.ruat'
    [IO.File]::Copy($original,$rc)
    $saved = Join-Path $runRoot 'recovered RC.ruaw'
    $wave = Join-Path $runRoot 'recovered RC waves'
    $reopened = Join-Path $runRoot 'reopened RC waves'
    $cliWaves = Join-Path $runRoot 'CLI RC waves'
    Native @('--self-test-draft',(Quote $rc),'write') 'store edited RC model plus workspace draft'
    Native @('--self-test-draft',(Quote $rc),'recover',(Quote $saved),(Quote $wave)) 'recover RC in fresh process and recompute analytic full trajectory'
    Native @('--self-test-rc-reopen',(Quote $saved),(Quote $reopened)) 'reopened RC retains authored check mismatch'
    $editedResult = & $cli workbench run $saved $cliWaves
    if ($LASTEXITCODE -ne 1) { throw 'Edited RC no longer signals the existing check mismatch.' }
    Write-Output ("Recovered RC CLI retained authored checks: " + ($editedResult | ConvertFrom-Json).point_checks)
    AssertSame (Join-Path $wave 'waveforms.csv') (Join-Path $reopened 'waveforms.csv')
    AssertSame (Join-Path $wave 'waveforms.csv') (Join-Path $cliWaves 'waveforms.csv')
    AssertSame $rc $original

    $csv = Join-Path $runRoot 'independent graph.csv'
    $meta = Join-Path $runRoot 'reference.ruaref'
    $pack = Join-Path $runRoot 'reference graph.ruaw'
    $packSaved = Join-Path $runRoot 'reference graph recovered.ruaw'
    [IO.File]::WriteAllText($csv,("time_s,y_V"+[char]10+"0,6"+[char]10+"0.1,6"+[char]10+"0.2,6"+[char]10+"0.3,6"+[char]10),$utf8)
    [IO.File]::WriteAllText($meta,(('ruat-reference 1','source analytic 2 V times 3','revision ideal-fixture-1','conditions no state with constant positive input','tolerance y 1e-12 0','') -join [char]10),$utf8)
    & $cli workbench pack $graph $pack --reference $csv --evidence $meta
    if ($LASTEXITCODE -ne 0) { throw 'Pinned reference project could not be prepared.' }
    $originalHash = (Get-FileHash -LiteralPath $pack).Hash
    Native @('--self-test-draft',(Quote $pack),'write') 'capture draft for project with an independent reference'
    Native @('--self-test-draft',(Quote $pack),'recover',(Quote $packSaved),(Quote (Join-Path $runRoot 'detached waves'))) 'no authority change until explicit reference detachment on Save As'
    if ((Get-FileHash -LiteralPath $pack).Hash -ne $originalHash) { throw 'Original evidence changed.' }
    & $cli workbench run $pack
    if ($LASTEXITCODE -ne 0) { throw 'Original declared reference no longer passes.' }
    & $cli workbench run $packSaved
    if ($LASTEXITCODE -ne 3) { throw 'Edited graph falsely passes the old reference.' }
    Write-Output 'All native recovery and parity checks passed.'
    exit 0
}
finally {
    $env:RUAT_DRAFT_DIR = $memo
}
