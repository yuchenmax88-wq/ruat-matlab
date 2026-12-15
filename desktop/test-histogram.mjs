import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {readFileSync} from "node:fs";
import {join} from "node:path";
const [dir,exe,matlabPath]=process.argv.slice(2);
const native=JSON.parse(readFileSync(join(dir,"native-histogram.txt"),"utf8").split(/\r?\n/)[1]);
const bits=(v)=>{const b=Buffer.alloc(8);b.writeDoubleBE(v);return b.toString("hex");};
const MAX=Number.MAX_VALUE,values=[-1,-5e-324,-0,0,1-Number.EPSILON/2,1,1+Number.EPSILON,2,3,4-2*Number.EPSILON,4,4+4*Number.EPSILON,null,null];
// The independent oracle uses explicit reference edges and a direct
// scan of each interval for every original numeric value. No Rust edge
// generation, binary search, or reconstructed extrema are involved.
const cases={
    exact:{path:"实际 & 箱边界.csv",name:'电压 "读数"',edges:[0,1,2,3,4],values},
    ulp:{path:"ulp.csv",name:"signal",edges:[1,1+Number.EPSILON,1+2*Number.EPSILON],values:
        [1-Number.EPSILON/2,1,1+Number.EPSILON,1+2*Number.EPSILON,1+3*Number.EPSILON,null]},
    constant:{path:"constant.tsv",name:"Column 2",edges:[0,.5,1,1.5,2],values:[1.25,1.25,1.25],delimiter:"tab",header:false},
    empty:{path:"empty.csv",name:"signal",edges:[0,1,2,3,4],values:[null,null,null]},
    outside:{path:"outside.csv",name:"signal",edges:[0,1,2,3,4],values:[-1,5,null]},
    extreme:{path:"extreme.csv",name:"signal",edges:[-MAX,0,MAX],values:[-MAX,-1,0,1,MAX]},
    limit:{path:"limit.csv",name:"signal",edges:[0,1,2,3],values:Array.from({length:100000},(_,i)=>i%4)}
};
let rows=0,insideTotal=0;
for(const [key,c] of Object.entries(cases)){
    const n=c.edges.length-1, lo=c.edges[0], hi=c.edges[n], missing=c.values.filter(v=>v===null).length,
        below=c.values.filter(v=>v!=null&&v<lo).length, above=c.values.filter(v=>v!=null&&v>hi).length;
    const counts=c.edges.slice(0,n).map((edge,i)=>c.values.filter(v=>v!=null&&v>=edge&&(i===n-1?v<=hi:v<c.edges[i+1])).length);
    const in_range=counts.reduce((a,b)=>a+b,0);
    assert.equal(missing+below+above+in_range,c.values.length);
    const run=spawnSync(exe,["histogram",join(dir,c.path),c.delimiter??"comma",c.header===false?"no-header":"header","2","V",String(lo),String(hi),String(n)],{encoding:"utf8"});
    assert.equal(run.status,0,run.stderr);
    const d=JSON.parse(run.stdout);
    assert.equal(d.schema,"ruat-histogram/1");assert.equal(d.status,"computed");assert.equal(d.sampled,false);
    assert.equal(d.bounds_rule,"left_closed_right_open_last_closed");
    assert.equal(d.delimiter,c.delimiter??"comma");assert.equal(d.header,c.header!==false);assert.equal(d.width,2);
    const expected={name:c.name,column:2,unit:"V",rows:c.values.length,missing,below,above,in_range,edges:c.edges.map(bits),counts};
    assert.deepEqual(native[key],expected);
    assert.deepEqual(Object.fromEntries(Object.keys(expected).map(k=>[k,d[k]])),expected);
    rows+=c.values.length;insideTotal+=in_range;
}
for(const [file,lo,hi,n,reason] of [
    ["ulp.csv","1","1.0000000000000002","2","collapse in binary64"],
    ["ulp.csv","2","1","2","finite lower"],
    ["ulp.csv","1","1","2","finite lower"],
    ["ulp.csv","-1e-999","2","2","finite lower"],
    ["ulp.csv","1","2","257","256 bins"],
    ["bad.csv","0","4","4","expected finite numeric value"],
    ["underflow.csv","0","4","4","underflows"],
    ["over-rows.csv","0","4","4","100000 source data rows"],
    ["over-bytes.csv","0","4","4","16 MiB"]
]){
    const run=spawnSync(exe,["histogram",join(dir,file),"comma","header","2","V",lo,hi,n],{encoding:"utf8"});
    assert.notEqual(run.status,0);assert.match(run.stdout+run.stderr,new RegExp(reason));
    assert.ok(!(run.stdout+run.stderr).includes('"counts"'),"Rejected histograms must not leak a partial result as a figure.");
}
if(matlabPath){
    const reference=JSON.parse(readFileSync(matlabPath,"utf8"));
    for(const name of ["exact","ulp","extreme","limit"]){
        const r=reference[name],v=native[name];
        assert.deepEqual(r.edges_hex,v.edges);
        assert.deepEqual(r.counts,v.counts);
        for(const k of ["missing","below","above","rows"])assert.equal(r[k],v[k]);
    }
    console.log("PASS same-observation and same-edge MATLAB/CLI/native comparison: "+reference.matlab_version+"; 4 exact count vectors");
}
console.log("PASS independent histogram CLI and native: "+rows+" raw rows, "+insideTotal+" included counts, 7 exact reference histograms, signed-extreme/one-ULP edges and missing/below/above reconciliation");

