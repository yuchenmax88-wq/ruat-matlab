param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$root=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $root 'RUAT.Workbench.exe';$cli=Join-Path $root 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Build both the WinForms app and Rust companion.'}
$run=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-gain-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($run)
$a=Join-Path $run '增益 甲.graph';$b=Join-Path $run '另一个 图.graph'
$canvas=Join-Path $run '固定画布文本.canvas';$locked=Join-Path $run '画布工程.ruaw'
$copy=Join-Path $run '已另存 增益.ruaw'
$crlf=[string][char]13+[char]10
$line='  block triple'+[char]9+'gain V'+[char]9+'3  # 旧值 = 3；𠮷，不是另一个参数'
$graph=(@('# 中文𠮷；先出现的3不是参数','ruat-graph 1','time 0.1 0.3',
    'block u constant mV 2000','block untouched gain V 3 # another 3',$line,
    'block y scope V','block z scope V','wire u untouched','wire u triple','wire triple y','wire untouched z') -join $crlf)+$crlf
[IO.File]::WriteAllText($a,$graph,[Text.UTF8Encoding]::new($true,$true))
$normal=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'))
[IO.File]::WriteAllText($b,$normal.Replace('gain V 3','gain V 5'),[Text.UTF8Encoding]::new($false,$true))
[IO.File]::WriteAllText($canvas,'A fixed project asset. Do not replace the graph separately.',[Text.UTF8Encoding]::new($false,$true))
& $cli workbench pack $a $locked --canvas $canvas
if($LASTEXITCODE -ne 0){throw 'Could not build fixed Canvas fixture.'}
$hashA=(Get-FileHash -LiteralPath $a).Hash;$hashB=(Get-FileHash -LiteralPath $b).Hash;$hashLock=(Get-FileHash -LiteralPath $locked).Hash
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldTheme=$env:RUAT_APPEARANCE_DIR
function Case($mode){
    $evidence=Join-Path $run ($mode+'.txt')
    $argv=@('--self-test-gain',$mode,('"'+$a+'"'),('"'+$b+'"'),('"'+$locked+'"'),('"'+$copy+'"'),('"'+$evidence+'"'))
    $child=Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -PassThru
    try{
        if(!$child.WaitForExit(90000)){throw "Native Gain $mode timed out: $run"}
        if(Test-Path -LiteralPath $evidence){Get-Content -Encoding UTF8 -LiteralPath $evidence}
        if($child.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Gain $mode failed ($($child.ExitCode)): $run"}
    }finally{if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}}
}
try{
    $env:RUAT_DRAFT_DIR=Join-Path $run 'private-test-drafts'
    $env:RUAT_LAYOUT_DIR=Join-Path $run 'not-layout'
    $env:RUAT_APPEARANCE_DIR=Join-Path $run 'not-appearance'
    Case 'exercise'
    Case 'reopen'
    $beforeRaw=& $cli workbench run $a
    $beforeCode=$LASTEXITCODE
    $afterRaw=& $cli workbench run $copy
    $afterCode=$LASTEXITCODE
    $before=$beforeRaw | ConvertFrom-Json
    $after=$afterRaw | ConvertFrom-Json
    if($beforeCode -ne 3 -or $afterCode -ne 3 -or $before.status -ne 'unchecked' -or $after.status -ne 'unchecked'){
        throw 'Independent CLI lost the correct unchecked status.'
    }
    if($before.preview.channels.Count -ne 2 -or $after.preview.channels.Count -ne 2){throw 'Unexpected scope count.'}
    foreach($case in @(@($before,'y',6),@($after,'y',8.5),@($after,'z',6))){
        $data=$case[0];$channel=$case[1];$target=$case[2]
        $q=@($data.preview.channels | Where-Object {$_.name -ceq $channel})
        if($q.Count -ne 1 -or $q[0].unit -ne 'V' -or $q[0].values.Count -ne 4 -or @($q[0].values | Where-Object {$_ -ne $target}).Count -ne 0){
            throw "Independent analytic/CLI check failed for $channel, expected $target V."
        }
        "PASS four $channel samples at $target V (independent CLI, unchecked)."
    }
    if((Get-FileHash -LiteralPath $a).Hash -ne $hashA -or (Get-FileHash -LiteralPath $b).Hash -ne $hashB -or
        (Get-FileHash -LiteralPath $locked).Hash -ne $hashLock -or (Test-Path -LiteralPath $env:RUAT_LAYOUT_DIR) -or
        (Test-Path -LiteralPath $env:RUAT_APPEARANCE_DIR)){throw 'Original source, Canvas project, or unrelated preferences changed.'}
    "Native Gain properties evidence: $run"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldTheme
}
