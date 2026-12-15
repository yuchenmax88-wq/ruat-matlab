param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-layout-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($folder)
$first=Join-Path $folder 'first.graph'
$second=Join-Path $folder 'second.graph'
$u8=[Text.UTF8Encoding]::new($false,$true)
$template=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$u8)
[IO.File]::WriteAllText($first,$template,$u8)
[IO.File]::WriteAllText($second,$template.Replace('gain V 3','gain V 5'),$u8)
$beforeA=(Get-FileHash -LiteralPath $first).Hash
$beforeB=(Get-FileHash -LiteralPath $second).Hash
$default=[string]::Join([char]10,@('ruat-layout 1','tree 1','results 1','left 230','top 520','end',''))
$oldLayout=$env:RUAT_LAYOUT_DIR
$oldDraft=$env:RUAT_DRAFT_DIR
function Invoke-Layout([string] $mode,[string] $location,[string] $case){
    $env:RUAT_LAYOUT_DIR=$location
    $out=Join-Path $folder ($case+'.txt')
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-layout',$mode,('"'+$out+'"'),('"'+$first+'"'),('"'+$second+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $out){Get-Content -LiteralPath $out}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $out)){throw "Native layout $case failed ($($p.ExitCode)): $folder"}
    "PASS $case (PID $($p.Id))"
}
try {
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'unused-drafts'
    $valid=Join-Path $folder 'prefs'
    Invoke-Layout 'write' $valid 'write'
    $file=Join-Path $valid 'layout.v1'
    $saved=(Get-FileHash -LiteralPath $file).Hash
    Invoke-Layout 'restore' $valid 'restore'
    if((Get-FileHash -LiteralPath $file).Hash -ne $saved){throw 'Restore/shortcut unexpectedly rewrote layout prefs.'}
    Invoke-Layout 'reset' $valid 'reset'
    Invoke-Layout 'default' $valid 'reset-reopen'
    $broken=[ordered]@{
        truncated=$default.Substring(0,$default.Length-3);
        offscreen=$default.Replace('left 230','left -99999').Replace('top 520','top 99999');
        unknown=$default.Replace('ruat-layout 1','ruat-layout 999');
        tooLong=('x' * 257)
    }
    foreach($case in $broken.Keys){
        $path=Join-Path $folder $case
        [void][IO.Directory]::CreateDirectory($path)
        $bad=Join-Path $path 'layout.v1'
        [IO.File]::WriteAllText($bad,$broken[$case],$u8)
        $sha=(Get-FileHash -LiteralPath $bad).Hash
        Invoke-Layout 'invalid' $path $case
        if((Get-FileHash -LiteralPath $bad).Hash -ne $sha){throw "Invalid input $case was changed on load."}
    }
    $utf=Join-Path $folder 'invalid-utf8'
    [void][IO.Directory]::CreateDirectory($utf)
    $invalidBytes=Join-Path $utf 'layout.v1'
    [IO.File]::WriteAllBytes($invalidBytes,[byte[]]@(255,254,128))
    $beforeBytes=(Get-FileHash -LiteralPath $invalidBytes).Hash
    Invoke-Layout 'invalid' $utf 'invalid-utf8'
    if((Get-FileHash -LiteralPath $invalidBytes).Hash -ne $beforeBytes){throw 'Invalid UTF-8 prefs were not left untouched.'}
    $blocked=Join-Path $folder 'blocked'
    [void][IO.Directory]::CreateDirectory((Join-Path $blocked 'layout.v1'))
    Invoke-Layout 'blocked' $blocked 'blocked'
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Layout test touched recovery storage.'}
    if((Get-FileHash -LiteralPath $first).Hash -ne $beforeA -or (Get-FileHash -LiteralPath $second).Hash -ne $beforeB){throw 'Layout test rewrote project inputs.'}
    "Verified ten separate native layout processes; artifacts $folder"
}finally{
    $env:RUAT_LAYOUT_DIR=$oldLayout
    $env:RUAT_DRAFT_DIR=$oldDraft
}

