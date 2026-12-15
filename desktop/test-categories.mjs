import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
const [dir, cli] = process.argv.slice(2);
const native = JSON.parse(readFileSync(join(dir, 'native-categories.txt'), 'utf8').split(/\r?\n/, 2)[1]);
const entries = values => values.map(([label,count,first_row])=>({label,count,first_row}));
const checks = [
  ['mixed','类别 & 来源.csv','comma',true,'标签, 原始',19,3,entries([
    ['冷,区',3,2],['A',2,3],['a',1,5],['标签"A',1,6],[' A ',1,10],['é',1,12],['e\u0301',1,13],
    [' \u00a0',1,14],['0',1,16],['00',1,17],[' x ',2,18],['𠮷',1,20]])],
  ['header-only','header-only.csv','comma',true,'status',0,0,[]],
  ['all-blank','all-blank.csv','comma',true,'status',3,3,[]],
  ['tab-no-header','tab-no-header.tsv','tab',false,'Column 2',3,1,entries([['x\ty',2,1]])],
  ['limit','limit.csv','comma',true,'status',100000,0,entries(Array.from({length:32},(_,i)=>[
    'c'+String(i).padStart(2,'0'),100000/32,i+2]))],
];
function invoke(file,delimiter,header,column) {
  return spawnSync(cli,['categories',join(dir,file),delimiter,header?'header':'no-header',String(column)],{encoding:'utf8'});
}
let exactRows=0, labels=0;
for(const [key,file,delimiter,header,name,rows,missing,categories] of checks) {
  const p=invoke(file,delimiter,header,2);
  assert.equal(p.status,0,p.stderr);
  const q=JSON.parse(p.stdout);
  const expected={name,column:2,rows,missing,counted:rows-missing,categories};
  assert.deepEqual(native[key],expected);
  assert.deepEqual(q,{schema:'ruat-categories/1',status:'computed',delimiter,header,width:2,
    witness:q.witness,order:'first_physical_row',blank:'empty_or_ascii_blank',identity:'exact_utf8',sampled:false,...expected});
  assert.match(q.witness,/^(?:[0-9a-f]+\.){2}$/);
  exactRows+=q.rows;labels+=categories.length;
}
assert.equal(exactRows,100025);
assert.equal(labels,45);
for(const [file,column] of [['too-many.csv',2],['wide-label.csv',2],['malformed.csv',2],['over-rows.csv',2],['over-bytes.csv',2],['limit.csv',3]]) {
  const p=invoke(file,'comma',true,column);
  assert.equal(p.status,2,p.stdout+p.stderr);
  const rejected=JSON.parse(p.stdout);
  assert.deepEqual(Object.keys(rejected),['schema','status','message']);
  assert.equal(rejected.status,'error');
  assert.ok(rejected.message.length>8);
}
console.log('Independent native/public CLI/known-label oracle: '+checks.length+' fixtures, '+exactRows+
  ' source rows, '+labels+' exact category identities; six rejected requests emitted no partial report.');

