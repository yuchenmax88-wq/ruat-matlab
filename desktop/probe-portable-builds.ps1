param(
    [Parameter(Mandatory=$true)][string] $BuildRoot,
    [switch] $PlainRust,
    [switch] $AnalyzeExisting
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'portable-common.ps1')
Add-Type -AssemblyName System.Reflection.Metadata

$root=Local-PortablePath (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$out=Local-PortablePath $BuildRoot
if(!$AnalyzeExisting -and (Test-Path -LiteralPath $out)){throw 'Repeat builds require a new output directory.'}
if(!(Test-Path -LiteralPath ([IO.Path]::GetDirectoryName($out)) -PathType Container)){throw 'Choose an existing build parent.'}
if($AnalyzeExisting){
    if(!(Test-Path -LiteralPath (Join-Path $out 'build-comparison.json') -PathType Leaf)){throw 'Expected evidence from a completed repeat build.'}
}else{[void][IO.Directory]::CreateDirectory($out)}
$csc=Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$prefixes=[ordered]@{checkout=$root; build=$out; profile=[Environment]::GetFolderPath('UserProfile')}
$oldEncoded=$env:CARGO_ENCODED_RUSTFLAGS
$oldFlags=$env:RUSTFLAGS
$rustVersion=(& rustc -Vv | Out-String).Trim()
if($LASTEXITCODE){throw 'The pinned local Rust compiler is unavailable.'}
$target=[regex]::Match($rustVersion,'(?m)^host:\s*(\S+)').Groups[1].Value
if($env:CARGO_BUILD_TARGET){$target=$env:CARGO_BUILD_TARGET}
$linkerFlag=switch -Regex ($target){
    '\Ax86_64-pc-windows-gnu\z' { '-Wl,--no-insert-timestamp'; break }
    '\Ax86_64-pc-windows-msvc\z' { '/Brepro'; break }
    default { if(!$PlainRust){throw "No repeat-build linker recipe for $target; use -PlainRust for an observation."} }
}

function Pe-Offset($Headers,[int] $Rva) {
    foreach($s in $Headers.SectionHeaders) {
        if($Rva -ge $s.VirtualAddress -and $Rva -lt $s.VirtualAddress+$s.SizeOfRawData) {
            return $s.PointerToRawData+$Rva-$s.VirtualAddress
        }
    }
    throw 'PE relative offset does not map to stored bytes.'
}

function Pe-Imports($Headers,[byte[]] $Bytes) {
    $rva=$Headers.PEHeader.ImportTableDirectory.RelativeVirtualAddress
    if($rva -eq 0){return}
    for($i=0;$i -lt 128;$i++){
        $at=Pe-Offset $Headers ($rva+$i*20)
        if($at+20 -gt $Bytes.Length){throw 'Truncated PE import descriptors.'}
        $nameRva=[BitConverter]::ToInt32($Bytes,$at+12)
        if($nameRva -eq 0){return}
        $start=Pe-Offset $Headers $nameRva
        $end=$start
        while($end -lt $Bytes.Length -and $end-$start -lt 256 -and $Bytes[$end] -ne 0){$end++}
        if($end -ge $Bytes.Length -or $end-$start -ge 256){throw 'Invalid PE import name.'}
        [Text.Encoding]::ASCII.GetString($Bytes,$start,$end-$start)
    }
    throw 'Too many PE import descriptors.'
}

function Pe-MetadataStreams($Headers,[byte[]] $Bytes) {
    $start=$Headers.MetadataStartOffset
    $length=$Headers.MetadataSize
    if($start -lt 0 -or $length -lt 20 -or $start+$length -gt $Bytes.Length){throw 'Invalid CLR metadata region.'}
    if([BitConverter]::ToUInt32($Bytes,$start) -ne 0x424A5342){throw 'Unexpected CLR metadata signature.'}
    $version=[BitConverter]::ToInt32($Bytes,$start+12)
    if($version -lt 0 -or $version -gt 128){throw 'Invalid CLR metadata version field.'}
    $cursor=$start+16+(($version+3) -band (-bnot 3))
    if($cursor+4 -gt $start+$length){throw 'Truncated CLR metadata header.'}
    $count=[BitConverter]::ToUInt16($Bytes,$cursor+2)
    $cursor+=4
    if($count -gt 32){throw 'Too many CLR metadata streams.'}
    for($i=0;$i -lt $count;$i++){
        if($cursor+9 -gt $start+$length){throw 'Truncated CLR metadata stream.'}
        $at=[BitConverter]::ToInt32($Bytes,$cursor)
        $n=[BitConverter]::ToInt32($Bytes,$cursor+4)
        $nameStart=$cursor+8
        $end=$nameStart
        while($end -lt $start+$length -and $end-$nameStart -lt 32 -and $Bytes[$end] -ne 0){$end++}
        if($end -ge $start+$length -or $end-$nameStart -ge 32 -or $at -lt 0 -or $n -lt 0 -or $at+$n -gt $length){
            throw 'Invalid CLR metadata stream limits.'
        }
        [pscustomobject]@{name=[Text.Encoding]::ASCII.GetString($Bytes,$nameStart,$end-$nameStart);start=$start+$at;size=$n}
        $cursor=$start+(($end+1-$start+3) -band (-bnot 3))
    }
}

function Inspect-Pe([string] $Path) {
    [byte[]]$bytes=Read-PortableFile $Path
    $stream=[IO.MemoryStream]::new($bytes,$false)
    $pe=[System.Reflection.PortableExecutable.PEReader]::new($stream)
    try{
        $h=$pe.PEHeaders
        $code=@()
        $debug=@()
        foreach($d in $pe.ReadDebugDirectory()){
            $debug+=[string]$d.Type
            if($d.Type -eq [System.Reflection.PortableExecutable.DebugDirectoryEntryType]::CodeView){
                $info=$pe.ReadCodeViewDebugDirectoryData($d)
                $code+=[pscustomobject]@{
                    guid=$info.Guid.ToString()
                    age=$info.Age
                    path_kind=if([IO.Path]::IsPathRooted($info.Path)){'absolute'}else{'relative'}
                    file_name=[IO.Path]::GetFileName($info.Path)
                }
            }
        }
        $mvid=$null
        $streams=@()
        $managedRefs=@()
        if($pe.HasMetadata){
            $metadata=[System.Reflection.Metadata.PEReaderExtensions]::GetMetadataReader($pe)
            $mvid=$metadata.GetGuid($metadata.GetModuleDefinition().Mvid).ToString()
            $streams=@(Pe-MetadataStreams $h $bytes)
            foreach($key in $metadata.AssemblyReferences){
                $ref=$metadata.GetAssemblyReference($key)
                $managedRefs+=$metadata.GetString($ref.Name)+' '+$ref.Version
            }
        }
        $text=@([Text.Encoding]::UTF8.GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes))
        if($bytes.Length -gt 1){$text+= [Text.Encoding]::Unicode.GetString($bytes,1,$bytes.Length-1)}
        $visible=@()
        foreach($p in $prefixes.GetEnumerator()){
            if([string]::IsNullOrEmpty($p.Value)){continue}
            foreach($encoding in $text){
                if($encoding.IndexOf($p.Value,[StringComparison]::OrdinalIgnoreCase) -ge 0 -or
                    $encoding.IndexOf($p.Value.Replace('\','/'),[StringComparison]::OrdinalIgnoreCase) -ge 0){
                    $visible+=$p.Key
                    break
                }
            }
        }
        return [pscustomobject]@{
            name=[IO.Path]::GetFileName($Path)
            bytes=$bytes.Length
            sha256=Portable-Hash $bytes
            coff_stamp=('0x{0:X8}' -f $h.CoffHeader.TimeDateStamp)
            coff_stamp_offset=$h.CoffHeaderStartOffset+4
            metadata_streams=$streams
            managed_references=$managedRefs
            debug_entries=$debug
            codeview=$code
            mvid=$mvid
            import_dlls=@(Pe-Imports $h $bytes)
            scanned_local_path_labels=$visible
            regions=@($h.SectionHeaders|ForEach-Object{
                [pscustomobject]@{name=$_.Name;start=$_.PointerToRawData;size=$_.SizeOfRawData}
            })
        }
    }finally{$pe.Dispose();$stream.Dispose()}
}

function Compare-Pe([string] $A,[string] $B) {
    $left=Inspect-Pe $A
    $right=Inspect-Pe $B
    $changed=@{}
    if($left.sha256 -cne $right.sha256){
        [byte[]]$a=Read-PortableFile $A
        [byte[]]$b=Read-PortableFile $B
        for($i=0;$i -lt [Math]::Min($a.Length,$b.Length);$i++){
            if($a[$i] -eq $b[$i]){continue}
            $label='headers-or-overlay'
            foreach($part in $left.regions){
                if($i -ge $part.start -and $i -lt $part.start+$part.size){$label=$part.name;break}
            }
            if($i -ge $left.coff_stamp_offset -and $i -lt $left.coff_stamp_offset+4){$label='PE COFF timestamp'}
            foreach($m in $left.metadata_streams){
                if($i -ge $m.start -and $i -lt $m.start+$m.size){$label='CLR '+$m.name;break}
            }
            $changed[$label]=1+[int]$changed[$label]
        }
    }
    return [pscustomobject]@{bitwise_equal=($left.sha256 -ceq $right.sha256);changed_bytes_in_aligned_regions=$changed;first=$left;second=$right}
}

try{
    if($AnalyzeExisting){
        $prior=Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $out 'build-comparison.json')|ConvertFrom-Json
        $a=Join-Path $out 'first'; $b=Join-Path $out 'second'
        $prior.comparisons=@(
            Compare-Pe (Join-Path $a 'ruat.exe') (Join-Path $b 'ruat.exe')
            Compare-Pe (Join-Path $a 'RUAT.Workbench.exe') (Join-Path $b 'RUAT.Workbench.exe')
        )
        $prior|ConvertTo-Json -Depth 10
        return
    }
    if(!$PlainRust){
        if($oldEncoded -or $oldFlags){throw 'Repeat-build probe requires no pre-existing Rust flag overrides.'}
        # Both builds share these exact flags. The two target folders remain
        # distinct; comparison does not assume that the flags are sufficient.
        $env:CARGO_ENCODED_RUSTFLAGS=@('--remap-path-prefix',"$root=/ruat",'-C',"link-arg=$linkerFlag") -join [char]31
    }
    $a=Join-Path $out 'first'
    $b=Join-Path $out 'second'
    & (Join-Path $PSScriptRoot 'build.ps1') -OutputDirectory $a -TargetDirectory (Join-Path $out 'cargo-a')
    & (Join-Path $PSScriptRoot 'build.ps1') -OutputDirectory $b -TargetDirectory (Join-Path $out 'cargo-b')
    $data=[ordered]@{
        schema=1
        rust_target=$target
        rust_flags=if($PlainRust){'existing local environment'}else{"source path remap to /ruat and linker $linkerFlag"}
        csc_file_version=(Get-Item -LiteralPath $csc).VersionInfo.FileVersion
        rustc=$rustVersion
        cargo=(& cargo -V | Out-String).Trim()
        comparisons=@(
            Compare-Pe (Join-Path $a 'ruat.exe') (Join-Path $b 'ruat.exe')
            Compare-Pe (Join-Path $a 'RUAT.Workbench.exe') (Join-Path $b 'RUAT.Workbench.exe')
        )
    }
    [IO.File]::WriteAllText((Join-Path $out 'build-comparison.json'),($data|ConvertTo-Json -Depth 10)+[char]10,$PortableUtf8)
    $data | ConvertTo-Json -Depth 10
}finally{
    $env:CARGO_ENCODED_RUSTFLAGS=$oldEncoded
    $env:RUSTFLAGS=$oldFlags
}

