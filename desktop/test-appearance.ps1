param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$dir=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-appearance-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($dir)
$a=Join-Path $dir 'PID 中文 工程.graph';$b=Join-Path $dir 'another source.graph';$dest=Join-Path $dir '另存 工程.ruaw'
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$a,$false)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\tests\v05_session_multirate.graph'),$b,$false)
$oldAppearance=$env:RUAT_APPEARANCE_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldDraft=$env:RUAT_DRAFT_DIR
function Invoke-Case($mode,$label) {
    $evidence=Join-Path $dir ($label+'.txt')
    $argv=@('--self-test-appearance',$mode,('"'+$evidence+'"'),('"'+$a+'"'),('"'+$b+'"'),('"'+$dest+'"'))
    $child=Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($child.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "$label failed ($($child.ExitCode)). $dir"}
}
try{
    $env:RUAT_APPEARANCE_DIR=Join-Path $dir 'appearance'
    $env:RUAT_LAYOUT_DIR=Join-Path $dir 'layout'
    $env:RUAT_DRAFT_DIR=Join-Path $dir 'must-not-exist'
    Invoke-Case 'write' 'write'
    Invoke-Case 'read' 'restore'
    Invoke-Case 'reset' 'reset'
    Invoke-Case 'read-default' 'restored-reset'
    $fixtures=[ordered]@{
      'unknown-schema'=[Text.Encoding]::ASCII.GetBytes("ruat-appearance 2"+"$([char]10)language en$([char]10)theme dark$([char]10)end$([char]10)")
      'invalid-utf8'=[byte[]]@(255,254,253)
      'oversized'=[Text.Encoding]::ASCII.GetBytes(('x'*129))
      'truncated'=[Text.Encoding]::ASCII.GetBytes("ruat-appearance 1$([char]10)language en$([char]10)theme dark")
      'unknown-language'=[Text.Encoding]::ASCII.GetBytes("ruat-appearance 1$([char]10)language zh-Hant$([char]10)theme dark$([char]10)end$([char]10)")
    }
    foreach($key in $fixtures.Keys){
        $env:RUAT_APPEARANCE_DIR=Join-Path $dir $key
        [void][IO.Directory]::CreateDirectory($env:RUAT_APPEARANCE_DIR)
        $file=Join-Path $env:RUAT_APPEARANCE_DIR 'appearance.v1'
        [IO.File]::WriteAllBytes($file,$fixtures[$key])
        $hash=(Get-FileHash -LiteralPath $file).Hash
        Invoke-Case 'invalid' $key
        if((Get-FileHash -LiteralPath $file).Hash -ne $hash){throw "Changed original invalid preferences: $key"}
    }
    $env:RUAT_APPEARANCE_DIR=Join-Path $dir 'blocked'
    [void][IO.Directory]::CreateDirectory((Join-Path $env:RUAT_APPEARANCE_DIR 'appearance.v1'))
    Invoke-Case 'blocked' 'blocked'
    $redirectRoot=Join-Path $dir 'redirect-fixture'
    [void][IO.Directory]::CreateDirectory($redirectRoot)
    $redirectFile=Join-Path $redirectRoot 'appearance.v1'
    [IO.File]::WriteAllText($redirectFile,"ruat-appearance 1$([char]10)language zh-Hans$([char]10)theme dark$([char]10)end$([char]10)",[Text.UTF8Encoding]::new($false))
    $redirectHash=(Get-FileHash -LiteralPath $redirectFile).Hash
    $env:RUAT_APPEARANCE_DIR=Join-Path $dir 'junction'
    [void](New-Item -ItemType Junction -Path $env:RUAT_APPEARANCE_DIR -Target $redirectRoot)
    Invoke-Case 'redirected' 'redirected'
    if((Get-FileHash -LiteralPath $redirectFile).Hash -ne $redirectHash -or
        @(Get-ChildItem -LiteralPath $redirectRoot -Force).Count -ne 1){throw 'A redirected preference target changed.'}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Appearance tests unexpectedly wrote recovery storage.'}
    if(!(Test-Path -LiteralPath $dest -PathType Leaf)){throw 'The Unicode-named independent project copy is missing.'}
    "Native appearance evidence: $dir"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldAppearance
}
