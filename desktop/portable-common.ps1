# Helpers for the local portable ZIP. No process execution or package discovery.
$PortableMemberLimit = 8 * 1024 * 1024
$PortableArchiveLimit = 26 * 1024 * 1024
$PortableUtf8 = [Text.UTF8Encoding]::new($false,$true)
$PortableRequired = @('RUAT.Workbench.exe','ruat.exe','LICENSE.txt','README.txt','SHA256SUMS.txt')

function Local-PortablePath([string] $Path) {
    $p=[IO.Path]::GetFullPath($Path)
    if($p -notmatch '\A[A-Za-z]:\\'){throw 'Portable packaging requires a local drive path.'}
    $drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($p))
    if($drive.DriveType -eq [IO.DriveType]::Network){throw 'Mapped network drives are not supported.'}
    return $p
}

function Read-LimitedPortableStream([IO.Stream] $Stream,[int] $Limit) {
    $memory=[IO.MemoryStream]::new()
    try {
        $buf=[byte[]]::new(65536)
        while(($n=$Stream.Read($buf,0,$buf.Length)) -gt 0) {
            if($memory.Length+$n -gt $Limit){throw "Portable member exceeds $Limit bytes."}
            $memory.Write($buf,0,$n)
        }
        if($memory.Length -eq 0){throw 'Empty portable member.'}
        return ,$memory.ToArray()
    }finally{
        $memory.Dispose()
    }
}

function Read-PortableFile([string] $Path) {
    $entry=Get-Item -LiteralPath $Path
    if($entry.PSIsContainer -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)){
        throw "Not a plain package input: $($entry.Name)"
    }
    $stream=[IO.File]::Open($entry.FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try { return ,(Read-LimitedPortableStream $stream $PortableMemberLimit) }
    finally { $stream.Dispose() }
}

function Portable-Hash([byte[]] $Bytes) {
    $sha=[Security.Cryptography.SHA256]::Create()
    try {return [BitConverter]::ToString($sha.ComputeHash($Bytes)).Replace('-','')}
    finally {$sha.Dispose()}
}

function Portable-Manifest($Members) {
    $rows=foreach($key in $Members.Keys){
        if($key -cne 'SHA256SUMS.txt'){"$(Portable-Hash $Members[$key])  $key"}
    }
    return ($rows -join [char]10)+[char]10
}

