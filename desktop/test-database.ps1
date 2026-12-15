param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-db-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($folder)
$first=Join-Path $folder 'a.ruat'
$second=Join-Path $folder 'b.ruat'
$none=Join-Path $folder 'none.graph'
$legacy=Join-Path $folder 'legacy.ruat'
$catalog=Join-Path $folder 'legacy.tsv'
$evidence=Join-Path $folder 'db-evidence.txt'
$u8=[Text.UTF8Encoding]::new($false,$true)
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
[IO.File]::Copy((Join-Path $root 'tests/v05_bindings_locked.ruat'),$first,$false)
[IO.File]::Copy((Join-Path $root 'projects/minimal.graph'),$none,$false)
[IO.File]::Copy((Join-Path $root 'projects/rc.ruat'),$legacy,$false)
[IO.File]::Copy((Join-Path $root 'data/catalog.tsv'),$catalog,$false)
$extra=(0..34 | ForEach-Object { 'use Vx{0:00} Supply' -f $_ }) -join [char]10
$t=[string][char]9
$other=[IO.File]::ReadAllText($first,$u8).Replace('Supply=Feed@2','Supply=Feed@1').Replace(
    ('Feed'+$t+'2'+$t+'5'+$t+'V'),('Feed'+$t+'1'+$t+'12'+$t+'V')).Replace(
    '25 C stabilized','40 C provisional').Replace('state Vc',($extra+[char]10+'state Vc'))
[IO.File]::WriteAllText($second,$other,$u8)
$prior=$env:RUAT_DRAFT_DIR
try {
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'drafts'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-database',('"'+$first+'"'),('"'+$second+'"'),('"'+$none+'"'),('"'+$legacy+'"'),('"'+$catalog+'"'),('"'+$evidence+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native database self-test failed ($($p.ExitCode)): $folder"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Inspector unexpectedly created recovery storage.'}
    "Native database artifacts: $folder"
}finally{
    $env:RUAT_DRAFT_DIR=$prior
}

