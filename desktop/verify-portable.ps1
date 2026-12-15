param(
    [Parameter(Mandatory=$true)][string] $PackagePath,
    [Parameter(Mandatory=$true)][string] $ExtractDirectory,
    [switch] $RunNativeTests,
    [string] $NativeTestRoot
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'portable-common.ps1')
Add-Type -AssemblyName System.IO.Compression
$archive=Local-PortablePath (Resolve-Path -LiteralPath $PackagePath).Path
$dest=Local-PortablePath $ExtractDirectory
if(Test-Path -LiteralPath $dest){throw 'Extraction requires a new directory.'}
$parent=[IO.Path]::GetDirectoryName($dest)
if(!(Test-Path -LiteralPath $parent -PathType Container)){throw 'Extraction parent must exist.'}
if((Get-Item -LiteralPath $parent).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Not extracting into a redirected parent.'}
$entries=[ordered]@{}
$stream=[IO.File]::Open($archive,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
try{
    if($stream.Length -gt $PortableArchiveLimit){throw 'Portable archive exceeds the inspection budget.'}
    $zip=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Read,$true,$PortableUtf8)
    try{
        if($zip.Entries.Count -ne $PortableRequired.Count){throw 'Unexpected portable inventory.'}
        foreach($entry in $zip.Entries){
            $name=$entry.FullName
            if(($PortableRequired -cnotcontains $name) -or $entries.Contains($name)){throw 'Unexpected or duplicate portable entry.'}
            if($entry.Length -le 0 -or $entry.Length -gt $PortableMemberLimit){throw 'Unexpected entry size.'}
            $piece=$entry.Open()
            try{$entries[$name]=Read-LimitedPortableStream $piece $PortableMemberLimit}
            finally{$piece.Dispose()}
        }
    }finally{$zip.Dispose()}
}finally{$stream.Dispose()}
foreach($name in $PortableRequired){if(!$entries.Contains($name)){throw "Missing $name."}}
$canonical=$PortableRequired
if(($entries.Keys -join '|') -cne ($canonical -join '|')){throw 'Noncanonical package member order.'}
$recorded=$PortableUtf8.GetString([byte[]]$entries['SHA256SUMS.txt'])
if($recorded -cne (Portable-Manifest $entries)){throw 'File manifest verification failed.'}

[void][IO.Directory]::CreateDirectory($dest)
foreach($name in $entries.Keys){
    $path=Join-Path $dest $name
    $file=[IO.FileStream]::new($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        [byte[]]$bytes=$entries[$name]
        $file.Write($bytes,0,$bytes.Length)
    }finally{$file.Dispose()}
    if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -cne (Portable-Hash $entries[$name])){throw "Extracted member changed: $name"}
}
"Verified manifest and fresh extraction: $dest"
if($RunNativeTests){
    $temp=Local-PortablePath ([IO.Path]::GetTempPath())
    $scratch=if($NativeTestRoot){
        Local-PortablePath $NativeTestRoot
    }else{
        Join-Path $temp ('r05-qa-'+[Guid]::NewGuid().ToString('N').Substring(0,8))
    }
    if(!$scratch.StartsWith($temp.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase) -or
        $scratch.Length -gt 94 -or (Test-Path -LiteralPath $scratch)){
        throw 'Native QA requires a short new child of the local temporary directory.'
    }
    $p=Get-Item -LiteralPath (Split-Path -Parent $scratch) -Force
    for(;$p;$p=$p.Parent){
        if($p -isnot [IO.DirectoryInfo] -or !$p.Exists -or ($p.Attributes -band [IO.FileAttributes]::ReparsePoint)){
            throw 'Not running native QA with a redirected temporary directory.'
        }
    }
    [void][IO.Directory]::CreateDirectory($scratch)
    $saveTemp=$env:TEMP;$saveTmp=$env:TMP
    $draft=$env:RUAT_DRAFT_DIR;$layout=$env:RUAT_LAYOUT_DIR;$theme=$env:RUAT_APPEARANCE_DIR
    $tests=@('layout','database','source','workspace','diagnostics','tabs','recovery','model-library',
        'debug','appearance','source-history','gain-properties')
    try{
        $env:TEMP=$scratch;$env:TMP=$scratch
        $env:RUAT_DRAFT_DIR=Join-Path $scratch 'base-drafts'
        $env:RUAT_LAYOUT_DIR=Join-Path $scratch 'base-layout'
        $env:RUAT_APPEARANCE_DIR=Join-Path $scratch 'base-theme'
        foreach($test in $tests){
            $script=Join-Path $PSScriptRoot ('test-'+$test+'.ps1')
            $cmd=@{AppDirectory=$dest}
            if($test -ceq 'recovery'){$cmd.TestDirectory=Join-Path $scratch 'r'}
            if($test -ceq 'model-library'){$cmd.OutputDirectory=Join-Path $scratch 'm'}
            & $script @cmd
        }
        "Passed all $($tests.Count) native V0.5 regression suites from the freshly extracted binaries."
    }finally{
        $env:TEMP=$saveTemp;$env:TMP=$saveTmp
        $env:RUAT_DRAFT_DIR=$draft;$env:RUAT_LAYOUT_DIR=$layout;$env:RUAT_APPEARANCE_DIR=$theme
    }
}elseif($NativeTestRoot){
    throw '-NativeTestRoot is only used with -RunNativeTests.'
}
