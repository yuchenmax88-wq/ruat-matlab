import hashlib,json,pathlib,struct,subprocess,sys
exe,A,B=sys.argv[1:]; a=pathlib.Path(A).read_bytes(); b=pathlib.Path(B).read_bytes()
assert hashlib.sha256(a).hexdigest()=='810270659ab33da84222f56c44743779e03d7e501597953d77a586bb9b2abe3b'
assert hashlib.sha256(b).hexdigest()=='1bea2f34d5080b9a028e560aca615431ae8a228c4163299a6fd2ef14b5df19e6'
def unique(pairs):
 d=dict(pairs); assert len(pairs)==len(d); return d
def run(buf,args=('project-xy','--stdin')):
 return subprocess.run([exe,*args],input=buf,capture_output=True,timeout=10,check=False)
def ok(buf,ex,ey):
 p=run(buf); assert (p.returncode,p.stderr)==(0,b''),(p.returncode,p.stderr); o=json.loads(p.stdout,object_pairs_hook=unique)
 assert o=={'schema':'ruat.fig.xy.bits/1','x_bytes':[17104,17136],'y_bytes':[17192,17224],'pairs':[[f'{x:016x}',f'{y:016x}'] for x,y in zip(ex,ey)]},o
 for axis,k in enumerate(('x_bytes','y_bytes')):
  start,stop=o[k]
  assert len(o['pairs'])*8==stop-start and struct.unpack_from('<4Q',buf,start)==tuple(int(q[axis],16) for q in o['pairs'])
 return p.stdout
x=(0,0x3fd0000000000000,0x3ff0000000000000,0x4008000000000000)
y=(0xc000000000000000,0,0x3ff8000000000000,0x4010000000000000)
assert ok(a,x,y)==ok(a,x,y)
sx=(0x4008000000000000,0x8000000000000000,0x4008000000000000,0xbff0000000000000)
sy=(0,0x8000000000000000,1,0x8000000000000001)
s=bytearray(a); s[17104:17136]=struct.pack('<4Q',*sx); s[17192:17224]=struct.pack('<4Q',*sy); ok(s,sx,sy)
def bad(buf,code,args=('project-xy','--stdin')):
 p=run(buf,args); assert p.returncode==2 and p.stdout==b'' and p.stderr==('P_FIG: '+code+'\n').encode(),(p.returncode,p.stdout[:80],p.stderr)
bad(b,'serialized-callback')
bb=bytearray(b);bb[17680:17688]=struct.pack('<Q',0x7ff8000000000001);bad(bb,'serialized-callback')
bad(bytes((1<<20)+1),'input-size'); bad(b'','bounded-little-endian-level-five-required')
for off,patch,reason in [(17104,struct.pack('<Q',0x7ff0000000000000),'coordinate-domain'),(17192,struct.pack('<Q',0x7ff8000000000001),'coordinate-domain'),(23456,a[21288:21292],'role-identity'),(28720,b'g','unsupported-release-metadata'),(30368,b'\1','alias-pool')]:
 t=bytearray(a); t[off:off+len(patch)]=patch; bad(t,reason)
bad(a,'usage: ruat-fig-r2024b project-xy --stdin < FILE.fig',('import',))
print('13 CLI calls: 3 successes, 10 zero-stdout refusals')
