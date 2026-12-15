#requires -Version 7.2
param(
    [Parameter(Mandatory=$true)][string] $AppDirectory,
    [Parameter(Mandatory=$true)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$AppSha256,
    [Parameter(Mandatory=$true)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$CliSha256
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$app=Join-Path $AppDirectory 'RUAT.Workbench.exe';$cli=Join-Path $AppDirectory 'ruat.exe'
$utf=[Text.UTF8Encoding]::new($false,$true)
$bom=[Text.UTF8Encoding]::new($true,$true)
function Need($ok,[string]$why){if(!$ok){throw $why}}
function Hash([string]$p){(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash}
function Write-Once([string]$where,[byte[]]$data){
    $f=[IO.FileStream]::new($where,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{$f.Write($data,0,$data.Length);$f.Flush($true)}finally{$f.Dispose()}
}
function Invoke-Fresh([string]$binary,[string[]]$arguments) {
    $si=[Diagnostics.ProcessStartInfo]::new($binary)
    $si.UseShellExecute=$false
    $si.CreateNoWindow=$true
    $si.StandardOutputEncoding=$utf;$si.StandardErrorEncoding=$utf
    $si.RedirectStandardOutput=$true;$si.RedirectStandardError=$true
    $si.WorkingDirectory=$wd
    foreach($a in $arguments){[void]$si.ArgumentList.Add($a)}
    $si.Environment['RUAT_DRAFT_DIR']=Join-Path $wd 'drafts'
    $si.Environment['RUAT_LAYOUT_DIR']=Join-Path $wd 'layout'
    $si.Environment['RUAT_APPEARANCE_DIR']=Join-Path $wd 'appearance'
    $p=[Diagnostics.Process]::Start($si)
    try{
        $out=$p.StandardOutput.ReadToEndAsync()
        $err=$p.StandardError.ReadToEndAsync()
        if(!$p.WaitForExit(35000)){
            $p.Kill();[void]$p.WaitForExit(3000)
            throw 'Native script acceptance exceeded its deadline. Evidence was kept.'
        }
        $done=$out.GetAwaiter().GetResult();$errorText=$err.GetAwaiter().GetResult()
        if($errorText){Write-Output -NoEnumerate ([pscustomobject]@{Code=$p.ExitCode;Out=$done;Err=$errorText})}
        else{[pscustomobject]@{Code=$p.ExitCode;Out=$done;Err=''}}
    }finally{$p.Dispose()}
}
Need ((Hash $app) -ieq $AppSha256 -and (Hash $cli) -ieq $CliSha256) 'Use the intended same-package Workbench and CLI, not old binaries.'
$wd=Join-Path ([IO.Path]::GetTempPath()) ('r05s-'+[Guid]::NewGuid().ToString('n').Substring(0,10))
Need ($wd.Length -lt 88 -and !(Test-Path -LiteralPath $wd)) 'Use a fresh short local test directory.'
[void][IO.Directory]::CreateDirectory($wd)
Write-Output "Script evidence: $wd"
$original=Join-Path $wd 'First.m';$bad=Join-Path $wd 'Second.m';$copy=Join-Path $wd 'Edited.m'
Write-Once $original ([IO.File]::ReadAllBytes((Join-Path $root 'examples/axes.m')))
$crlf=[char]13+[string][char]10
Write-Once $bad ($bom.GetPreamble()+$utf.GetBytes(('% 误例𠮷'+$crlf+'x = missing(1);'+$crlf)))
Write-Once (Join-Path $wd 'Model.graph') ([IO.File]::ReadAllBytes((Join-Path $root 'projects/minimal.graph')))
Write-Once (Join-Path $wd 'Existing.m') ($utf.GetBytes('% sentinel'+[char]10))
Write-Once (Join-Path $wd 'Nul.m') ([byte[]](37,32,0,10))
Write-Once (Join-Path $wd 'NonUtf.m') ([byte[]](0xff,0xfe,0x20,0x31))
$big=[byte[]]::new(131073)
Write-Once (Join-Path $wd 'Oversized.m') $big
$aSha=Hash $original;$bSha=Hash $bad

foreach($mode in @('exercise','reopen')){
    $a=Invoke-Fresh $app @('--self-test-script',$mode,$wd)
    Write-Once (Join-Path $wd ($mode+'.driver.txt')) ($utf.GetBytes("exit=$($a.Code)"+[char]10+$a.Out+[char]10+$a.Err))
    Need ($a.Code -eq 0) ('Script workbench test '+$mode+' failed: '+$a.Err)
}
$exercise=Get-Content -LiteralPath (Join-Path $wd 'exercise.json') -Raw|ConvertFrom-Json
$reopen=Get-Content -LiteralPath (Join-Path $wd 'reopen.json') -Raw|ConvertFrom-Json
$c=Invoke-Fresh $cli @('calc',$copy)
$badRun=Invoke-Fresh $cli @('calc',(Join-Path $wd 'InvalidCopy.m'))
Need ($exercise.assertions -ge 25 -and $reopen.assertions -eq 2) 'Missing native lifecycle assertions.'
Need ($c.Code -eq 0 -and $c.Out -ceq $exercise.dirty_run -and $c.Out -ceq $exercise.saved_run -and
    $c.Out -ceq $reopen.reopened_run) 'Native output does not equal legacy same-binary calc output for the entire result.'
Need ($badRun.Code -eq 2 -and $exercise.bad -ceq (($badRun.Out|ConvertFrom-Json).message) -and $exercise.bad.Contains('line 2')) 'B error does not equal the legacy CLI diagnostic.'
$matrix=($c.Out|ConvertFrom-Json).variables.tau
$expected=@(0.0005,0.001,0.0011,0.0022,0.002,0.004)
Need ($matrix.rows -eq 3 -and $matrix.cols -eq 2 -and $matrix.data.Count -eq $expected.Count) 'Incorrect size for tau.'
for($i=0;$i -lt $expected.Count;$i++){Need ([Math]::Abs($matrix.data[$i]-$expected[$i]) -le 1e-17) 'Incorrect independent RC time constant.'}
Need ((Hash $original) -ceq $aSha -and (Hash $bad) -ceq $bSha -and (Hash (Join-Path $wd 'InvalidCopy.m')) -ceq $bSha) 'Original or no-run copy mutated.'
[pscustomobject]@{
    app_sha256=(Hash $app);cli_sha256=(Hash $cli);native_assertions=$exercise.assertions;fresh_process_assertions=$reopen.assertions
    same_cli_full_result=$true;numeric_values=$matrix.data.Count;invalid_line=2;copy_sha256=(Hash $copy)
}|ConvertTo-Json -Compress
