param(
    [switch] $SelfTest,
    [string] $PackagePath,
    [ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string] $ExpectedZipSha256,
    [ValidateRange(2,12)][int] $Pairs=8
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$wireTag='ruat-app-start/1'
$utf=[Text.UTF8Encoding]::new($false,$true)

function Need([bool] $condition,[string] $reason) { if(!$condition){throw [IO.InvalidDataException]::new($reason)} }
function TimeMs([Diagnostics.Stopwatch] $clock) { return $clock.Elapsed.TotalMilliseconds }
function Message([string]$kind,[string]$nonce,[int]$processId){
    Need (@('hello','shown','ping','ready','close','bye','error') -ccontains $kind) 'Unknown protocol purpose.'
    Need ($nonce -cmatch '\A[0-9a-f]{32}\z' -and $processId -gt 0) 'A fresh challenge and positive process ID are required.'
    return "$wireTag $kind $nonce $($processId.ToString([Globalization.CultureInfo]::InvariantCulture))"
}

# One small read at a time bounds length and preserves the exact next frame.
# The clock measures receipt by the parent, including this observer overhead.
function Read-StartFrame([IO.Stream] $stream,[Diagnostics.Stopwatch] $clock,[double]$deadline,[bool]$wantEof=$false){
    $one=[byte[]]::new(1); $text=[Text.StringBuilder]::new()
    while($true){
        $remaining=[int][Math]::Ceiling($deadline-(TimeMs $clock))
        Need ($remaining -gt 0) 'Timed out waiting for startup measurement telemetry.'
        $pending=$stream.ReadAsync($one,0,1)
        Need ($pending.Wait($remaining)) 'Timed out waiting for startup measurement telemetry.'
        $count=$pending.Result
        if($wantEof){Need ($count -eq 0) 'Unexpected trailing startup measurement bytes.';return}
        Need ($count -eq 1) 'Unexpected EOF inside a startup measurement frame.'
        if($one[0] -eq 10){return $text.ToString()}
        Need ($one[0] -ge 32 -and $one[0] -le 126 -and $text.Length -lt 96) 'Non-ASCII, CR or overlong startup measurement frame.'
        [void]$text.Append([char]$one[0])
    }
}

function Read-Expected([IO.Stream]$stream,[Diagnostics.Stopwatch]$clock,[double]$deadline,[string]$kind,[string]$nonce,[int]$processId){
    $line=Read-StartFrame $stream $clock $deadline
    Need ($line -ceq (Message $kind $nonce $processId)) "Unexpected startup measurement phase or identity (expected $kind)."
    return (TimeMs $clock)
}

function Send-Frame([IO.Stream]$stream,[string]$kind,[string]$nonce,[int]$processId){
    $bytes=[Text.Encoding]::ASCII.GetBytes((Message $kind $nonce $processId)+[char]10)
    $stream.Write($bytes,0,$bytes.Length);$stream.Flush()
}

function Check-Idle($samples){
    Need ($samples.Count -eq 21) 'Expected 21 externally sampled idle observations.'
    $prior=0.0
    for($j=0;$j -lt $samples.Count;$j++){
        $value=$samples[$j]; $due=250+100*$j
        Need ($value.ready_relative_ms -ge $due -and $value.ready_relative_ms -le $due+175) 'An idle sample missed its fixed window.'
        Need ($value.ready_relative_ms -gt $prior -and ($j -eq 0 -or $value.ready_relative_ms-$prior -le 275)) 'Idle sample timestamps reversed or show a large gap.'
        Need ($value.working_set_bytes -gt 0 -and $value.private_bytes -gt 0 -and
            $value.process_working_set_high_water_bytes -ge $value.working_set_bytes) 'Invalid externally observed process memory.'
        $prior=$value.ready_relative_ms
    }
}

function Stats([double[]]$values){
    Need ($values.Count -gt 0) 'Cannot summarize an empty cohort.'
    $ordered=@($values|Sort-Object)
    $count=$ordered.Count; $half=[int][Math]::Floor($count/2)
    $median=if($count%2){$ordered[$half]}else{($ordered[$half-1]+$ordered[$half])/2}
    return [ordered]@{n=$count;min=$ordered[0];median=$median;
        p95_nearest_rank=$ordered[[int][Math]::Ceiling(.95*$count)-1];max=$ordered[$count-1]}
}

function No-OtherWork([int]$exceptId=0){
    $processes=@(Get-Process -Name 'RUAT.Workbench','ruat','cargo','rustc','csc','msbuild','link','MATLAB',
        'NativeScienceArchiveGate','NativeScienceArchiveBoundaryGate' -ErrorAction SilentlyContinue |
        Where-Object{$_.Id -ne $exceptId})
    Need ($processes.Count -eq 0) 'Another workbench/CLI/compiler/test is present. This comparison must run alone; no process was closed.'
}

function Require-PlainParents([string]$local){
    for($it=[IO.DirectoryInfo]::new([IO.Path]::GetDirectoryName($local));$null -ne $it;$it=$it.Parent){
        Need ($it.Exists -and -not ($it.Attributes -band [IO.FileAttributes]::ReparsePoint)) 'Require a plain parent directory chain.'
    }
}
function LocalFreshDirectory([string]$dir){
    $local=[IO.Path]::GetFullPath($dir)
    Need ($local -cmatch '\A[A-Za-z]:\\' -and $local.Length -lt 172 -and !$local.Substring(2).Contains(':')) 'Require short local Temp directories.'
    $drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($local))
    Need (@([IO.DriveType]::Fixed,[IO.DriveType]::Removable,[IO.DriveType]::Ram) -contains $drive.DriveType) 'Reject non-local or device directories.'
    Require-PlainParents $local
    # No force: even a raced same-name target cannot become our root.
    $created=New-Item -Path $local -ItemType Directory -ErrorAction Stop
    return $created.FullName
}

