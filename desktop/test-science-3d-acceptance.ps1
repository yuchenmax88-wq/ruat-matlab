#requires -Version 7.2
# 06-B bounded functional acceptance; this does not measure performance or v0.6 completion.
# Place alongside original desktop suite scripts in a staged build tree.
# Usage: pwsh -NoProfile -File ./desktop/test-science-3d-acceptance.ps1 -SelfTest
# Run:   pwsh -NoProfile -File ./desktop/test-science-3d-acceptance.ps1 -AppDirectory <one build> -RunDirectory <new child of Temp>
[CmdletBinding(DefaultParameterSetName='Run')]
param(
[Parameter(Mandatory,ParameterSetName='Run')][string]$AppDirectory,
[Parameter(Mandatory,ParameterSetName='Run')][string]$RunDirectory,
[Parameter(Mandatory,ParameterSetName='Self')][switch]$SelfTest
)
$ErrorActionPreference='Stop'
$cfg=[ordered]@{
'fiber-surface'=@{native='fiber-surface-evidence.txt';ids=@('surface','curve','scatter3d','wireframe')
oracle='PASS native 3D source cell readouts: suspect, explicit estimate, and missing agree exactly with the public CLI.'
needs=@('test-fiber-surface.ps1','..\tests\v06_legacy_native_wide.csv','..\projects\minimal.graph')}
'fiber-contour'=@{native='native-contour.txt';ids=@('contour3d')
oracle='Independent native/CLI contour: 8 cases, 15343 segments validated against source cells, geometry, masks and path connectivity.'
needs=@('test-fiber-contour.ps1','test-fiber-contour.mjs','..\projects\minimal.graph')}
}
$pin=@{
'test-fiber-surface.ps1'='61B34EC3B000CB2EF8DFBBF8E35877F9F8B8CF6BF26E964887DC3E856D35BD46'
'test-fiber-contour.ps1'='15A25B695A7CA52846289E1D1EB9D5863F7027FA5693B97658624AE84AAC29BE'
'test-fiber-contour.mjs'='F8B721632C86783DAD85C3CACF37A7B01025EB688F576A9868660787EC217514'
'..\tests\v06_legacy_native_wide.csv'='DD42A549E6B1FE2CB9635C87A45DDB1AB95F1F77106F6B5CB75D6C65F69BDF2C'
'..\projects\minimal.graph'='952E6122F111A7DF8F625EA818D7DEF886F586F267E6D7755E058893E5EB549D'
}
$scope=@{
surface='B-C triangles, actual physical axes, real paints and picks, 8192 accepted / 8704 safe 2D fallback'
curve='Selected sensor vs physical time only; original adjacent values; no categorical or parametric 3D curve'
scatter3d='Frozen legacy-grid observations only; mark non-observed status without inventing a reading'
wireframe='Unique orthogonal edges of all-observed quads only; no fictitious diagonals or bridges'
contour3d='A-D single-level frozen 2D segments projected at Z=level; independently rotatable/pickable; no surface overlay or 3D export'
}
function Must($ok,[string]$why){if(!$ok){throw $why}}
function Need($ok,[string]$why){if(!$ok){throw "pending: $why"}}
function State([string]$why){if($why.StartsWith('pending: ')){'pending'}else{'failed'}}
function Sha($p){(Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash}

# Analytic oracle on raw synthetic rows, before the UI or CLI has interpreted any observation.
function GridOracle([string[]]$rows){
Must ($rows.Count -eq 59) 'Expected physical rows 10 through 68'
$valid=[bool[,]]::new(59,4)
$seen=0;$hot=0;$blank=0
for($r=0;$r -lt 59;$r++){
$a=$rows[$r].Split(',')
Must ($a.Count -eq 5 -and [double]::Parse($a[0],[cultureinfo]::InvariantCulture) -eq (45-0.5*$r)) 'Different raw distances'
for($c=0;$c -lt 4;$c++){
if($a[$c+1] -ceq ''){$blank++;continue}
Must ($a[$c+1] -cmatch '^(?:[0-9]+|1e-35)$') 'Not the pinned synthetic numeric fixture'
$x=[double]::Parse($a[$c+1],[cultureinfo]::InvariantCulture)
if($x -lt 0 -or $x -gt 100){$hot++;continue}
$valid[$r,$c]=$true;$seen++
}
}
$vertices=[Collections.Generic.HashSet[int]]::new()
$links=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal);$quads=0
for($r=0;$r -lt 58;$r++){for($c=0;$c -lt 3;$c++){
if($valid[$r,$c] -and $valid[$r,($c+1)] -and $valid[($r+1),$c] -and $valid[($r+1),($c+1)]){
$a=$r*4+$c;$b=$a+1;$e=$a+4;$d=$a+5
foreach($pair in @("$a,$b","$a,$e","$b,$d","$e,$d")){[void]$links.Add($pair)}
foreach($z in @($a,$b,$e,$d)){[void]$vertices.Add($z)}
$quads++
}
}}
$onRow=@();for($c=0;$c -lt 3;$c++){
if($valid[10,$c] -and $valid[10,($c+1)]){$onRow+=,@(($c+2),($c+3))}
}
Must ($seen -eq 229 -and $hot -eq 1 -and $blank -eq 6 -and $quads -eq 158 -and $links.Count -eq 381 -and $onRow.Count -eq 1) 'Synthetic topology or raw classifications changed'
@{observed=$seen;suspect=$hot;estimated=1;missing=($blank-1);completeQuads=$quads;edges=$links.Count;pairs=$onRow;edgeVertices=@($vertices|Sort-Object);raw=$rows;expectedEdges=$links}
}
function ReadRecord($path,$suite,$log){
Need (Test-Path -LiteralPath $path -PathType Leaf) 'missing dedicated native evidence file'
Plain $path
Must ((Get-Item -LiteralPath $path).Length -le 16MB) 'native record too large'
$lines=[IO.File]::ReadAllLines($path,[Text.UTF8Encoding]::new($false,$true))
$rx='^PASS native '+$suite.Replace('-',' ')+' assertions: ([1-9][0-9]*)$'
Need ($lines.Length -ge 2) 'missing native JSON'
Must ($lines[0] -cmatch $rx) 'unexpected native PASS or assertion count'
$total=[int]$Matches[1]
Must (@($log -ceq $lines[0]).Count -eq 1) 'printed native line differs from evidence'
Need (@($log -ceq $cfg[$suite].oracle).Count -gt 0) 'missing independent original CLI verification'
Must (@($log -ceq $cfg[$suite].oracle).Count -eq 1) 'duplicated CLI verification'
if($suite -ceq 'fiber-contour'){
# Identical record count and original keys as 06-A; extension must use second-line JSON.
Must ($lines.Length -eq 2) 'would break strict 06-A contour evidence parser'
$d=ConvertFrom-Json -AsHashtable -Depth 32 -InputObject $lines[1]
Must ($d -is [Collections.IDictionary]) 'Contour requires the original JSON object'
return @{header=$lines[0];total=$total;contour=$d;format06A='two lines, original CLI oracle intact'}
}
Must ($lines.Length -in 2,3) 'unknown surface evidence extension'
$picks=ConvertFrom-Json -AsHashtable -Depth 16 -NoEnumerate -InputObject $lines[1]
$more=$null
if($lines.Length -eq 3){
$more=ConvertFrom-Json -AsHashtable -Depth 16 -InputObject $lines[2]
Must ($more -is [Collections.IDictionary]) 'Surface extension must be a JSON object'
}
@{header=$lines[0];total=$total;picks=$picks;extra=$more}
}
function ValidatePicks($p){
Must ($p -is [array] -and $p.Count -eq 3) 'wrong count for three independent origin examples'
$a=@($p|Sort-Object row)
Must ($a[0].row -eq 20 -and $a[0].column -eq 3 -and $a[0].distance_m -eq 40 -and $a[0].time_s -eq 1797264000 -and
$a[0].origin -ceq 'linear' -and $null -eq $a[0].original -and $a[0].projected -eq 32 -and
$a[0].left_s -eq 1797263998 -and $a[0].right_s -eq 1797264003) 'lost exact linear estimate, time or anchors'
Must ($a[1].row -eq 30 -and $a[1].column -eq 4 -and $a[1].distance_m -eq 35 -and $a[1].time_s -eq 1797264003 -and
$a[1].origin -ceq 'suspect' -and $a[1].original -eq 400 -and $a[1].projected -eq 400) 'lost exact raw suspect measurement'
Must ($a[2].row -eq 40 -and $a[2].column -eq 2 -and $a[2].distance_m -eq 30 -and $a[2].time_s -eq 1797263998 -and
$a[2].origin -ceq 'missing' -and $null -eq $a[2].original -and $null -eq $a[2].projected) 'missing sample gained a fabricated reading'
foreach($r in $a){Must ($r.unit -ceq 'degC' -and $r.Contains('original') -and $r.Contains('projected')) 'origin or unit no longer explicitly recorded'}
}
function PickExact($picked,$grid,$wantedRow,$wantedColumn,$kind){
Must ($picked -is [Collections.IDictionary] -and $picked.Contains('row') -and $picked.Contains('column') -and
$picked.Contains('original') -and $picked.Contains('projected') -and $picked.Contains('left_s') -and $picked.Contains('right_s')) 'missing explicit pick provenance'
$row=$picked.row;$col=$picked.column
Must (($row -is [int] -or $row -is [long]) -and ($col -is [int] -or $col -is [long]) -and
$row -ge 10 -and $row -le 68 -and $col -ge 2 -and $col -le 5) 'invalid physical pick coordinates'
if($null -ne $wantedRow){Must ($row -eq $wantedRow -and $col -eq $wantedColumn) 'pick did not identify the known fixture cell'}
else{Must ((($row-10)*4+$col-2) -in $grid.edgeVertices) 'wireframe pick is not any edge endpoint'}
$raw=$grid.raw[($row-10)].Split(',');$vText=$raw[$col-1]
Must ($vText -cne '') 'pick invented a raw measurement'
$val=[double]::Parse($vText,[cultureinfo]::InvariantCulture)
$distance=[double]::Parse($raw[0],[cultureinfo]::InvariantCulture)
$t=@(1797263998,1797264000,1797264003,1797264005)[$col-2]
Must ($picked.origin -ceq $kind -and $picked.unit -ceq 'degC' -and $picked.time_s -eq $t -and
$picked.distance_m -eq $distance -and $null -ne $picked.original -and $null -ne $picked.projected -and
[BitConverter]::DoubleToInt64Bits([double]$picked.original) -eq [BitConverter]::DoubleToInt64Bits($val) -and
[BitConverter]::DoubleToInt64Bits([double]$picked.projected) -eq [BitConverter]::DoubleToInt64Bits($val) -and
$null -eq $picked.left_s -and $null -eq $picked.right_s) 'selected point changed the physical source reading or provenance'
}
function VerifyEdges($p,$grid){
    Must ($p -is [array] -and $p.Count -eq $grid.edges) 'wireframe needs the full edge provenance'
    $seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach($edge in $p){
        Must ($edge -is [array] -and $edge.Count -eq 4) 'edge needs two physical row/column pairs'
        foreach($i in 0..3){Must ($edge[$i] -is [long] -or $edge[$i] -is [int]) 'noninteger physical coordinate'}
        Must ($edge[0] -ge 10 -and $edge[0] -le 68 -and $edge[2] -ge 10 -and $edge[2] -le 68 -and
            $edge[1] -ge 2 -and $edge[1] -le 5 -and $edge[3] -ge 2 -and $edge[3] -le 5) 'edge escapes physical grid'
        $x=($edge[0]-10)*4+$edge[1]-2;$y=($edge[2]-10)*4+$edge[3]-2
        $key="$([math]::Min($x,$y)),$([math]::Max($x,$y))"
        Must ($grid.expectedEdges.Contains($key) -and $seen.Add($key)) "invalid, bridged or duplicate edge $key"
    }
}
function NatCount($n,$min,$total){
Must (($n -is [int] -or $n -is [long]) -and $n -ge $min -and $n -le $total) 'invalid or insufficient dedicated assertions'
}
function ValidateClass($id,$r,$g){
if($id -ceq 'contour3d'){
$x=$r.contour
Need ($x.Contains('contour3d')) 'no dedicated 3D contour result; historical 2D parity alone is insufficient'
$v=$x.contour3d
NatCount $v.assertions 26 $r.total
$wanted='ad-saddle,bounded-grid,camera-and-zoom,frozen-and-provenance,masked-and-empty,physical-single-level'
Must ($v.status -ceq 'pass' -and $v.groups -is [array] -and $v.groups.Count -eq 6 -and
(($v.groups|Sort-Object) -join ',') -ceq $wanted -and $v.cases.Count -eq 5) 'wrong dedicated groups or fixture cases'
$expected=@{plane=4;checker=2;mask=4;plateau=0;limit=15330}
foreach($name in $expected.Keys){
Must ($v.cases.Contains($name) -and $v.cases[$name] -eq $expected[$name] -and
$x[$name].segments -is [array] -and $v.cases[$name] -eq $x[$name].segments.Count) "3D segment count diverges from CLI-verified 2D: $name"
}
Must ($x.mask.masked -eq 4 -and $x.plateau.plateau_triangles -eq 2 -and $x.limit.nx*$x.limit.ny -eq 8192) 'old source grid/plateau/mask bounds changed'
return "$($v.assertions) dedicated 3D assertions with 5 CLI-verified contour fixtures; 06-A format intact"
}
ValidatePicks $r.picks
$key=if($id -ceq 'scatter3d'){'scatter'}else{$id}
Need ($null -ne $r.extra -and $r.extra.Contains($key)) "no dedicated $key result"
$v=$r.extra[$key]
$floor=@{surface=33;curve=8;scatter3d=7;wireframe=11}
NatCount $v.checks $floor[$id] $r.total
$sum=0
foreach($part in 'surface','curve','scatter','wireframe'){
    $n=$r.extra[$part].checks
    if(($n -is [int] -or $n -is [long]) -and $n -gt 0){$sum+=[long]$n}
}
Must ($sum -le $r.total) 'suite total below sum of independent mode assertions'
switch($id){
surface {
Must ($v.vertices -eq 236 -and $v.faces -eq 2*$g.completeQuads -and $v.diagonal -ceq 'BC' -and
$v.limitCells -eq 8192 -and $v.limitFaces -eq (2*15*511) -and $v.overCells -eq 8704) 'wrong original surface geometry or capacity/refusal evidence'
}
curve {
Must ($v.selectedRow -eq 20 -and $v.segments -eq $g.pairs.Count -and $v.pairs -is [array] -and $v.pairs.Count -eq $g.pairs.Count -and
$v.pairs[0] -is [array] -and $v.pairs[0].Count -eq 2 -and ($v.pairs[0]-join ',') -ceq ($g.pairs[0]-join ',')) 'wrong raw adjacent source columns or selected row'
PickExact $v.picked $g 20 5 observed
}
scatter3d {
PickExact $v.picked $g 30 4 suspect
foreach($k in 'observed','suspect','estimated','missing'){
Must ($v.Contains($k) -and $v[$k] -eq $g[$k]) "wrong raw-grid total: $k"
}
}
wireframe {
PickExact $v.picked $g $null $null observed
VerifyEdges $v.pairs $g
Must ($v.diagonal -ceq 'none' -and $v.edges -eq $g.edges -and $v.completeQuads -eq $g.completeQuads) 'wrong deduplication, quad mask or diagonal policy'
}
}
"$($v.checks) dedicated native assertions and raw-grid/CLI cross-check"
}
function LocalPath([string]$path){
Must ($path -match '^[a-z]:[\\/]' -and $path.Substring(2) -notmatch '[:*?"<>|]' -and
$path -notmatch '(^|[\\/])\.{1,2}([\\/]|$)|[. ]([\\/]|$)') 'Use absolute local Windows paths without traversal'
[IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($path))
}
function Plain($path){
$item=Get-Item -LiteralPath $path -Force
Must (!(($item.Attributes -band [IO.FileAttributes]::ReparsePoint))) "Unexpected link: $path"
}
function Reject([scriptblock]$case,$expected){
try{& $case|Out-Null}catch{Must ((State $_.Exception.Message) -ceq $expected) 'unexpected failure class';return}
throw 'false green in self test'
}
if($PSCmdlet.ParameterSetName -eq 'Self'){
Must $SelfTest.IsPresent 'Use -SelfTest'
$rows=@(0..58|ForEach-Object { (45-.5*$_).ToString([cultureinfo]::InvariantCulture)+',21,22,23,24' })
$rows[10]='40,30,,35,37';$rows[20]='35,40,,400,47';$rows[30]='30,,,,'
$g=GridOracle $rows
$r=@{total=100;picks=@(
@{row=20;column=3;distance_m=40;time_s=1797264000;origin='linear';unit='degC';original=$null;projected=32;left_s=1797263998;right_s=1797264003},
@{row=30;column=4;distance_m=35;time_s=1797264003;origin='suspect';unit='degC';original=400;projected=400},
@{row=40;column=2;distance_m=30;time_s=1797263998;origin='missing';unit='degC';original=$null;projected=$null})
extra=@{surface=@{checks=33;vertices=236;faces=316;diagonal='BC';limitCells=8192;limitFaces=15330;overCells=8704}
curve=@{checks=8;selectedRow=20;segments=1;pairs=@(,@(4,5))}
scatter=@{checks=7;observed=229;suspect=1;estimated=1;missing=5}
wireframe=@{checks=11;edges=381;completeQuads=158;diagonal='none'}}
contour=@{plane=@{segments=@(1..4)};checker=@{segments=@(1,2)};mask=@{segments=@(1..4);masked=4}
plateau=@{segments=@();plateau_triangles=2};limit=@{segments=@(1..15330);nx=512;ny=16}}
}
$r.extra.curve.picked=@{row=20;column=5;distance_m=40;time_s=1797264005;origin='observed';unit='degC';original=37;projected=37;left_s=$null;right_s=$null}
$r.extra.scatter.picked=@{row=30;column=4;distance_m=35;time_s=1797264003;origin='suspect';unit='degC';original=400;projected=400;left_s=$null;right_s=$null}
$r.extra.wireframe.picked=@{row=10;column=2;distance_m=45;time_s=1797263998;origin='observed';unit='degC';original=21;projected=21;left_s=$null;right_s=$null}
$r.extra.wireframe.pairs=@($g.expectedEdges|ForEach-Object {
    $a,$b=$_.Split(',')|ForEach-Object {[int]$_}
    # Deliberately reversed physical vertex order; edges are undirected.
    ,@((10+[int][math]::Floor($b/4)),(2+$b%4),(10+[int][math]::Floor($a/4)),(2+$a%4))
})
Reject {ValidateClass contour3d $r $g} pending
$r.contour.contour3d=@{status='pass';assertions=26;groups=@('physical-single-level','camera-and-zoom','frozen-and-provenance','ad-saddle','masked-and-empty','bounded-grid')
cases=@{plane=4;checker=2;mask=4;plateau=0;limit=15330}}
foreach($id in $scope.Keys){ValidateClass $id $r $g|Out-Null}
foreach($id in 'surface','curve','scatter3d','wireframe'){
    $k=if($id -ceq 'scatter3d'){'scatter'}else{$id}
    $r.extra[$k].checks--
    Reject {ValidateClass $id $r $g} failed
    $r.extra[$k].checks++
}
$r.contour.contour3d.assertions--;Reject {ValidateClass contour3d $r $g} failed;$r.contour.contour3d.assertions++
$r.total=58;Reject {ValidateClass surface $r $g} failed;$r.total=100
$firstEdge=$r.extra.wireframe.pairs[0];$r.extra.wireframe.pairs[0]=$r.extra.wireframe.pairs[1]
Reject {ValidateClass wireframe $r $g} failed
$r.extra.wireframe.pairs[0]=$firstEdge
$r.extra.wireframe.edges=382;Reject {ValidateClass wireframe $r $g} failed
$r.extra.curve.pairs[0][0]=3;Reject {ValidateClass curve $r $g} failed
$r.contour.contour3d.cases.mask=5;Reject {ValidateClass contour3d $r $g} failed
$r.picks[2].projected=0;Reject {ValidateClass scatter3d $r $g} failed
$r.picks[2].projected=$null;$r.extra=$null;Reject {ValidateClass surface $r $g} pending
Reject {LocalPath 'C:\temp\..\else'} failed
'SELFTEST ONLY: five bounded rows, synthetic geometry and mutation rejects; no native or CLI runs.'
return
}
$base=LocalPath ([IO.Path]::GetTempPath())
$dest=LocalPath $RunDirectory;$bin=LocalPath $AppDirectory
Must ($dest.StartsWith($base+'\',[StringComparison]::OrdinalIgnoreCase) -and !(Test-Path -LiteralPath $dest)) 'Use a fresh designated child of Temp'
$p=[IO.Path]::GetDirectoryName($dest)
while($p -ine $base){Plain $p;$p=[IO.Path]::GetDirectoryName($p)}
Plain $base;Plain $bin
$binaries=[ordered]@{}
foreach($n in 'RUAT.Workbench.exe','ruat.exe'){$f=Join-Path $bin $n;Plain $f;$binaries[$n]=Sha $f}
function CheckBinaries(){
foreach($n in $binaries.Keys){Must ((Sha (Join-Path $bin $n)) -ceq $binaries[$n]) "changed build: $n"}
}
function RunGroup($suite,$conf){
$root=Join-Path $dest $suite
[void](New-Item -ItemType Directory -Path $root);Plain $root
$proof=[ordered]@{suite=$suite;required=$conf.needs;sha256=[ordered]@{};folder=$root;log='verification.log'}
$lines=[Collections.Generic.List[string]]::new();$rows=@();$tmp=$env:TMP;$temp=$env:TEMP
try{
CheckBinaries
foreach($n in $conf.needs){
$f=Join-Path $PSScriptRoot $n
Need (Test-Path -LiteralPath $f -PathType Leaf) "missing prerequisite: $n"
Plain $f;$proof.sha256[$n]=Sha $f
Must ($proof.sha256[$n] -ceq $pin[$n]) "input differs from approved synthetic suite revision: $n"
}
$g=$null
if($suite -ceq 'fiber-surface'){
$grid=[IO.File]::ReadAllLines((Join-Path $PSScriptRoot '..\tests\v06_legacy_native_wide.csv'),[Text.UTF8Encoding]::new($false,$true))
$g=GridOracle $grid[9..67];$proof.gridOracle=@{observed=$g.observed;suspect=$g.suspect;estimated=$g.estimated;missing=$g.missing;completeQuads=$g.completeQuads;edges=$g.edges;pairs=$g.pairs}
}else{Need ($null -ne (Get-Command node -CommandType Application -ErrorAction SilentlyContinue)) 'offline Node.js verifier missing'}
$env:TMP=$root;$env:TEMP=$root
Must ((LocalPath ([IO.Path]::GetTempPath())) -ieq $root) 'suite Temp did not isolate'
& (Join-Path $PSScriptRoot "test-$suite.ps1") -AppDirectory $bin | ForEach-Object {$lines.Add([string]$_)}
Must $? 'original suite returned failure'
CheckBinaries
foreach($n in $conf.needs){Must ((Sha (Join-Path $PSScriptRoot $n)) -ceq $proof.sha256[$n]) "changed test/fixture: $n"}
$results=@(Get-ChildItem -LiteralPath $root -Directory|Where-Object Name -CMatch "^ruat-native-$suite-[0-9a-f]{10}$")
Need ($results.Count -eq 1) 'no unique fresh source of native evidence'
$result=$results[0].FullName;Plain $result
$file=Join-Path $result $conf.native
$r=ReadRecord $file $suite $lines.ToArray()
$proof.native=$file;$proof.nativeSha256=Sha $file;$proof.header=$r.header;$proof.oracle=$conf.oracle
if($r.format06A){$proof.format06A=$r.format06A}
if($suite -ceq 'fiber-surface'){
$png=Join-Path $result 'synthetic-test-paint.png'
Need (Test-Path -LiteralPath $png -PathType Leaf) 'no original native surface paint proof'
Plain $png;Must ((Get-Item -LiteralPath $png).Length -gt 100) 'invalid paint artifact'
$proof.surfacePaintSha256=Sha $png
}
foreach($id in $conf.ids){
$status='passed'
try{$why=ValidateClass $id $r $g}catch{$why=$_.Exception.Message;$status=State $why}
$rows+=@{id=$id;suite=$suite;scope=$scope[$id];status=$status;reason=$why}
}
}catch{
$why=$_.Exception.Message;$lines.Add($why);$rows=@()
foreach($id in $conf.ids){$rows+=@{id=$id;suite=$suite;scope=$scope[$id];status=(State $why);reason=$why}}
}finally{
$env:TMP=$tmp;$env:TEMP=$temp
$trace=Join-Path $root 'verification.log'
[IO.File]::WriteAllLines($trace,$lines);$proof.logSha256=Sha $trace
}
@{proof=$proof;rows=$rows}
}
[void](New-Item -ItemType Directory -Path $dest);Plain $dest
$result=[ordered]@{
schema='ruat-06b/1';scope='Bounded offline legacy-grid 3D only; not full v0.6, generalized 3D, or export parity'
appDirectory=$bin;runDirectory=$dest;appSha256=$binaries;runnerSha256=(Sha $PSCommandPath)
startedUtc=[datetime]::UtcNow.ToString('o');suites=@();rows=@()
performance=@{status='not_run';note='Functional limit cases only. Rotation/zoom responsiveness, memory and million-scale goals are not measured.'}
}
foreach($suite in $cfg.Keys){
$one=RunGroup $suite $cfg[$suite];$result.rows+=$one.rows;$result.suites+=$one.proof
}
try{CheckBinaries}catch{foreach($row in $result.rows){$row.status='failed';$row.reason=$_.Exception.Message}}
Must ($result.rows.Count -eq 5 -and @($result.rows.id|Sort-Object -Unique).Count -eq 5) 'invalid matrix'
$result.finishedUtc=[datetime]::UtcNow.ToString('o')
foreach($s in 'passed','pending','failed'){$result[$s]=@($result.rows|Where-Object status -CEQ $s).Count}
$file=Join-Path $dest 'acceptance-3d.json'
$result|ConvertTo-Json -Depth 16|Out-File -LiteralPath $file -Encoding utf8 -NoClobber
$result.rows|ForEach-Object {"$($_.id): $($_.status) | $($_.reason)"}
"06-B bounded: $($result.passed)/5 passed, $($result.failed) failed, $($result.pending) pending. $file"
if($result.failed){exit 1};if($result.pending){exit 2};exit 0
