param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$appRoot=(Resolve-Path -LiteralPath $AppDirectory).Path
$app=Join-Path $appRoot 'RUAT.Workbench.exe'
$cli=Join-Path $appRoot 'ruat.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)){throw 'Build the native workbench and Rust companion first.'}
$work=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-history-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($work)
$first=Join-Path $work '工程甲 A.graph';$second=Join-Path $work '工程乙 B.graph'
$save=Join-Path $work '正常另存.ruaw';$recover=Join-Path $work '恢复另存.ruaw'
$fixture=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'))
$lf=[string][char]10;$crlf=[string][char]13+[char]10
$fixture=$fixture.Replace($crlf,$lf).Replace($lf,$crlf)
$fixture=$fixture.TrimEnd([char]13,[char]10)+$crlf+'# 甲𠮷'+$crlf
$utf8=[Text.UTF8Encoding]::new($false,$true)
[IO.File]::WriteAllText($first,$fixture,$utf8)
[IO.File]::WriteAllText($second,$fixture,$utf8)
$hashA=(Get-FileHash -LiteralPath $first).Hash;$hashB=(Get-FileHash -LiteralPath $second).Hash
$oldDraft=$env:RUAT_DRAFT_DIR;$oldLayout=$env:RUAT_LAYOUT_DIR;$oldAppearance=$env:RUAT_APPEARANCE_DIR
function Open-Case($mode,$dest,$evidence) {
    $argv=@('--self-test-source-history',$mode,('"'+$first+'"'),('"'+$second+'"'),('"'+$dest+'"'),('"'+$evidence+'"'))
    Start-Process -FilePath $app -ArgumentList $argv -WindowStyle Hidden -PassThru
}
function Run-Case($mode,$dest,$evidence) {
    $child=Open-Case $mode $dest $evidence
    try {
        if(!$child.WaitForExit(60000)){throw "Native source history $mode did not finish. $work"}
        if(Test-Path -LiteralPath $evidence -PathType Leaf){Get-Content -Encoding UTF8 -LiteralPath $evidence}
        if($child.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence -PathType Leaf)){throw "$mode failed ($($child.ExitCode)). $work"}
    }finally{if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(5000)}}
}
try{
    $env:RUAT_LAYOUT_DIR=Join-Path $work 'not-layout'
    $env:RUAT_APPEARANCE_DIR=Join-Path $work 'not-appearance'
    $env:RUAT_DRAFT_DIR=Join-Path $work 'normal-drafts'
    Run-Case 'history' $save (Join-Path $work 'history.txt')

    $env:RUAT_DRAFT_DIR=Join-Path $work 'crash-drafts'
    $marker=Join-Path $work 'crash-ready.txt'
    $crash=Open-Case 'crash-ready' $recover $marker
    try{
        $line=$null
        for($i=0;$i -lt 300 -and !$crash.HasExited;$i++){
            if(Test-Path -LiteralPath $marker -PathType Leaf){
                try{$line=[IO.File]::ReadAllText($marker,$utf8).Trim()}catch [IO.IOException]{}
                if($line){break}
            }
            Start-Sleep -Milliseconds 100
        }
        if($crash.HasExited -or $line -notmatch "^READY (\d+) $($crash.Id)$"){
            if(Test-Path -LiteralPath $marker){Get-Content -Encoding UTF8 -LiteralPath $marker}
            throw "The owned native process never acknowledged a flushed draft. $work"
        }
        "PASS crash-ready dedicated process $($crash.Id), assertions: $($Matches[1])"
        # It has flushed A, undone B, and is now idle. Abort this exact owned
        # process without a closing event; never use a name-wide kill.
        $crash.Kill()
        if(!$crash.WaitForExit(5000)){throw 'Owned crash fixture did not terminate.'}
    }finally{if(!$crash.HasExited){$crash.Kill();[void]$crash.WaitForExit(5000)}}
    Run-Case 'crash-restore' $recover (Join-Path $work 'crash-restore.txt')
    foreach($case in @(@($save,6),@($recover,8))){
        $raw=& $cli workbench run $case[0]
        $code=$LASTEXITCODE;$json=$raw | ConvertFrom-Json
        $channel=$json.preview.channels[0];$expected=$case[1]
        if($code -ne 3 -or $json.status -ne 'unchecked' -or $channel.unit -ne 'V' -or $channel.name -ne 'y' -or
            $channel.values.Count -ne 4 -or @($channel.values | Where-Object {$_ -ne $expected}).Count -ne 0){
            throw "Independent CLI parity failed for expected $expected V."
        }
        "PASS native saved copy / independent CLI: four y samples at $expected V, unchecked exit 3."
    }
    if((Get-FileHash -LiteralPath $first).Hash -ne $hashA -or (Get-FileHash -LiteralPath $second).Hash -ne $hashB -or
        (Test-Path -LiteralPath $env:RUAT_LAYOUT_DIR) -or (Test-Path -LiteralPath $env:RUAT_APPEARANCE_DIR)){
        throw 'A synthetic original or unrelated preferences changed.'
    }
    "Native source history evidence: $work"
}finally{
    $env:RUAT_DRAFT_DIR=$oldDraft;$env:RUAT_LAYOUT_DIR=$oldLayout;$env:RUAT_APPEARANCE_DIR=$oldAppearance
}
