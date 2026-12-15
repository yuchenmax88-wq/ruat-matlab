param([Parameter(Mandatory=$true)][string] $AppDirectory)
$ErrorActionPreference='Stop'
$app=Join-Path (Resolve-Path -LiteralPath $AppDirectory).Path 'RUAT.Workbench.exe'
if(!(Test-Path -LiteralPath $app -PathType Leaf)){throw 'Build the native workbench first.'}
$folder=Join-Path ([IO.Path]::GetTempPath()) ('ruat-native-source-'+[Guid]::NewGuid().ToString('N').Substring(0,10))
[void][IO.Directory]::CreateDirectory($folder)
$first=Join-Path $folder 'graph-CRLF.graph'
$second=Join-Path $folder 'graph-LF.graph'
$other=Join-Path $folder 'equation.ruat'
$evidence=Join-Path $folder 'editor-evidence.txt'
$u8=[Text.UTF8Encoding]::new($false)
$n=[string][char]10
$r=[string][char]13+$n
$template=[IO.File]::ReadAllText((Join-Path $PSScriptRoot '..\projects\minimal.graph'),$u8).Replace($r,$n)
$cn=[string][char]0x7535+[char]0x6c14+[char]::ConvertFromUtf32(0x20bb7)
[IO.File]::WriteAllText($first,$template.Replace('Stateless example',$cn).Replace($n,$r),$u8)
[IO.File]::WriteAllText($second,$template.Replace('gain V 3','gain V 5'),$u8)
[IO.File]::Copy((Join-Path $PSScriptRoot '..\projects\rc-locked.ruat'),$other,$false)
$prior=$env:RUAT_DRAFT_DIR
try {
    $env:RUAT_DRAFT_DIR=Join-Path $folder 'drafts'
    $p=Start-Process -FilePath $app -ArgumentList @('--self-test-source',('"'+$first+'"'),('"'+$second+'"'),('"'+$other+'"'),('"'+$evidence+'"')) -WindowStyle Hidden -Wait -PassThru
    if(Test-Path -LiteralPath $evidence){Get-Content -LiteralPath $evidence}
    if($p.ExitCode -ne 0 -or !(Test-Path -LiteralPath $evidence)){throw "Native source tools failed ($($p.ExitCode)): $folder"}
    if(Test-Path -LiteralPath $env:RUAT_DRAFT_DIR){throw 'Test unexpectedly created recovery storage.'}
    "Native editor artifacts: $folder"
}finally{
    $env:RUAT_DRAFT_DIR=$prior
}

