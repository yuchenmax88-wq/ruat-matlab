import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
const [dir,cli]=process.argv.slice(2);
const evidence=readFileSync(join(dir,'native-heatmap.txt'),'utf8').split(/\r?\n/,2);
const native=JSON.parse(evidence[1]);
const bits=x=>{
  if(x===''||x==null)return null;
  const b=Buffer.alloc(8);b.writeDoubleBE(Number(x));return b.toString('hex');
};
const numbers=b=>Buffer.from(b,'hex').readDoubleBE();
const knownOrigins={observed:'Observed',suspect:'Suspect',linear:'Linear',missing:'Missing'};
const cases=[
  ['irregular','irregular',6,['6','0','100'],[8,1,1,2],[1,9]],
  ['raw','irregular',6,[],[9,0,0,3],[1,150]],
  ['singleton','singleton',4,[],[1,0,0,0],[3,3]],
  ['unobserved','unobserved',4,['1','0','100'],[0,2,0,1],[null,null]],
  ['subpixel','subpixel',5,[],[6,0,0,0],[1,3]],
  ['limit','limit',19,[],[8192,0,0,0],[1,527]]
];
let matched=0;
for(const [name,file,last,extras,totals,range] of cases) {
  const g=native[name];
  const call=spawnSync(cli,['legacy-fiber',join(dir,file+'.csv'),'4',String(last),'+08:00','degC','-',...extras],
    {encoding:'utf8',maxBuffer:8*1024*1024});
  assert.equal(call.status,0,call.stderr+call.stdout.slice(0,500));
  const lines=call.stdout.trimEnd().split(/\r?\n/).map(x=>x.split(','));
  const fields=lines.shift();
  assert.equal(g.cells.length,lines.length);
  const canonical=lines.map(line=>Object.fromEntries(fields.map((key,i)=>[key,line[i]])));
  const times=[...new Set(canonical.map(r=>bits(r.time_s)))];
  const dict=new Map(canonical.map(r=>[r.source_sheet_row+':'+bits(r.time_s),r]));
  assert.equal(dict.size,canonical.length);
  const picks=new Set();
  for(const cell of g.cells) {
    const id=cell.row+':'+cell.time;
    assert.ok(!picks.has(id));picks.add(id);
    const ref=dict.get(id);
    assert.ok(ref,id);assert.equal(cell.col,2+times.indexOf(cell.time),id);
    assert.equal(ref.unit,g.unit,id);assert.equal(cell.distance,bits(ref.distance_m),id);
    assert.deepEqual([cell.kind,cell.original,cell.value,cell.left,cell.right],
      [knownOrigins[ref.origin],bits(ref.original),bits(ref.projected),bits(ref.left_s),bits(ref.right_s)],id);
  }
  assert.equal(g.cells.length,g.rows*g.times);
  assert.deepEqual([g.first,g.last],[4,last]);
  assert.deepEqual([g.observed,g.suspect,g.estimated,g.missing],totals);
  assert.deepEqual([g.low,g.high],range.map(bits));
  matched+=g.cells.length;
}
const first=native.irregular.cells.slice(0,4);
assert.deepEqual(first.map(x=>numbers(x.time)-1797264000),[0,2,7,8]);
assert.deepEqual(first.map(x=>x.offset),['+08:00','+08:00','Z','+08:00']);
assert.deepEqual(first.map(x=>x.uses_default),[true,false,false,true]);
assert.deepEqual(first.map(x=>x.label),['首测, 光纤','第2测','第3测','末测']);
assert.ok(Math.abs(numbers(first[2].value)-(2+7*5/6))<1e-14);
assert.equal(first[2].original,null);
assert.deepEqual([numbers(first[2].left),numbers(first[2].right)],[1797264002,1797264008]);
assert.equal(matched,8226);
console.log('Independent native/CLI match: '+matched+' original physical cells across 6 cases, including 8192-cell limit and exact IEEE values, scope and status.');

