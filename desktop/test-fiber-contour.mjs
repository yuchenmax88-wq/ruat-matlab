import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';
const [dir,cli]=process.argv.slice(2);
const evidence=JSON.parse(readFileSync(join(dir,'native-contour.txt'),'utf8').split(/\r?\n/,2)[1]);
const bits=x=>{const a=Buffer.alloc(8);a.writeDoubleBE(Number(x));return a.toString('hex');};
const num=s=>Buffer.from(s,'hex').readDoubleBE();
const near=(a,b,why)=>assert.ok(Math.abs(a-b)<2e-14,why+': '+a+' != '+b);
const invoke=(args,input)=>spawnSync(cli,args,{encoding:'utf8',maxBuffer:8*1024*1024,input});
const cases=[
  ['plane','plane',6,6,[],[4,0,0,1,4]],
  ['outside','plane',6,200,[],[4,0,0,0,0]],
  ['checker','checker',5,2,[],[1,0,0,2,2]],
  ['exact','exact',5,0,[],[1,0,0,1,1]],
  ['vertex','vertex',6,0,[],[4,0,0,2,2]],
  ['plateau','plateau',5,5,[],[1,0,2,0,0]],
  ['mask','mask',5,2,['7','0','100'],[2,4,0,2,4]],
  ['limit','limit',19,0.5,[],[7665,0,0,null,15330]],
];
let rendered=0;
for(const [name,file,last,level,opts,counts] of cases) {
  const old=invoke(['legacy-fiber',join(dir,file+'.csv'),'4',String(last),'+08:00','degC','-',...opts]);
  assert.equal(old.status,0,old.stderr+old.stdout.slice(0,500));
  const lines=old.stdout.trimEnd().split(/\r?\n/).map(s=>s.split(','));
  const keys=lines.shift();
  const read=lines.map(a=>Object.fromEntries(keys.map((k,i)=>[k,a[i]])));
  const time=[...new Set(read.map(p=>Number(p.time_s)))],dist=[...new Set(read.map(p=>Number(p.distance_m)))];
  assert.ok(time.every((v,i)=>i===0||v>time[i-1])&&dist.every((v,i)=>i===0||v>dist[i-1]));
  const nx=time.length,ny=dist.length;
  const grid=Array.from({length:nx*ny},(_,i)=>read[(i%nx)*ny+Math.floor(i/nx)]);
  assert.ok(grid.every((p,i)=>Number(p.time_s)===time[i%nx]&&Number(p.distance_m)===dist[Math.floor(i/nx)]));
  const mask=grid.map(p=>p.origin==='observed'?bits(p.original):'-');
  const packet=['ruat-fiber-contour/1',nx,ny,...time.map(bits),...dist.map(bits),...mask].join(' ');
  const result=invoke(['workbench','science-fiber-contour',String(level)],packet);
  assert.equal(result.status,0,result.stderr+result.stdout.slice(0,500));
  const {schema,status,method,request,...c}=JSON.parse(result.stdout);
  assert.equal(schema,'ruat-fiber-contour/1');assert.equal(status,'computed');
  assert.equal(method,'fixed_a_d_triangles');assert.equal(request,String(level));
  assert.deepEqual(evidence[name],c);
  assert.deepEqual([c.nx,c.ny,c.level],[nx,ny,bits(level)]);
  const [eligible,masked,flat,paths,segments]=counts;
  assert.deepEqual([c.eligible,c.masked,c.plateau_triangles,c.segments.length],[eligible,masked,flat,segments]);
  if(paths!=null)assert.equal(c.paths,paths);
  const labels=new Map(),groupOf=new Map();
  const parents=Array.from({length:segments},(_,i)=>i);
  function root(i){while(parents[i]!==i){parents[i]=parents[parents[i]];i=parents[i];}return i;}
  const lineset=[];
  for(let j=0;j<c.segments.length;j++) {
    const [row,col,path,p,q]=c.segments[j];
    const a=row*nx+col,b=a+1,d=a+nx+1,cc=d-1;
    const candidates=[[a,b,d],[a,d,cc]];
    assert.ok(candidates.some(t=>[p,q].every(r=>t.includes(r[0])&&t.includes(r[1]))),'must stay in one fixed triangle');
    assert.ok([a,b,cc,d].every(i=>grid[i].origin==='observed'),'only observed corners');
    if(name==='mask')assert.ok([0,5].includes(col));
    const ends=[p,q].map(([a,b,fh,xh,yh])=>{
      const f=num(fh),x=num(xh),y=num(yh),u=Number(grid[a].original),v=Number(grid[b].original);
      assert.ok(a===b?f===0:0<f&&f<1);
      near((1-f)*u+f*v,level,'edge interpolation at requested level');
      const xf=i=>(time[i%nx]-time[0])/(time.at(-1)-time[0]);
      const yf=i=>(dist[Math.floor(i/nx)]-dist[0])/(dist.at(-1)-dist[0]);
      near((1-f)*xf(a)+f*xf(b),x,'physical time position');
      near((1-f)*yf(a)+f*yf(b),y,'physical distance position');
      if(name==='plane')near(x+3*y,.75,'analytic physical plane');
      if(name==='mask')near(y,.5,'constant-distance masked line');
      if(a!==b) {
        const id=a+':'+b;
        if(labels.has(id)){const i=labels.get(id);parents[root(i)]=root(j);}
        else labels.set(id,j);
      }
      return [x,y];
    });
    lineset.push(ends);
  }
  for(let j=0;j<c.segments.length;j++) {
    const k=root(j),p=c.segments[j][2];
    if(groupOf.has(k))assert.equal(p,groupOf.get(k));
    else groupOf.set(k,p);
  }
  assert.equal(groupOf.size,c.paths);
  assert.equal(new Set(groupOf.values()).size,c.paths);
  if(name==='plane')assert.deepEqual(time,[1797264000,1797264002,1797264008]);
  if(name==='checker')assert.deepEqual(lineset,[[[.5,0],[1,.5]],[[.5,1],[0,.5]]]);
  if(name==='exact')assert.deepEqual(lineset,[[[0,0],[1,1]]]);
  if(name==='vertex')assert.deepEqual(lineset,[[[.25,0],[.25,.25]],[[.25,.25],[.25,1]]]);
  if(name==='mask')assert.deepEqual(grid.map(x=>x.origin).filter(x=>x!=='observed').sort(),['linear','linear','suspect']);
  rendered+=c.segments.length;
}
assert.equal(rendered,15343);
for(const [level,input] of [
  ['1e-999','ruat-fiber-contour/1 2 2'],
  ['NaN','ruat-fiber-contour/1 2 2'],
  ['3','ruat-fiber-contour/1 2 2 c x'],
  ['3','ruat-fiber-contour/1 512 17'],
  ['3','x'.repeat(160*1024+1)],
]) {
  const p=invoke(['workbench','science-fiber-contour',level],input);
  assert.equal(p.status,2,p.stderr+p.stdout);
  assert.deepEqual(Object.keys(JSON.parse(p.stdout)),['schema','status','message']);
}
console.log('Independent native/CLI contour: 8 cases, '+rendered+' segments validated against source cells, geometry, masks and path connectivity.');

