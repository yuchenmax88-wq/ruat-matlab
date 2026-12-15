import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {readFileSync} from "node:fs";
import {join} from "node:path";
const [dir,exe]=process.argv.slice(2);
const results=JSON.parse(readFileSync(join(dir,"native-scatter.txt"),"utf8").split(/\r?\n/)[1]);
const bits=(v)=>{const b=Buffer.alloc(8);b.writeDoubleBE(v);return b.toString("hex");};
const axis=(column,name,unit)=>({column,name,unit});
const bound=Array.from({length:4096},(_,i)=>[i+2,i%17-8,i]);
const cases={
    mixed:{
        argv:["配对 & XY.csv","comma","header","2","3","m","V"],rows:10,miss:[1,1,1],
        axes:[axis(2,"感应, X","m"),axis(3,'输出 "Y"',"V")],
        points:[[2,2,10],[3,-1,7],[4,2,-5],[5,2,10],[9,5,5],[10,-0,7],[11,5e-324,-2e-35]]
    },
    constant:{
        argv:["constant.tsv","tab","no-header","1","2","1","V"],rows:3,miss:[0,0,0],
        axes:[axis(1,"Column 1","1"),axis(2,"Column 2","V")],
        points:[[1,1.25,7],[2,1.25,7],[3,1.25,7]]
    },
    empty:{
        argv:["empty.csv","comma","header","1","2","1","V"],rows:3,miss:[1,1,1],
        axes:[axis(1,"x","1"),axis(2,"y","V")],points:[]
    },
    extreme:{
        argv:["extreme.csv","semicolon","header","1","2","1","V"],rows:3,miss:[0,0,0],
        axes:[axis(1,"x","1"),axis(2,"y","V")],
        points:[[2,-Number.MAX_VALUE,Number.MAX_VALUE],[3,Number.MAX_VALUE,-Number.MAX_VALUE],[4,0,0]]
    },
    limit:{
        argv:["limit.csv","comma","header","1","2","1","V"],rows:4096,miss:[0,0,0],
        axes:[axis(1,"x","1"),axis(2,"y","V")],points:bound
    }
};
let count=0;
for(const [name,c] of Object.entries(cases)){
    const [file,...rest]=c.argv;
    const run=spawnSync(exe,["scatter",join(dir,file),...rest],{encoding:"utf8",maxBuffer:2*1024*1024});
    assert.equal(run.status,0,run.stderr);
    const d=JSON.parse(run.stdout), native=results[name];
    const expected=c.points.map(([row,x,y])=>[row,bits(x),bits(y)]), [a,b,h]=c.miss;
    assert.equal(d.schema,"ruat-scatter/1");assert.equal(d.sampled,false);
    assert.equal(d.header,c.argv[2]==="header");assert.equal(d.delimiter,c.argv[1]);
    assert.equal(d.rows,c.rows);assert.deepEqual([d.missing_x_only,d.missing_y_only,d.missing_both],[a,b,h]);
    assert.deepEqual(d.axes,c.axes);
    assert.equal(d.complete_pairs,expected.length);assert.deepEqual(d.points,expected);
    assert.deepEqual(native,{
        rows:c.rows,missing_x_only:a,missing_y_only:b,missing_both:h,
        x:c.axes[0],y:c.axes[1],pairs:expected.map(([row,x,y])=>({row,x,y}))
    });
    count+=expected.length;
}
for(const [name,reason] of [
    ["bad","line 2, field 2"],["underflow","nonzero XY coordinate underflows"],
    ["width","CSV field count"],["quote","single-line quoting"],["utf8-bad","expected UTF-8"],
    ["over-pairs","4096 complete pairs"],["over-rows","100000 source data rows"],["over-bytes","16 MiB"]
]){
    const run=spawnSync(exe,["scatter",join(dir,name+".csv"),"comma","header","1","2","m","V"],{encoding:"utf8"});
    assert.notEqual(run.status,0);
    assert.ok((run.stderr+run.stdout).includes(reason),run.stderr+run.stdout);
    assert.ok(!(run.stderr+run.stdout).includes('"points"'),"No partial result on a rejected snapshot");
}
console.log("PASS independent XY public CLI and native preview: "+count+" exact original paired observations, duplicate X/coincident rows, IEEE bits and missing counts, explicit limits");

