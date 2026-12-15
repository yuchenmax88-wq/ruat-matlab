param(
    [Parameter(Mandatory=$true)][string] $AppDirectory
)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-diag-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($folder)
$first=Join-Path $folder 'a-CRLF.graph'
$second=Join-Path $folder 'b-LF.graph'
$evidence=Join-Path $folder 'editor-evidence.txt'
$u8=[Text.UTF8Encoding]::new($false)
$n=[string][char]10
$r=[string][char]13+$n
$note='# '+[char]0x7535+[char]0x6c14+[char]::ConvertFromUtf32(0x20bb7)
$crlf=@(([string][char]0xFEFF+$note),'ruat-graph 1','','time 0.01 0.02','block a constant V 2','block b scope V',([string][char]0x2003+'wire a b')) -join $r
$lf=@('ruat-graph 1','time 0.01 0.02','block a constant V 5','block b scope V','wire a b','') -join $n
[IO.File]::WriteAllText($first,$crlf,$u8)
[IO.File]::WriteAllText($second,$lf,$u8)
$prior=$env:RUAT_DRAFT_DIR
try{
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'drafts'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-diagnostics',('"'+$first+'"'),('"'+$second+'"'),('"'+$evidence+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native diagnostic self-test failed ($($p.ExitCode)): $folder"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Check-only harness unexpectedly created recovery storage.'}
    "Native diagnostic artifacts: $folder"
}finally{
    $env:RUAT_DRAFT_DIR=$prior
}