function Write-OnceJson([string]$path,$record){
    $bytes=$utf.GetBytes(($record|ConvertTo-Json -Depth 10)+[char]10)
    $file=[IO.FileStream]::new($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{$file.Write($bytes,0,$bytes.Length)}finally{$file.Dispose()}
}

function Sample-Start([string]$AppDirectory,[string]$run,[string]$slot,[int]$pair,[string]$cohort){
    No-OtherWork
    $profile=LocalFreshDirectory (Join-Path (Join-Path $run 'profiles') $slot)
    $draft=LocalFreshDirectory (Join-Path $profile 'drafts')
    $layout=LocalFreshDirectory (Join-Path $profile 'layout')
    $appearance=LocalFreshDirectory (Join-Path $profile 'appearance')
    $nonce=[Guid]::NewGuid().ToString('n')
    $process=[Diagnostics.Process]::new();$config=[Diagnostics.ProcessStartInfo]::new()
    $config.FileName=Join-Path $AppDirectory 'RUAT.Workbench.exe'
    $config.WorkingDirectory=$AppDirectory
    $config.Arguments="--measure-app-start $nonce"
    $config.UseShellExecute=$false;$config.CreateNoWindow=$true
    $config.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
    $config.RedirectStandardInput=$true;$config.RedirectStandardOutput=$true;$config.RedirectStandardError=$true
    $config.EnvironmentVariables['RUAT_APP_START_ROOT']=$run
    $config.EnvironmentVariables['RUAT_APP_START_SLOT']=$slot
    $config.EnvironmentVariables['RUAT_DRAFT_DIR']=$draft
    $config.EnvironmentVariables['RUAT_LAYOUT_DIR']=$layout
    $config.EnvironmentVariables['RUAT_APPEARANCE_DIR']=$appearance
    $process.StartInfo=$config
    $sample=[ordered]@{pair=$pair;slot=$slot;cohort=$cohort;child_pid=$null;child_start_utc=$null;child_exit=$null;attempt='started';
        hello_observed_ms=$null;shown_observed_ms=$null;ready_observed_ms=$null;bye_observed_ms=$null;idle_samples=@();forced_stop=$false;
        no_other_named_processes_at_checks=$false;profile_roots_remained_empty=$false;stderr_sample_base64=$null;failure=$null}
    $owned=$false;$errorRead=$null;$errorBytes=[byte[]]::new(1024)
    try {
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $owned=$process.Start()
        Need $owned 'Could not start the verified Workbench.'
        $child=$process.Id;$sample.child_pid=$child
        $sample.child_start_utc=$process.StartTime.ToUniversalTime().ToString('o')
        $stdout=$process.StandardOutput.BaseStream;$stdin=$process.StandardInput.BaseStream
        $stderr=$process.StandardError.BaseStream
        $errorRead=$stderr.ReadAsync($errorBytes,0,$errorBytes.Length)
        $sample.hello_observed_ms=Read-Expected $stdout $clock 10000 hello $nonce $child
        $sample.shown_observed_ms=Read-Expected $stdout $clock 10000 shown $nonce $child
        Send-Frame $stdin ping $nonce $child
        $sample.ready_observed_ms=Read-Expected $stdout $clock 12000 ready $nonce $child
        Need ($sample.hello_observed_ms -le $sample.shown_observed_ms -and $sample.shown_observed_ms -le $sample.ready_observed_ms) 'Marker order broke monotonicity.'
        No-OtherWork $child
        $ready=[double]$sample.ready_observed_ms
        for($j=0;$j -le 20;$j++){
            $due=$ready+250+100*$j
            while((TimeMs $clock)-lt $due){
                $remaining=$due-(TimeMs $clock)
                [Threading.Thread]::Sleep([Math]::Max(1,[int][Math]::Ceiling($remaining)))
            }
            $process.Refresh()
            Need (!$process.HasExited -and $process.Id -eq $child) 'The original Workbench stopped during idle collection.'
            $at=TimeMs $clock
            $sample.idle_samples += [pscustomobject]@{ready_relative_ms=$at-$ready;working_set_bytes=$process.WorkingSet64;
                private_bytes=$process.PrivateMemorySize64;process_working_set_high_water_bytes=$process.PeakWorkingSet64}
        }
        Check-Idle $sample.idle_samples
        No-OtherWork $child
        $sample.no_other_named_processes_at_checks=$true
        Send-Frame $stdin close $nonce $child
        $closing=(TimeMs $clock)+4000
        $sample.bye_observed_ms=Read-Expected $stdout $clock $closing bye $nonce $child
        Read-StartFrame $stdout $clock $closing $true
        Need ($process.WaitForExit([Math]::Max(1,[int][Math]::Ceiling($closing-(TimeMs $clock))))) 'The verified child did not exit after acknowledgement.'
        $sample.child_exit=$process.ExitCode
        Need ($sample.child_exit -eq 0) 'The verified child exited nonzero.'
        Need ($errorRead.Wait(1000) -and $errorRead.Result -eq 0) 'The verified child left standard-error output.'
        foreach($path in @($draft,$layout,$appearance)){
            Need (Test-Path -LiteralPath $path -PathType Container) 'An empty synthetic profile disappeared.'
            Need (!(Get-ChildItem -LiteralPath $path -Force|Select-Object -First 1)) 'A blank measurement touched preference or recovery content.'
        }
        $sample.profile_roots_remained_empty=$true
        $sample.attempt='pass'
    }
    catch{
        $sample.failure=$_.Exception.GetBaseException().Message
        $sample.attempt='fail'
        throw
    }
    finally{
        if($owned -and !$process.HasExited){
            # Only the Process handle from this Start; never look up a name or
            # stop a user process. Forced stops are failed measurements.
            try{$process.Kill();$sample.forced_stop=$true;[void]$process.WaitForExit(1000)}catch [InvalidOperationException]{}
        }
        if($owned -and $process.HasExited){$sample.child_exit=$process.ExitCode}
        if($null -ne $errorRead -and $errorRead.Status -eq [Threading.Tasks.TaskStatus]::RanToCompletion -and $errorRead.Result -gt 0){
            $sample.stderr_sample_base64=[Convert]::ToBase64String($errorBytes,0,$errorRead.Result)
        }
        $process.Dispose()
        Write-OnceJson (Join-Path (Join-Path $run 'records') ($slot+'.json')) $sample
    }
    return [pscustomobject]$sample
}

function Measure-ProtocolSelfTest {
    $nonce='0123456789abcdef0123456789abcdef';$other='ffffffffffffffffffffffffffffffff';$child=37
    $mc=[Diagnostics.Stopwatch]::StartNew()
    $ascii=[Text.Encoding]::ASCII
    $raw=(Message hello $nonce $child)+[char]10+(Message shown $nonce $child)+[char]10+(Message ready $nonce $child)+[char]10+(Message bye $nonce $child)+[char]10
    $flow=[IO.MemoryStream]::new($ascii.GetBytes($raw))
    $h=Read-Expected $flow $mc 2000 hello $nonce $child
    $s=Read-Expected $flow $mc 2000 shown $nonce $child
    $r=Read-Expected $flow $mc 2000 ready $nonce $child
    $b=Read-Expected $flow $mc 2000 bye $nonce $child
    Read-StartFrame $flow $mc 2000 $true
    Need ($h-le $s -and $s-le $r -and $r-le $b) 'Nonmonotonic simulated receiver.'
    $capture=[IO.MemoryStream]::new()
    Send-Frame $capture ping $nonce $child; Send-Frame $capture close $nonce $child
    $out=(Message ping $nonce $child)+[char]10+(Message close $nonce $child)+[char]10
    Need ($ascii.GetString($capture.ToArray()) -ceq $out) 'Protocol writer must use short ASCII without CR or BOM.'
    $negative=0
    $invalid=@(
        ((Message ready $nonce 99)+[char]10)
        ((Message ready $other $child)+[char]10)
        ((Message shown $nonce $child)+[char]10)
        ((Message ready $nonce $child)+[char]13+[char]10)
        (Message ready $nonce $child)
        (('a'*97)+[char]10)
    )
    foreach($bad in $invalid){
        $m=[IO.MemoryStream]::new($ascii.GetBytes($bad));$caught=$false
        try{[void](Read-Expected $m $mc 2000 ready $nonce $child)}catch [IO.InvalidDataException]{$caught=$true}
        Need $caught 'A malformed challenge unexpectedly passed.'; $negative++
    }
    $extra=[IO.MemoryStream]::new($ascii.GetBytes('x'));$caught=$false
    try{Read-StartFrame $extra $mc 2000 $true}catch [IO.InvalidDataException]{$caught=$true}
    Need $caught 'Trailing protocol data must not pass.';$negative++
    $idle=@(0..20|ForEach-Object{[pscustomobject]@{ready_relative_ms=(253+100*$_);working_set_bytes=1200;private_bytes=800;process_working_set_high_water_bytes=1300}})
    Check-Idle $idle
    $idle[4].ready_relative_ms=0;$caught=$false
    try{Check-Idle $idle}catch [IO.InvalidDataException]{$caught=$true}
    Need $caught 'Inconsistent timing should invalidate trial.';$negative++
    $quantile=Stats @(1,3,5,7)
    Need ($quantile.median -eq 4 -and $quantile.p95_nearest_rank -eq 7) 'Invalid median or P95.'
    [ordered]@{schema='ruat-app-start/self-test/1';memory_protocol='pass';negative_cases=$negative;
        mock_idle='pass';native_gui='not_run';cli='not_run'}|ConvertTo-Json -Compress
}

if($SelfTest){Measure-ProtocolSelfTest;return}
Need (![string]::IsNullOrWhiteSpace($PackagePath) -and ![string]::IsNullOrWhiteSpace($ExpectedZipSha256)) 'Supply the exact trusted local zip and its expected SHA-256.'
Need ($env:OS -eq 'Windows_NT') 'Native measurement requires Windows.'
Need ([Diagnostics.Stopwatch]::IsHighResolution) 'A monotonic high-resolution clock is required.'
No-OtherWork
$verify=Join-Path $PSScriptRoot 'verify-portable.ps1'
$common=Join-Path $PSScriptRoot 'portable-common.ps1'
Need ((Get-FileHash -LiteralPath $verify).Hash -ceq 'E5F220862207B2212885C5630AF9AA7E996448A6C74B14E1537F8DEF6426AE31' -and
    (Get-FileHash -LiteralPath $common).Hash -ceq '468FD0E68137B83DB4F6F62F6854E4B85C9FB6C6BA6635234AD74C07C6428487') 'Use the reviewed portable verifier and helper bytes.'
. $common
$zip=Local-PortablePath $PackagePath
Require-PlainParents $zip
$file=Get-Item -LiteralPath $zip
Need (!$file.PSIsContainer -and !($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
    $file.Length -gt 0 -and $file.Length -le $PortableArchiveLimit) 'Expected a bounded plain portable ZIP.'
Need ((Get-FileHash -LiteralPath $zip).Hash -ieq $ExpectedZipSha256) 'ZIP SHA-256 does not match approved byte identity.'
$session=LocalFreshDirectory (Join-Path ([IO.Path]::GetTempPath()) ('r05m-'+[Guid]::NewGuid().ToString('n')))
Write-Output "Measurement evidence: $session"
[void](LocalFreshDirectory (Join-Path $session 'profiles'))
[void](LocalFreshDirectory (Join-Path $session 'records'))
[void](LocalFreshDirectory (Join-Path $session 'apps'))
$sourceBytes=$file.Length
$workZip=Join-Path $session 'approved.zip'
[IO.File]::Copy($zip,$workZip,$false)
Need ((Get-FileHash -LiteralPath $workZip).Hash -ieq $ExpectedZipSha256) 'Isolated copied ZIP differs.'
$metadata=[ordered]@{schema='ruat-app-start/protocol/1';start_utc=[DateTimeOffset]::UtcNow.ToString('o');zip_sha256=$ExpectedZipSha256.ToUpperInvariant();
    zip_bytes=$sourceBytes;pair_count=$Pairs;stopwatch_frequency=[Diagnostics.Stopwatch]::Frequency;
    os_version=[Environment]::OSVersion.Version.ToString();logical_processors=[Environment]::ProcessorCount;
    scope='Same package bytes. Blank actual native Workbench with isolated defaults; prototype hidden/nonactivating. Parent receipts include IPC and scheduling. Single Workbench PID only.';
    limits='OS, filesystem, CLR and security-tool cache states not set or measured; copied/extracted/verified bytes may be warm. Not reboot-cold, actual on-screen interaction, project load, installed package or other-device performance.'}
Write-OnceJson (Join-Path $session 'scope.json') $metadata
$records=@();$expectedApp=$null;$expectedCli=$null
for($i=1;$i -le $Pairs;$i++){
    $name='p{0:00}' -f $i
    $where=Join-Path (Join-Path $session 'apps') $name
    Need ((Get-FileHash -LiteralPath $workZip).Hash -ieq $ExpectedZipSha256) 'Isolated ZIP changed during sampling.'
    # Data-only verification and extraction; never RunNativeTests here.
    & $verify -PackagePath $workZip -ExtractDirectory $where
    $app=Join-Path $where 'RUAT.Workbench.exe';$cli=Join-Path $where 'ruat.exe'
    $appSha=(Get-FileHash -LiteralPath $app).Hash;$cliSha=(Get-FileHash -LiteralPath $cli).Hash
    if($i -eq 1){$expectedApp=$appSha;$expectedCli=$cliSha}
    Need ($appSha -ceq $expectedApp -and $cliSha -ceq $expectedCli) 'Extracted pair differs from the reference binaries.'
    $records+=Sample-Start $where $session ($name+'-first') $i 'first_new_extract'
    Need ((Get-FileHash -LiteralPath $app).Hash -ceq $expectedApp -and (Get-FileHash -LiteralPath $cli).Hash -ceq $expectedCli) 'First launch changed executable bytes.'
    $records+=Sample-Start $where $session ($name+'-repeat') $i 'same_extract_repeat_process'
    Need ((Get-FileHash -LiteralPath $app).Hash -ceq $expectedApp -and (Get-FileHash -LiteralPath $cli).Hash -ceq $expectedCli) 'Repeat launch changed executable bytes.'
}
No-OtherWork
$cohorts=[ordered]@{}
foreach($tag in @('first_new_extract','same_extract_repeat_process')){
    $rows=@($records|Where-Object cohort -ceq $tag)
    $cohorts[$tag]=[ordered]@{
        start_to_shown_parent_observed_ms=Stats @($rows|ForEach-Object shown_observed_ms)
        start_to_ready_parent_observed_ms=Stats @($rows|ForEach-Object ready_observed_ms)
        per_process_idle_median_ws_bytes=Stats @($rows|ForEach-Object{(Stats @($_.idle_samples|ForEach-Object working_set_bytes)).median})
        per_process_idle_median_private_bytes=Stats @($rows|ForEach-Object{(Stats @($_.idle_samples|ForEach-Object private_bytes)).median})
    }
}
$report=[ordered]@{schema='ruat-app-start/report/1';scope=$metadata;workbench_sha256=$expectedApp;cli_sha256=$expectedCli;
    cohorts=$cohorts;samples=$records}
$destination=Join-Path $session 'measurement.json'
Write-OnceJson $destination $report
Write-Output ('Measurement report: '+$destination)
