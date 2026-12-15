import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {join} from "node:path";
import {inflateSync} from "node:zlib";

const [dir]=process.argv.slice(2),
    read=(file)=>readFileSync(join(dir,file)),
    parse=(file)=>JSON.parse(read(file).toString("utf8"));
const [numeric,empty,boundary]=parse("overlay-cli.json"), vectors=parse("overlay-svg.json");
const cases={numeric,empty,boundary},
    sources={numeric:"两条 & 叠图.csv",empty:"仅缺测 UTC.csv",boundary:"完整上限.csv"};
const colors=["#125890","#962f21","#17653c","#733498"],dash=["","15 8","3 7","14 6 3 6"];
const bits=(v)=>{if(v==null)return null;const b=Buffer.alloc(8);b.writeDoubleBE(v);return b.toString("hex");};
const P=(p)=>p==null?null:{time_s:bits(p.time_s),value:bits(p.value)};
const xyEq=(a,b)=>{assert.equal(a.length,b.length);a.forEach((p,i)=>assert.ok(Math.abs(Number(p)-b[i])<0.004,p+" vs "+b[i]));};
const fraction=(a,l,h)=>l===h?.5:(a-l)/(h-l);
function reconstruct(d,s){
    const envelope=[],markers=[],segments=[],gaps=[];
    let preceding=null;
    for(const [index,bin] of s.envelope.entries()){
        const times=bin.min==null?[]:bin.min.time_s===bin.max.time_s?[bin.min]:[bin.min,bin.max].sort((a,b)=>a.time_s-b.time_s);
        let coverage=bin.valid===0?(bin.missing===0?"no_records":"missing_only"):
            bin.missing>0?"mixed_missing":bin.valid===times.length?"all_samples_retained":"extrema_only";
        envelope.push({index,coverage,valid:bin.valid,missing:bin.missing,minimum:P(bin.min),maximum:P(bin.max)});
        if(bin.missing){gaps.push([index,bin.missing]);preceding=null;}
        if(!bin.valid)continue;
        const kind=coverage==="all_samples_retained"?"complete_sample":coverage==="mixed_missing"?"mixed_missing_extremum":"extrema_only";
        markers.push(...times.map(p=>({...p,bucket:index,kind})));
        if(coverage!=="all_samples_retained"){preceding=null;continue;}
        if(preceding)segments.push([preceding,times[0]]);
        if(times.length===2)segments.push(times);
        preceding=times.at(-1);
    }
    return {envelope,markers,segments,gaps};
}
function provenance(name,m){
    const d=cases[name],channels=d.series.slice(0,name==="boundary"?4:2), ref=channels.map(s=>reconstruct(d,s));
    const raw=ref.flatMap(c=>c.markers),minimum=raw.length?Math.min(...raw.map(p=>p.value)):null,maximum=raw.length?Math.max(...raw.map(p=>p.value)):null;
    const l=d.window.start_s,h=d.window.end_s, project=(p)=>[532+1758*fraction(p.time_s,l,h),1130-760*fraction(p.value,minimum,maximum)];
    assert.equal(m.source_file,sources[name]);assert.equal(m.mode,"overlay");assert.equal(m.source_rows,d.rows);
    assert.equal(m.time_axis,d.time_axis);assert.equal(m.unit,channels[0].unit);assert.equal(m.automatic_window,name==="empty");
    assert.equal(m.source_first_s,bits(d.first_time_s));assert.equal(m.source_last_s,bits(d.last_time_s));
    assert.equal(m.window_start_s,bits(l));assert.equal(m.window_end_s,bits(h));
    assert.equal(m.plotted_start_s,bits(l));assert.equal(m.plotted_end_s,bits(h));
    assert.equal(m.reading_min,bits(minimum));assert.equal(m.reading_max,bits(maximum));
    assert.deepEqual(m.plot_box,[532,370,1758,760]);assert.equal(m.width,2400);assert.equal(m.height,1600);
    assert.equal(m.bucket_count,channels[0].envelope.length);
    assert.deepEqual(m.channels,channels.map((c,i)=>({
        id:i,source_channel_index:i,source_column:i+2,name:c.name,unit:c.unit,distance_m:bits(c.distance_m),
        source_valid:c.statistics.valid,source_missing:c.statistics.missing,
        window_valid:ref[i].envelope.reduce((a,p)=>a+p.valid,0),window_missing:ref[i].envelope.reduce((a,p)=>a+p.missing,0),
        gap_buckets:ref[i].gaps.map(g=>g[0]),envelope:ref[i].envelope,
        segments:ref[i].segments.map(g=>g.flatMap(p=>[bits(p.time_s),bits(p.value)]))
    })));
    let id=0;
    assert.deepEqual(m.markers,ref.flatMap((c,i)=>c.markers.map((p,k)=>({...P(p),id:id++,channel_id:i,channel_marker:k,bucket:p.bucket,kind:p.kind}))));
    const groups=new Map();
    raw.forEach((p,i)=>{const k=JSON.stringify([p.time_s,p.value]);groups.set(k,[...(groups.get(k)??[]),i]);});
    const same=[...groups.values()].filter(x=>x.length>1);
    assert.deepEqual(m.coincidences,same);assert.equal(m.selected_marker,name==="numeric"?0:null);
    return {ref,raw,project,same};
}
let markers=0,lines=0,gaps=0;
for(const [name,{meta:m,labels,channels,rings}] of Object.entries(vectors)){
    assert.equal(m.schema,"ruat-science-overlay-svg/1");
    const {ref,raw,project,same}=provenance(name,m);
    assert.equal(labels.find(l=>l.key==="reading-axis").text,"Shared reading axis ["+m.unit+"]");
    assert.equal(labels.find(l=>l.key==="time-axis").text,name==="empty"?"Time [UTC]":"Time [s]");
    assert.equal(labels.find(l=>l.key==="source-file").text,"Source file: "+sources[name]);
    assert.deepEqual(labels.filter(l=>l.key==="channel-name").map(l=>l.text),m.channels.map((c,i)=>(i+1)+". "+c.name));
    assert.deepEqual(labels.filter(l=>l.key==="channel-count").map(l=>l.text),m.channels.map(c=>c.window_valid+" valid / "+c.window_missing+" missing"));
    if(name==="empty"){
        assert.deepEqual(labels.filter(l=>l.key==="time-label").map(l=>l.text),["2026-12-15 00:00:00.000000Z","2026-12-15 00:00:00.500000Z"]);
        assert.equal(labels.filter(l=>l.key==="reading-label").length,0);
        assert.ok(labels.some(l=>l.key==="empty"));
    }
    assert.equal(channels.length,ref.length);
    for(const [i,c] of channels.entries()){
        const r=ref[i];assert.equal(+c.id,i);assert.equal(+c.column,i+2);assert.equal(c.lines[0].kind,"channel-ink");
        assert.equal(c.lines.length,r.segments.length+1);
        c.lines.forEach((l,j)=>{
            assert.equal(l.color,colors[i]);assert.equal(l.dash,dash[i]);
            if(j>0){assert.equal(l.kind,"observed-segment");xyEq(l.xy,r.segments[j-1].flatMap(project));}
        });
        const bands=c.marks.filter(p=>p.type==="missing-bin"), dots=c.marks.filter(p=>p.type==="source-marker");
        assert.deepEqual(bands.map(p=>[+p.bucket,+p.n]),r.gaps);
        bands.forEach((p,j)=>{
            assert.equal(p.shape,"rect");
            xyEq(p.geometry.slice(0,4),[532+r.gaps[j][0]*1758/m.bucket_count,1138+i*24,1758/m.bucket_count,14]);
        });
        assert.equal(dots.length,r.markers.length);
        for(const [j,p] of r.markers.entries()){
            const dot=dots[j], [x,y]=project(p);
            assert.equal(+dot.index,j);assert.equal(+dot.bucket,p.bucket);assert.equal(dot.kind,p.kind);
            if(p.kind==="complete_sample"){assert.equal(dot.shape,"circle");xyEq(dot.geometry.slice(4,6),[x,y]);}
            else if(p.kind==="mixed_missing_extremum"){assert.equal(dot.shape,"rect");xyEq(dot.geometry.slice(0,4),[x-7,y-7,14,14]);}
            else{assert.equal(dot.shape,"polygon");xyEq(dot.geometry[6].split(/[ ,]+/),[x,y-8,x+8,y,x,y+8,x-8,y]);}
        }
        markers+=dots.length;lines+=r.segments.length;gaps+=bands.length;
    }
    assert.equal(rings.length,same.length+(m.selected_marker!=null?1:0));
    same.forEach((ids,i)=>{assert.equal(rings[i].ids,ids.join(" "));xyEq(rings[i].xy,project(raw[ids[0]]));});
    if(m.selected_marker!=null){
        assert.equal(rings.at(-1).selected,"0");xyEq(rings.at(-1).xy,project(raw[0]));
        assert.match(labels.find(l=>l.key==="selection-statuses").text,/1: observed.*2: extremum only/);
    }
}

