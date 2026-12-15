param([Parameter(Mandatory=$true)][string]$RunDirectory,[Parameter(Mandatory=$true)][string]$Cli,[switch]$EdgeSmoke)
$ErrorActionPreference='Stop';$PSNativeCommandUseErrorActionPreference=$false
$run=(Resolve-Path -LiteralPath $RunDirectory).Path
$utf=[Text.UTF8Encoding]::new($false,$true)
function Read-ScatterVector([string]$file){
    if((Get-Item -LiteralPath $file).Length -gt 12MB){throw 'Vector exceeds its size limit.'}
    $cfg=[Xml.XmlReaderSettings]::new();$cfg.DtdProcessing=[Xml.DtdProcessing]::Prohibit;$cfg.XmlResolver=$null
    $cfg.MaxCharactersInDocument=13MB;$reader=[Xml.XmlReader]::Create($file,$cfg)
    try{$doc=[Xml.XmlDocument]::new();$doc.XmlResolver=$null;$doc.Load($reader)}finally{$reader.Dispose()}
    $svg=$doc.DocumentElement
    if($svg.LocalName -cne 'svg' -or $svg.GetAttribute('viewBox') -cne '0 0 2400 1600' -or
        $svg.GetAttribute('width') -cne '2400' -or $svg.GetAttribute('height') -cne '1600'){throw 'Unexpected scatter SVG frame.'}
    $names=@('svg','title','desc','metadata','rect','text','g','circle')
    $attrs=@('xmlns','viewBox','width','height','role','aria-labelledby','id','font-family','fill','class','x','y','font-size',
        'text-anchor','font-weight','stroke','stroke-width','cx','cy','r','data-row','data-rows')
    foreach($e in $doc.SelectNodes('//*')){
        if($e.NamespaceURI -cne 'http://www.w3.org/2000/svg' -or $names -cnotcontains $e.LocalName){throw 'Only inert vector scatter elements may be present.'}
        foreach($a in $e.Attributes){
            if($attrs -cnotcontains $a.Name){throw "Unexpected attribute $($a.Name)."}
            if($a.Name -ceq 'xmlns' -and $a.Value -cne 'http://www.w3.org/2000/svg'){throw 'Unexpected namespace.'}
            if($a.Name -cne 'xmlns' -and $a.Value -match '(?i)(url\s*\(|data:|javascript:|https?:|file:)'){throw 'Unexpected resource reference.'}
        }
    }
    if($doc.SelectNodes('//processing-instruction()').Count -ne 0){throw 'No processing instruction allowed.'}
    $meta=$doc.SelectNodes('//*[@id="ruat-provenance"]')
    if($meta.Count -ne 1 -or $meta[0].LocalName -cne 'metadata'){throw 'Expected one SVG provenance node.'}
    $box=$doc.SelectNodes('//*[@class="axes-frame"]')
    if($box.Count -ne 1 -or $box[0].LocalName -cne 'rect'){throw 'Expected one actual chart rectangle.'}
    $markers=@($doc.SelectNodes('//*[@class="source-pair" or @class="coincidence" or @class="selected-pair"]')|ForEach-Object{
        $e=$_;$c=$e.FirstChild
        if($c.LocalName -cne 'circle' -or $e.ChildNodes.Count -ne 1){throw 'Expected one vector circle per mark.'}
        @{kind=$e.GetAttribute('class');row=$e.GetAttribute('data-row');rows=$e.GetAttribute('data-rows');
            x=$c.GetAttribute('cx');y=$c.GetAttribute('cy');r=$c.GetAttribute('r');fill=$c.GetAttribute('fill');stroke=$c.GetAttribute('stroke')}
    })
    $labels=@($doc.SelectNodes('//*[local-name()="text"]')|ForEach-Object {@{key=$_.GetAttribute('class');text=$_.InnerText}})
    return @{meta=($meta[0].InnerText|ConvertFrom-Json);marks=$markers;labels=$labels;
        plot=@('x','y','width','height'|ForEach-Object{$box[0].GetAttribute($_)})}
}
$figs=[ordered]@{}
foreach($name in @('mixed','constant','empty','extreme','limit')){
    $figs[$name]=Read-ScatterVector (Join-Path $run ($name+'.svg'))
}
[IO.File]::WriteAllText((Join-Path $run 'scatter-figures.json'),(ConvertTo-Json -InputObject $figs -Depth 22 -Compress),$utf)
& node (Join-Path $PSScriptRoot 'test-scatter-export.mjs') $run $Cli
if($LASTEXITCODE -ne 0){throw "Independent XY export comparison failed: $run"}
if($EdgeSmoke){
    $edge='C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'
    if(!(Test-Path -LiteralPath $edge -PathType Leaf)){throw 'No installed Edge for vector render verification.'}
    & (Join-Path $PSScriptRoot 'test-fiber-svg-edge.ps1') -RunDirectory $run -Edge $edge -Scatter
}

