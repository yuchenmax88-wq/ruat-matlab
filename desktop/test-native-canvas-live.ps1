#requires -Version 7.2
# Synthetic-only. Run the normal built Workbench and its matching CLI.
param(
 [Parameter(Mandatory)][string]$AppDirectory,
 [Parameter(Mandatory)][string]$RunDirectory,
 [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$ExpectedWorkbenchSha256,
 [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$ExpectedCliSha256
)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$inv=[Globalization.CultureInfo]::InvariantCulture
$root=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$out=[IO.Path]::GetFullPath($RunDirectory)
function PlainDirectory($path){
 for($i=Get-Item -LiteralPath $path -Force;$i;$i=$i.Parent){
  if($i -isnot [IO.DirectoryInfo] -or !$i.Exists -or ($i.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Redirected or invalid directory refused'}
 }
}
function Sha($file){
 $x=Get-Item -LiteralPath $file -Force
 if($x -isnot [IO.FileInfo] -or ($x.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Choose a regular synthetic file'}
 (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
}
if(!$out.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase) -or $out.Length -gt 69 -or (Test-Path -LiteralPath $out)){throw 'Use a short, new child of the active local Temp directory'}
PlainDirectory (Split-Path -Parent $out)
$bin=[IO.Path]::GetFullPath($AppDirectory)
PlainDirectory $bin
$app=Join-Path $bin 'RUAT.Workbench.exe';$cli=Join-Path $bin 'ruat.exe'
$pidGraph=Join-Path $PSScriptRoot '..\tests\v05_session_pid.graph'
$graph=Join-Path $PSScriptRoot '..\tests\v05_session_multirate.graph'
if((Sha $app) -ine $ExpectedWorkbenchSha256 -or (Sha $cli) -ine $ExpectedCliSha256){throw 'Wrong Workbench or CLI'}
$pidGraphSha='A9D3B396362D4132847702112ADABF9413A07FF0587B4A879152BDE7C83294FE'
$mixedSha='76F027E637986AC45656FA48700E7F80C9957DF5CEC8E26B0685DCA7A2FBFE26'
if((Sha $pidGraph) -cne $pidGraphSha -or (Sha $graph) -cne $mixedSha){throw 'Signed synthetic fixtures changed'}
[void][IO.Directory]::CreateDirectory($out)
$mixedInput=Join-Path $out 'mixed-rate.ruaw'
& $cli workbench pack $graph $mixedInput | Out-Null
if($LASTEXITCODE -ne 0){throw 'Could not pack the exact old mixed-rate fixture'}
$packedSha=Sha $mixedInput
$ui=Join-Path $out 'ui'
[void][IO.Directory]::CreateDirectory($ui)
$pidInput=Join-Path $ui 'pid-from-native-blank.ruaw'
$argv=@('--self-test-native-canvas-live',('"'+$mixedInput+'"'),('"'+$ui+'"'))
$p=Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $out 'stdout.log') -RedirectStandardError (Join-Path $out 'stderr.log')
try{
 if(!$p.WaitForExit(195000)){throw 'Isolated live Scope did not complete within the test deadline'}
 $e=Join-Path $ui 'native-live-evidence.txt'
 if(Test-Path -LiteralPath $e){Get-Content -LiteralPath $e -Encoding UTF8}
 if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $e) -or
    (Get-Content -LiteralPath $e -Encoding UTF8 -TotalCount 1) -cne 'Assertions: 38' -or
    !(Test-Path -LiteralPath $pidInput -PathType Leaf) -or !(Test-Path -LiteralPath (Join-Path $ui 'default-live-scope.png') -PathType Leaf)){
   throw ('Native live window did not pass or did not build its requested project: '+$p.ExitCode)
 }
}finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
function Compare-SealedCanvasWave($expectedFile,$actualFile,[int]$count,[bool]$isPid){
 $expected=[IO.File]::ReadAllLines($expectedFile)
 $actual=[IO.File]::ReadAllLines($actualFile)
 if($expected.Length -ne $count+1 -or $actual.Length -ne $count+1 -or $actual[0] -cne $expected[0]){throw 'Channel headers or sample counts differ'}
 $err=0.0;$grid=0.0;$last=[Double]::NegativeInfinity
 for($i=1;$i -le $count;$i++){
  $a=$actual[$i].Split(',');$v=$expected[$i].Split(',')
  if($a.Length -ne $v.Length -or !$a.Length){throw 'Wrong emitted channel count'}
  for($k=0;$k -lt $a.Length;$k++){
   if($a[$k] -cnotmatch '\A-?[0-9]\.[0-9]{17}e-?[0-9]{1,3}\z'){throw 'Not raw native .17e decimal output'}
   $n=[Double]::Parse($a[$k],$inv);$q=[Double]::Parse($v[$k],$inv)
   if(![Double]::IsFinite($n) -or [BitConverter]::DoubleToInt64Bits($n) -ne [BitConverter]::DoubleToInt64Bits($q)){throw 'Actual scope and strict CLI samples differ'}
   if($k -eq 0){$t=$n}
  }
  if($t -le $last){throw 'Non-increasing time at accepted boundaries'}
  $last=$t
  if($isPid){
   $u=[Math]::Max(0.0,$t-.2)
   $exact=1-[Math]::Exp(-3*$u)/3-2*[Math]::Exp(-6*$u)/3
   $err=[Math]::Max($err,[Math]::Abs([Double]::Parse($a[1],$inv)-$exact))
   $grid=[Math]::Max($grid,[Math]::Abs($t-($i-1)/10000.0))
  }
 }
 if($err -gt 1e-10 -or $grid -gt 1e-12){throw 'Independent PID analytic/time grid guard'}
 [ordered]@{rows=$count;maxAbsV=$err;maxTime=$grid;csvSha256=(Sha $actualFile)}
}
$pidSha=Sha $pidInput
$a=Join-Path $out 'strict-pid';$b=Join-Path $out 'strict-mixed';$g=Join-Path $out 'strict-pinned-graph'
$pa=(& $cli workbench run $pidInput $a|Out-String)|ConvertFrom-Json
if($LASTEXITCODE -ne 3){throw 'Expected unchecked PID result from strict CLI'}
& $cli graph $pidGraph $g | Out-Null
if($LASTEXITCODE -ne 3 -or (Sha (Join-Path $g 'waveforms.csv')) -cne (Sha (Join-Path $a 'waveforms.csv'))){
 throw 'Native-created project and pinned strict PID must agree at every sample without rerunning the native session'
}
$pb=(& $cli workbench run $mixedInput $b|Out-String)|ConvertFrom-Json
if($LASTEXITCODE -ne 3 -or $pb.engine.solver -cne 'bdf2' -or @($pb.engine.events).Count -ne 8){throw 'Expected unchecked BDF2 reference with eight events'}
$res=[ordered]@{pid=(Compare-SealedCanvasWave (Join-Path $a 'waveforms.csv') (Join-Path $ui 'pid.csv') 15001 $true);
 mixed=(Compare-SealedCanvasWave (Join-Path $b 'waveforms.csv') (Join-Path $ui 'mixed.csv') 31 $false);mixedEventCount=8;
 projectSha256=$pidSha;workbenchSha256=(Sha $app);cliSha256=(Sha $cli);actualNativeEvidenceSha256=(Sha $e)}
if((Sha $pidGraph) -cne $pidGraphSha -or (Sha $pidInput) -cne $pidSha -or (Sha $graph) -cne $mixedSha -or
 (Sha $mixedInput) -cne $packedSha -or (Sha $app) -ine $ExpectedWorkbenchSha256 -or (Sha $cli) -ine $ExpectedCliSha256 -or
 @(Get-ChildItem -LiteralPath $ui -File -Force -Filter '*.stage').Count){throw 'Input, application, or staging invariant did not hold'}
$res|ConvertTo-Json -Depth 5
'COMMITTED NATIVE LIVE SCOPE AND EXACT SEALED EXPORT PASSED'