const crcTable=Uint32Array.from({length:256},(_,k)=>{for(let i=0;i<8;i++)k=(k&1?0xedb88320:0)^(k>>>1);return k;});
function decode(name){
    const file=read("overlay-"+name+".png");assert.ok(file.length<18*1024*1024);
    assert.equal(file.subarray(0,8).toString("hex"),"89504e470d0a1a0a");
    let header,m,end=false;const idat=[];
    for(let at=8;at<file.length;){
        const n=file.readUInt32BE(at);assert.ok(at+12+n<=file.length);
        const data=file.subarray(at+4,at+8+n);let crc=0xffffffff;
        for(const byte of data)crc=crcTable[(crc^byte)&255]^(crc>>>8);
        assert.equal(file.readUInt32BE(at+8+n),(crc^0xffffffff)>>>0);
        const tag=data.subarray(0,4).toString("ascii"),payload=data.subarray(4);at+=12+n;
        if(tag==="IHDR"){assert.ok(!header);header=payload;}
        if(tag==="IDAT")idat.push(payload);
        if(tag==="IEND"){assert.equal(at,file.length);end=true;}
        if(tag==="iTXt"){
            const prefix=Buffer.from("RUAT Provenance\0\0\0\0\0");assert.ok(!m);
            assert.deepEqual(payload.subarray(0,prefix.length),prefix);
            m=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(payload.subarray(prefix.length)));
        }
    }
    assert.ok(header&&end&&m);assert.equal(header.readUInt32BE(0),2400);assert.equal(header.readUInt32BE(4),1600);
    assert.equal(header[8],8);assert.ok([2,6].includes(header[9]));assert.equal(header[12],0);
    assert.deepEqual(m,{...vectors[name].meta,schema:"ruat-science-overlay-png/1"});
    const step=header[9]===2?3:4,stride=2400*step;
    const packed=inflateSync(Buffer.concat(idat),{maxOutputLength:1600*(stride+1)});
    assert.equal(packed.length,1600*(stride+1));
    const image=Buffer.alloc(stride*1600);
    for(let y=0;y<1600;y++){
        const at=y*(stride+1),filter=packed[at],off=y*stride;assert.ok(filter<=4);
        for(let x=0;x<stride;x++){
            const a=x>=step?image[off+x-step]:0,b=y>0?image[off+x-stride]:0,c=x>=step&&y>0?image[off+x-step-stride]:0;
            const pa=Math.abs(b-c),pb=Math.abs(a-c),pc=Math.abs(a+b-2*c);
            const delta=filter===0?0:filter===1?a:filter===2?b:filter===3?(a+b)>>1:pa<=pb&&pa<=pc?a:pb<=pc?b:c;
            image[off+x]=(packed[at+1+x]+delta)&255;
        }
    }
    const matches=(x,y,color)=>{const at=y*stride+x*step;return color.every((c,i)=>Math.abs(c-image[at+i])<9);};
    const has=(x,y,hex,r)=>{const col=Buffer.from(hex.substring(1),"hex");
        for(let i=Math.round(y-r);i<=Math.round(y+r);i++)for(let j=Math.round(x-r);j<=Math.round(x+r);j++)if(matches(j,i,col))return true;
        return false;};
    return {m,has};
}
for(const name of Object.keys(cases)){
    const {m,has}=decode(name),{ref,project}=provenance(name,m);
    for(const [i,c] of ref.entries()){
        assert.ok(has(114+(i%2)*1130,195+Math.floor(i/2)*72,colors[i],18),"legend sample not rasterized");
        for(const [bucket] of c.gaps)assert.ok(has(532+(bucket+.5)*1758/m.bucket_count,1144+i*24,colors[i],4),"gap lane not rasterized");
        if(c.markers.length){
            const j=name==="numeric"?(i===0?1:c.markers.length-2):128;
            const [x,y]=project(c.markers[j]);
            assert.ok(has(x,y,colors[i],10),"CLI-projected sample position not rasterized for "+name+" channel "+i);
        }
    }
    if(name==="empty")assert.ok(colors.slice(0,2).every(c=>!has(1411,750,c,32)),"fictional zero trace in an empty figure");
}
assert.equal(vectors.numeric.meta.markers.length,14);
assert.equal(vectors.boundary.meta.markers.length,2048);
console.log("PASS overlay independent SVG + decoded PNG: 3 + 3 figures; "+markers+" exact CLI markers, "+lines+" valid segments, "+gaps+
    " channel-specific gap bins; colored plot/legend pixels, exact coincident statuses, empty UTC and 2048 cap.");

