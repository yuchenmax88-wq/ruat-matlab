param([Parameter(Mandatory=$true)][string]$RunDirectory,[Parameter(Mandatory=$true)][string]$Cli,
    [Parameter(Mandatory=$true)][string]$Numeric,[Parameter(Mandatory=$true)][string]$Empty,
    [Parameter(Mandatory=$true)][string]$Dense,[switch]$EdgeSmoke)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$run=(Resolve-Path -LiteralPath $RunDirectory).Path
$utf=[Text.UTF8Encoding]::new($false,$true)
function Read-Overlay([string]$file){
    if((Get-Item -LiteralPath $file).Length -gt 12MB){throw 'SVG exceeds vector budget.'}
    $cfg=[Xml.XmlReaderSettings]::new();$cfg.DtdProcessing=[Xml.DtdProcessing]::Prohibit;$cfg.XmlResolver=$null
    $cfg.MaxCharactersInDocument=13MB;$reader=[Xml.XmlReader]::Create($file,$cfg)
    try{$doc=[Xml.XmlDocument]::new();$doc.XmlResolver=$null;$doc.Load($reader)}finally{$reader.Dispose()}
    $svg=$doc.DocumentElement
    if($svg.LocalName -cne 'svg' -or $svg.GetAttribute('viewBox') -cne '0 0 2400 1600'){throw 'Invalid SVG root/size.'}
    $elements=@('svg','title','desc','metadata','rect','text','g','circle','line','polygon')
    $attrs=@('xmlns','viewBox','width','height','role','aria-labelledby','id','font-family','fill','class','x','y','font-size',
        'text-anchor','font-weight','stroke','stroke-width','stroke-dasharray','x1','y1','x2','y2','cx','cy','r','points',
        'data-bucket','data-kind','data-missing','data-index','data-channel','data-source-column','data-markers','data-marker')
    foreach($el in $doc.SelectNodes('//*')){
        if($el.NamespaceURI -cne 'http://www.w3.org/2000/svg' -or $elements -cnotcontains $el.LocalName){throw 'Unexpected active or foreign SVG element.'}
        foreach($a in $el.Attributes){
            if($attrs -cnotcontains $a.Name){throw ('Unexpected SVG attribute: '+$a.Name)}
            if($a.Name -ceq 'xmlns' -and $a.Value -cne 'http://www.w3.org/2000/svg'){throw 'Unexpected SVG namespace.'}
            if($a.Name -cne 'xmlns' -and $a.Value -match '(?i)(url\s*\(|data:|javascript:|https?:|file:)'){throw 'Unexpected SVG resource reference.'}
        }
    }
    if($doc.SelectNodes('//processing-instruction()').Count -ne 0){throw 'Unexpected SVG processing instruction.'}
    $node=$doc.SelectNodes('//*[@id="ruat-provenance"]')
    if($node.Count -ne 1 -or $node[0].LocalName -cne 'metadata'){throw 'No unique overlay provenance.'}
    $labels=@($doc.SelectNodes('//*[local-name()="text"]')|ForEach-Object {@{key=$_.GetAttribute('class');text=$_.InnerText}})
    $channels=@($doc.SelectNodes('//*[@class="overlay-channel"]')|ForEach-Object {
        $g=$_;$id=$g.GetAttribute('data-channel')
        if(@('0','1','2','3') -cnotcontains $id){throw 'Invalid channel identity.'}
        $layer=$doc.SelectNodes('//*[@class="overlay-segments" and @data-channel="'+$id+'"]')
        if($layer.Count -ne 1){throw 'No matching vector stroke layer.'}
        $lines=@((@($g.SelectNodes('*[@class="channel-ink"]'))+@($layer[0].SelectNodes('*[@class="observed-segment"]')))|ForEach-Object{
            $e=$_;@{kind=$e.GetAttribute('class');color=$e.GetAttribute('stroke');dash=$e.GetAttribute('stroke-dasharray');
                xy=@('x1','y1','x2','y2'|ForEach-Object {$e.GetAttribute($_)})}
        })
        $marks=@($g.SelectNodes('*[@class="source-marker" or @class="missing-bin"]')|ForEach-Object{
            $e=$_;$shape=$e.FirstChild;@{type=$e.GetAttribute('class');index=$e.GetAttribute('data-index');
                bucket=$e.GetAttribute('data-bucket');kind=$e.GetAttribute('data-kind');n=$e.GetAttribute('data-missing');
                shape=$shape.LocalName;geometry=@('x','y','width','height','cx','cy','points'|ForEach-Object {$shape.GetAttribute($_)})}
        })
        @{id=$g.GetAttribute('data-channel');column=$g.GetAttribute('data-source-column');lines=$lines;marks=$marks}
    })
    $rings=@($doc.SelectNodes('//*[@class="coincident-markers" or @class="selected-sample"]')|ForEach-Object{
        @{ids=$_.GetAttribute('data-markers');selected=$_.GetAttribute('data-marker');
            xy=@($_.FirstChild.GetAttribute('cx'),$_.FirstChild.GetAttribute('cy'))}
    })
    return @{meta=($node[0].InnerText|ConvertFrom-Json);labels=$labels;channels=$channels;rings=$rings}
}
function Reference([string]$file,[string]$from,[string]$to,[int]$count){
    $ref=& $Cli data $file $from $to $count
    if($LASTEXITCODE -ne 0 -or !$ref){throw 'Canonical CLI data reference failed.'}
    return ($ref -join [char]10)
}
$references=@((Reference $Numeric '0' '4' 4),(Reference $Empty '2026-12-15T08:00:00+08:00' '2026-12-15T00:00:00.5Z' 4),(Reference $Dense '0' '256' 256))
[IO.File]::WriteAllText((Join-Path $run 'overlay-cli.json'),('['+($references -join ',')+']'),$utf)
$figures=[ordered]@{}
foreach($case in @('numeric','empty','boundary')){$figures[$case]=Read-Overlay (Join-Path $run ('overlay-'+$case+'.svg'))}
[IO.File]::WriteAllText((Join-Path $run 'overlay-svg.json'),(ConvertTo-Json -InputObject $figures -Depth 18 -Compress),$utf)
& node (Join-Path $PSScriptRoot 'test-overlay-export.mjs') $run
if($LASTEXITCODE -ne 0){throw ('Independent overlay figures differ: '+$run)}
if($EdgeSmoke){
    $edge='C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
    if(!(Test-Path -LiteralPath $edge -PathType Leaf)){throw 'Installed Edge unavailable.'}
    & (Join-Path $PSScriptRoot 'test-fiber-svg-edge.ps1') -RunDirectory $run -Edge $edge -Overlay
}
