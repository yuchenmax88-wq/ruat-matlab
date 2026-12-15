#requires -Version 7.2
# Synthetic same-window native Canvas smoke; no application installation,
# real projects/settings, browser, Rust rebuild or network.
param(
 [Parameter(Mandatory=$true)][string]$AppDirectory,
 [Parameter(Mandatory=$true)][string]$RunDirectory,
 [string]$ExpectedWorkbenchSha256,
 [string]$ExpectedCliSha256
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$root=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$outer=[IO.Path]::GetFullPath($RunDirectory).TrimEnd('\')
$bin=[IO.Path]::GetFullPath($AppDirectory)
if(!$outer.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase) -or $outer.Length -gt 66 -or
 (Test-Path -LiteralPath $outer)){throw 'Choose a short new child of the local temporary directory.'}
foreach($physical in @((Split-Path -Parent $outer),$bin)){
 for($q=Get-Item -LiteralPath $physical;$q;$q=$q.Parent){
  if(($q -isnot [IO.DirectoryInfo]) -or !$q.Exists -or ($q.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'No redirected test or executable folders.'}
 }
}
$app=Join-Path $bin 'RUAT.Workbench.exe';$cli=Join-Path $bin 'ruat.exe'
foreach($file in @($app,$cli)){
 $f=Get-Item -LiteralPath $file
 if($f.PSIsContainer -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Expected regular companion executables.'}
}
$appHash=(Get-FileHash -LiteralPath $app).Hash
$cliHash=(Get-FileHash -LiteralPath $cli).Hash
if(($ExpectedWorkbenchSha256 -and $appHash -ine $ExpectedWorkbenchSha256) -or
   ($ExpectedCliSha256 -and $cliHash -ine $ExpectedCliSha256)){throw 'Executable does not match the expected binary.'}
$fixture=Join-Path $PSScriptRoot '..\tests\v05_session_pid.graph'
if((Get-FileHash -LiteralPath $fixture).Hash -cne 'A9D3B396362D4132847702112ADABF9413A07FF0587B4A879152BDE7C83294FE'){throw 'Expected only the approved synthetic PID graph.'}
$qa=Join-Path $outer 'qa'
[void][IO.Directory]::CreateDirectory($qa)
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldAppearance=$env:RUAT_APPEARANCE_DIR
try{
 $env:RUAT_DRAFT_DIR=Join-Path $outer 'drafts'
 $env:RUAT_LAYOUT_DIR=Join-Path $outer 'layout'
 $env:RUAT_APPEARANCE_DIR=Join-Path $outer 'theme'
 $process=Start-Process -FilePath $app -ArgumentList @('--self-test-native-canvas',('"'+$qa+'"')) -WindowStyle Hidden -PassThru -RedirectStandardError (Join-Path $outer 'native-stderr.log')
 try{
  if(!$process.WaitForExit(120000)){throw 'Timed out waiting for the isolated Workbench.'}
  $proof=Join-Path $qa 'native-canvas-evidence.txt'
  if(Test-Path -LiteralPath $proof){Get-Content -LiteralPath $proof -Encoding UTF8}
  if($process.ExitCode -ne 0 -or !(Test-Path -LiteralPath $proof)){throw "Native Canvas did not pass: $($process.ExitCode)"}
 }finally{if(!$process.HasExited){$process.Kill();[void]$process.WaitForExit(5000)}}

 $strict=Join-Path $qa 'strict-pid'
 & $cli graph $fixture $strict | Out-Null
 if($LASTEXITCODE -ne 3){throw 'Independent strict graph must report an unchecked successful calculation.'}
 $expected=(Get-FileHash -LiteralPath (Join-Path $strict 'waveforms.csv')).Hash
 $native=Join-Path $qa 'native-waves\waveforms.csv'
 if((Get-FileHash -LiteralPath $native).Hash -cne $expected){throw 'Independent CLI and native result bytes differ.'}
 $lines=[IO.File]::ReadAllLines($native)
 if($lines.Length -ne 15002 -or $lines[0] -cne 'time_s,output_V'){throw 'Not the verified 15,001-point waveform packet.'}
 $inv=[Globalization.CultureInfo]::InvariantCulture
 $max=0.0;$maxGrid=0.0;$previous=[Double]::NegativeInfinity
 for($i=1;$i -lt $lines.Length;$i++){
  $fields=$lines[$i].Split(',')
  if($fields.Length -ne 2){throw 'Unexpected sample columns.'}
  $time=[Double]::Parse($fields[0],$inv)
  if(![Double]::IsFinite($time) -or $time -le $previous){throw 'Sample times must be finite and strictly increasing.'}
  $previous=$time
  $maxGrid=[Math]::Max($maxGrid,[Math]::Abs($time-($i-1)/10000.0))
  $u=[Math]::Max(0.0,$time-.2)
  $want=1-[Math]::Exp(-3*$u)/3-2*[Math]::Exp(-6*$u)/3
  $actual=[Double]::Parse($fields[1],$inv)
  if(![Double]::IsFinite($actual)){throw 'Nonfinite observation.'}
  $max=[Math]::Max($max,[Math]::Abs($actual-$want))
 }
 if($max -gt 1e-10 -or $maxGrid -gt 1e-12 -or (Get-FileHash -LiteralPath $app).Hash -cne $appHash -or
    (Get-FileHash -LiteralPath $cli).Hash -cne $cliHash){throw 'Closed-form oracle or binary identity changed.'}
 $original=Join-Path $qa '闭环 PID.ruaw'
 $archiveHash=(Get-FileHash -LiteralPath $original).Hash
 $relocated=Join-Path $outer 'relocated'
 [void][IO.Directory]::CreateDirectory($relocated)
 $moved=Join-Path $relocated 'moved-pid.ruaw'
 [IO.File]::Copy($original,$moved,$false)
 if((Get-FileHash -LiteralPath $moved).Hash -cne $archiveHash){throw 'Relocated project bytes differ.'}
 $reopen=Start-Process -FilePath $app -ArgumentList @('--self-test-native-canvas-reopen',('"'+$moved+'"'),('"'+$native+'"'),('"'+$relocated+'"')) -WindowStyle Hidden -PassThru -RedirectStandardError (Join-Path $outer 'reopen-stderr.log')
 try{
  if(!$reopen.WaitForExit(120000)){throw 'Timed out waiting for the fresh isolated Workbench.'}
  $reopenProof=Join-Path $relocated 'relocated-checks.txt'
  if($reopen.ExitCode -ne 0 -or !(Test-Path -LiteralPath $reopenProof) -or
     (Get-Content -LiteralPath $reopenProof -Encoding UTF8 -TotalCount 1) -cne 'Assertions: 9'){
   throw "Fresh process did not pass the native reopen gate: $($reopen.ExitCode)"
  }
 }finally{if(!$reopen.HasExited){$reopen.Kill();[void]$reopen.WaitForExit(5000)}}
 if((Get-FileHash -LiteralPath $original).Hash -cne $archiveHash -or
    (Get-FileHash -LiteralPath $moved).Hash -cne $archiveHash -or
    (Get-FileHash -LiteralPath (Join-Path $relocated 'waves\waveforms.csv')).Hash -cne $expected -or
    (Get-FileHash -LiteralPath $app).Hash -cne $appHash -or (Get-FileHash -LiteralPath $cli).Hash -cne $cliHash){
  throw 'Relocation, fresh native waveform, or binary bytes changed.'
 }
 "Relocated same project SHA256 $archiveHash; fresh-process native checks: $reopenProof"
 "Native Workbench and strict CLI: 15,001 exact sample pairs; maximum closed-form error $max V; maximum grid error $maxGrid s; CSV SHA256 $expected"
 "Synthetic evidence: $qa"
}finally{
 $env:RUAT_DRAFT_DIR=$oldDraft
 $env:RUAT_LAYOUT_DIR=$oldLayout
 $env:RUAT_APPEARANCE_DIR=$oldAppearance
}
