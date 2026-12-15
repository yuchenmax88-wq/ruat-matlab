#requires -Version 7.2
# Creates only synthetic files in a new short Temp root, using the normal Workbench binary.
param(
 [Parameter(Mandatory)][string]$AppDirectory,
 [Parameter(Mandatory)][string]$RunDirectory,
 [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$ExpectedWorkbenchSha256,
 [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{64}\z')][string]$ExpectedCliSha256
)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$root=[IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$out=[IO.Path]::GetFullPath($RunDirectory).TrimEnd('\')
$bin=[IO.Path]::GetFullPath($AppDirectory)
function DirectoryChain($path){
 for($p=Get-Item -LiteralPath $path -Force;$p;$p=$p.Parent){
  if($p -isnot [IO.DirectoryInfo] -or !$p.Exists -or ($p.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Redirected temporary or application directory refused'}
 }
}
function Sha($path){
 $f=Get-Item -LiteralPath $path -Force
 if($f -isnot [IO.FileInfo] -or ($f.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Regular file required'}
 (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
}
function Native($parameters,$phase,[int]$timeout){
 $p=Start-Process -FilePath $app -ArgumentList $parameters -PassThru -WindowStyle Hidden -RedirectStandardError (Join-Path $out ($phase+'-stderr.log'))
 try{
  if(!$p.WaitForExit($timeout)){throw "$phase reached the isolated time limit"}
  if($p.ExitCode -ne 0){throw "$phase exit $($p.ExitCode); evidence remains in the test root"}
 }finally{if(!$p.HasExited){$p.Kill();[void]$p.WaitForExit(5000)}}
}
function RequireNativeLog($path,[int]$count){
 if((Get-Content -LiteralPath $path -Encoding UTF8 -TotalCount 1) -cne "Assertions: $count"){throw "Missing native evidence: $path"}
 Get-Content -LiteralPath $path -Encoding UTF8
}
if(![String]::Equals((Split-Path -Parent $out),$root,[StringComparison]::OrdinalIgnoreCase) -or
 $out.Length -gt 66 -or (Test-Path -LiteralPath $out)){throw 'A new short direct local Temp child is required'}
DirectoryChain $bin
DirectoryChain $root
$app=Join-Path $bin 'RUAT.Workbench.exe';$cli=Join-Path $bin 'ruat.exe'
if((Sha $app) -ine $ExpectedWorkbenchSha256 -or (Sha $cli) -ine $ExpectedCliSha256){throw 'Wrong Workbench/corresponding companion CLI'}
$pidGraph=Join-Path $PSScriptRoot '..\tests\v05_session_pid.graph'
$pidGraphSha='A9D3B396362D4132847702112ADABF9413A07FF0587B4A879152BDE7C83294FE'
if((Sha $pidGraph) -cne $pidGraphSha){throw 'Pinned analytic PID fixture differs'}
$qa=Join-Path $out 'native'
[void][IO.Directory]::CreateDirectory($qa)
Native @('--self-test-native-canvas-duplicate',('"'+$qa+'"')) 'first-native-copy' 170000
$nativeReport=Join-Path $qa 'duplicate-native.txt'
RequireNativeLog $nativeReport 29
$original=Join-Path $qa 'original-pid.ruaw';$originalSha=Sha $original
$saved=Join-Path $qa 'copied-pid.ruaw';$savedSha=Sha $saved
$draft=Join-Path $qa 'cut-copy.canvas';$draftSha=Sha $draft
$firstWave=Join-Path $qa 'native-waves\waveforms.csv'
$relocated=Join-Path $out 'relocated'
[void][IO.Directory]::CreateDirectory($relocated)
$moved=Join-Path $relocated 'copied-pid-moved.ruaw'
# Lexically known single file within two verified isolated absolute directories.
DirectoryChain $qa;DirectoryChain $relocated
[IO.File]::Move($saved,$moved)
if((Sha $moved) -cne $savedSha -or (Test-Path -LiteralPath $saved)){throw 'The test project was not moved independently'}
Native @('--self-test-native-canvas-duplicate-reopen',('"'+$moved+'"'),('"'+$firstWave+'"'),('"'+$relocated+'"')) 'fresh-native-copy' 120000
$reopen=Join-Path $relocated 'duplicate-reopened.txt'
RequireNativeLog $reopen 4
$strictCopy=Join-Path $out 'strict-copy';$strictBase=Join-Path $out 'strict-original';$strictRef=Join-Path $out 'strict-pinned'
& $cli workbench run $moved $strictCopy|Out-Null
if($LASTEXITCODE -ne 3){throw 'Expected strict unchecked result from moved copied project'}
& $cli workbench run $original $strictBase|Out-Null
if($LASTEXITCODE -ne 3){throw 'Expected strict unchecked result from original project'}
& $cli graph $pidGraph $strictRef|Out-Null
if($LASTEXITCODE -ne 3){throw 'Expected strict unchecked result from analytic fixture'}
$waveCopy=Join-Path $strictCopy 'waveforms.csv';$waveOriginal=Join-Path $strictBase 'waveforms.csv'
if((Sha $firstWave) -cne (Sha $waveCopy) -or (Sha (Join-Path $relocated 'native-waves\waveforms.csv')) -cne (Sha $waveCopy) -or
   (Sha $waveOriginal) -cne (Sha (Join-Path $strictRef 'waveforms.csv'))){throw 'Same-source native/CLI or independent original numerical parity failed'}
$raw=[IO.File]::ReadAllLines($waveCopy)
$old=[IO.File]::ReadAllLines($waveOriginal)
if($raw.Count -ne 15002 -or $old.Count -ne 15002 -or $old[0] -cne 'time_s,output_V'){throw 'Wrong complete real waveform lengths'}
$header=$raw[0].Split(',')
$iTime=[Array]::IndexOf($header,'time_s')
$iPlant=[Array]::IndexOf($header,'output_V')
$iOriginal=[Array]::IndexOf($header,'original_control_V')
$iCopy=[Array]::IndexOf($header,'copy_control_V')
if($header.Length -ne 4 -or $iTime -ne 0 -or $iPlant -lt 0 -or $iOriginal -lt 0 -or $iCopy -lt 0){throw 'Actual scope labels or units changed'}
$inv=[Globalization.CultureInfo]::InvariantCulture
$err=0.0;$last=[Double]::NegativeInfinity
for($n=1;$n -lt $raw.Length;$n++){
 $value=$raw[$n].Split(',');$base=$old[$n].Split(',')
 if($value.Length -ne 4 -or $base.Length -ne 2 -or $value[$iTime] -cne $base[0] -or $value[$iPlant] -cne $base[1]){
  throw "Original plant result not preserved at row $n"
 }
 $time=[Double]::Parse($value[$iTime],$inv)
 $copy=[Double]::Parse($value[$iCopy],$inv)
 $control=[Double]::Parse($value[$iOriginal],$inv)
 $plant=[Double]::Parse($value[$iPlant],$inv)
 if(![Double]::IsFinite($time) -or ![Double]::IsFinite($copy) -or ![Double]::IsFinite($control) -or ![Double]::IsFinite($plant) -or
    $time -le $last -or [BitConverter]::DoubleToInt64Bits($copy) -ne [BitConverter]::DoubleToInt64Bits($control)){
  throw "Original and copied controllers diverge at row $n"
 }
 $last=$time
 $u=[Math]::Max(0.0,$time-.2);$analytic=1-[Math]::Exp(-3*$u)/3-2*[Math]::Exp(-6*$u)/3
 $err=[Math]::Max($err,[Math]::Abs($plant-$analytic))
}
if($err -gt 1e-10 -or (Sha $original) -cne $originalSha -or (Sha $moved) -cne $savedSha -or (Sha $draft) -cne $draftSha -or
 (Sha $app) -ine $ExpectedWorkbenchSha256 -or (Sha $cli) -ine $ExpectedCliSha256){throw 'Analytic limit or controlled-file integrity check failed'}
[pscustomobject]@{app=(Sha $app);cli=(Sha $cli);native=(Sha $nativeReport);fresh=(Sha $reopen);project=$savedSha;original=$originalSha;draft=$draftSha;
 comparisons=15001;maxPlantErrorV=$err;copiedWaveSha256=(Sha $waveCopy);originalWaveSha256=(Sha $waveOriginal)}|ConvertTo-Json -Compress
