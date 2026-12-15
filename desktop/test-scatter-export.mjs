import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {join} from "node:path";
import {spawnSync} from "node:child_process";
import {inflateSync} from "node:zlib";
const [dir,exe]=process.argv.slice(2);
const read=(path)=>readFileSync(join(dir,path));
const figures=JSON.parse(read("scatter-figures.json").toString("utf8"));
const inputs={
    mixed:["配对 & XY.csv","comma","header","2","3","m","V"],
    constant:["constant.tsv","tab","no-header","1","2","1","V"],
    empty:["empty.csv","comma","header","1","2","1","V"],
    extreme:["extreme.csv","semicolon","header","1","2","1","V"],
    limit:["limit.csv","comma","header","1","2","1","V"]
};
const marked={mixed:5,constant:null,empty:null,extreme:4,limit:4097};
const bits=(n)=>{if(n==null)return null;const b=Buffer.alloc(8);b.writeDoubleBE(n);return b.toString("hex");};
const value=(b)=>Buffer.from(b,"hex").readDoubleBE();
const near=(a,b)=>assert.ok(Math.abs(+a-b)<0.004,a+" vs "+b);
function ratio(v,a,b){
    if(a===b)return .5;
    const width=b-a;
    return Number.isFinite(width)?(v-a)/width:(v/2-a/2)/(b/2-a/2);
}
const crcTable=Uint32Array.from({length:256},(_,k)=>{for(let i=0;i<8;i++)k=(k&1?0xedb88320:0)^(k>>>1);return k;});
function decode(name){
    const file=read(name+".png");
    assert.ok(file.length<18*1024*1024);
    assert.equal(file.subarray(0,8).toString("hex"),"89504e470d0a1a0a");
    let header,meta,ended=false;const idat=[];
    for(let at=8;at<file.length;){
        const n=file.readUInt32BE(at);assert.ok(at+12+n<=file.length);
        const chunk=file.subarray(at+4,at+8+n);let crc=0xffffffff;
        for(const b of chunk)crc=crcTable[(crc^b)&255]^(crc>>>8);
        assert.equal(file.readUInt32BE(at+8+n),(crc^0xffffffff)>>>0);
        at+=12+n;
        const kind=chunk.subarray(0,4).toString("ascii"),data=chunk.subarray(4);
        if(kind==="IHDR"){assert.ok(!header);header=data;}
        if(kind==="IDAT")idat.push(data);
        if(kind==="iTXt"){
            const signature=Buffer.from("RUAT Provenance\0\0\0\0\0");
            assert.deepEqual(data.subarray(0,signature.length),signature);
            assert.ok(!meta);
            meta=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(data.subarray(signature.length)));
        }
        if(kind==="IEND"){assert.equal(at,file.length);ended=true;}
    }
    assert.ok(ended&&header&&meta);assert.equal(header.readUInt32BE(0),2400);
    assert.equal(header.readUInt32BE(4),1600);assert.equal(header[8],8);
    assert.ok([2,6].includes(header[9]));assert.equal(header[12],0);
    const step=header[9]===2?3:4,row=2400*step;
    const filtered=inflateSync(Buffer.concat(idat),{maxOutputLength:(row+1)*1600});
    assert.equal(filtered.length,(row+1)*1600);const image=Buffer.alloc(row*1600);
    for(let y=0;y<1600;y++){
        const at=y*(row+1),method=filtered[at],off=y*row;assert.ok(method<=4);
        for(let j=0;j<row;j++){
            const a=j>=step?image[off+j-step]:0,b=y>0?image[off+j-row]:0,c=j>=step&&y>0?image[off+j-row-step]:0;
            const pa=Math.abs(b-c),pb=Math.abs(a-c),pc=Math.abs(a+b-2*c);
            const delta=method===0?0:method===1?a:method===2?b:method===3?(a+b)>>1:pa<=pb&&pa<=pc?a:pb<=pc?b:c;
            image[off+j]=(filtered[at+1+j]+delta)&255;
        }
    }
    const match=(x,y,c)=>{
        const i=y*row+x*step;
        return Math.abs(c[0]-image[i])<9&&Math.abs(c[1]-image[i+1])<9&&Math.abs(c[2]-image[i+2])<9;
    };
    function area(x,y,rgb,radius){
        let hits=0;
        for(let j=Math.round(y-radius);j<=Math.round(y+radius);j++)for(let i=Math.round(x-radius);i<=Math.round(x+radius);i++)
            if(match(i,j,rgb))hits++;
        return hits;
    }
    return {meta,area,match};
}
let count=0;
const blue=[18,88,144],ink=[23,34,45];
for(const [name,argv] of Object.entries(inputs)){
    const [file,...rest]=argv;
    const run=spawnSync(exe,["scatter",join(dir,file),...rest],{encoding:"utf8",maxBuffer:2*1024*1024});
    assert.equal(run.status,0,run.stderr);
    const cli=JSON.parse(run.stdout), s=figures[name],m=s.meta;
    const data=cli.points.map(([row,x,y])=>({row,x:value(x),y:value(y)}));
    const [l,t,w,h]=[490,325,1790,830];const present=data.length!==0;
    const xl=present?Math.min(...data.map(p=>p.x)):null,xh=present?Math.max(...data.map(p=>p.x)):null,
        yl=present?Math.min(...data.map(p=>p.y)):null,yh=present?Math.max(...data.map(p=>p.y)):null;
    const project=(p)=>[l+w*ratio(p.x,xl,xh),t+h-h*ratio(p.y,yl,yh)];
    const nearPoint=(mark,p)=>{const [x,y]=project(p);near(mark.x,x);near(mark.y,y);};
    const index=new Map(),physical=new Map();
    for(const p of data){
        const k=JSON.stringify([p.x,p.y]);if(!index.has(k))index.set(k,[]);
        index.get(k).push(p.row);physical.set(p.row,p);
    }
    const groups=[...index.values()].filter(rows=>rows.length>1);
    assert.equal(m.schema,"ruat-scatter-svg/1");assert.equal(m.mode,"xy_scatter");
    assert.equal(m.source_file,file);assert.equal(m.delimiter,cli.delimiter);assert.equal(m.header,cli.header);
    assert.equal(m.source_row_first,cli.header?2:1);
    assert.equal(m.source_row_last,cli.rows+m.source_row_first-1);assert.equal(m.source_rows,cli.rows);
    assert.deepEqual([m.complete_pairs,m.missing_x_only,m.missing_y_only,m.missing_both],
        [cli.complete_pairs,cli.missing_x_only,cli.missing_y_only,cli.missing_both]);
    assert.equal(m.sampled,false);assert.equal(m.connected,false);
    assert.deepEqual(m.plot_box,[l,t,w,h]);assert.deepEqual(s.plot.map(Number),m.plot_box);
    assert.deepEqual(m.axes,cli.axes.map((a,i)=>({...a,axis:i===0?"x":"y",scale:"linear",
        minimum:bits(i===0?xl:yl),maximum:bits(i===0?xh:yh)})));
    assert.deepEqual(m.pairs,cli.points.map(([source_row,x,y])=>({source_row,x,y})));
    assert.deepEqual(m.rows_at_coincident_coordinates,groups);assert.equal(m.selected_source_row,marked[name]);
    assert.ok(!Object.keys(m).some(k=>k.includes("time")));assert.ok(!JSON.stringify(m).includes(dir));
    const label=(key)=>s.labels.find(x=>x.key===key)?.text;
    assert.equal(label("source-file"),"Source file: "+file);
    for(const axis of m.axes){
        assert.equal(label("axis-"+axis.axis),axis.axis.toUpperCase()+" (column "+axis.column+"): "+axis.name+" ["+axis.unit+"]");
    }
    assert.equal(s.labels.filter(l=>l.key==="tick-x").length,present?xl===xh?1:2:0);
    assert.equal(s.labels.filter(l=>l.key==="tick-y").length,present?yl===yh?1:2:0);
    if(!present){assert.match(label("empty"),/No complete X\/Y pairs/);assert.equal(s.marks.length,0);}
    if(marked[name]!=null){
        assert.equal(label("selection").split(" · ")[0],"Selected source row: "+marked[name]);
        assert.match(label("selected-values"),/^X = .*Y = /);
    }
    const markers=s.marks.filter(p=>p.kind==="source-pair");
    assert.equal(markers.length,data.length);
    markers.forEach((mark,i)=>{
        assert.equal(+mark.row,data[i].row);nearPoint(mark,data[i]);
        near(mark.r,5.4);assert.equal(mark.fill,"#125890");assert.equal(mark.stroke,"");
    });
    const overlays=s.marks.filter(p=>p.kind==="coincidence");
    assert.deepEqual(overlays.map(r=>r.rows.split(" ").map(Number)),groups);
    overlays.forEach((mark,i)=>{nearPoint(mark,physical.get(groups[i][0]));near(mark.r,5.4*2.05);assert.equal(mark.stroke,"#17222d");});
    const selected=s.marks.filter(p=>p.kind==="selected-pair");
    assert.equal(selected.length,marked[name]==null?0:1);
    if(selected.length){
        assert.equal(+selected[0].row,marked[name]);nearPoint(selected[0],physical.get(marked[name]));near(selected[0].r,5.4*3.1);
    }
    const png=decode(name);assert.deepEqual(png.meta,{...m,schema:"ruat-scatter-png/1"});
    if(!present){
        for(let y=t-8;y<t+h+8;y++)for(let x=l-8;x<l+w+8;x++)
            assert.ok(!png.match(x,y,blue),"empty scatter contains a fabricated mark");
    }else{
        const representative=name==="mixed"?[3,4,9,10]:name==="constant"?[1]:name==="extreme"?[2,3,4]:[2,123,4097];
        for(const row of representative){
            const [x,y]=project(physical.get(row));
            assert.ok(png.area(x,y,blue,4)>=10,name+" PNG missing source coordinate "+row);
        }
        if(name==="mixed"){
            const [px,py]=project({x:.5,y:8.5});
            assert.equal(png.area(px,py,blue,4),0,"a line would fabricate data between measured pairs");
        }
        if(marked[name]!=null){
            const [x,y]=project(physical.get(marked[name]));
            assert.ok(png.area(x,y-5.4*3.1,ink,3)>0,"selected source ring was not rendered");
        }
    }
    count+=markers.length;
}
assert.equal(figures.mixed.meta.selected_source_row,5);
assert.deepEqual(figures.mixed.meta.rows_at_coincident_coordinates,[[2,5]]);
assert.equal(figures.mixed.meta.pairs.find(p=>p.source_row===10).x,bits(-0));
assert.equal(count,4109);
console.log("PASS XY independent export: 5 PNG + 5 inert SVG; 4109 exact CLI pairs/row identities/coordinates, groups, selected rings, empty and 4096 limit; decoded raster proof");

