"""Metre-based procedural components and binary glTF writing for Tuligo."""
import json, struct
from collections import defaultdict
from math import *
import numpy as np
from pathlib import Path

palette={}
def paint(name,color,rough=.65,metal=0):
    palette[name]=(color,rough,metal)
    return name
brick=paint('Masonry',[.38,.113,.063])
edge=paint('BrickEdge',[.27,.070,.041])
ivory=paint('Marble',[.74,.692,.597],.52)
recess=paint('StoneShade',[.43,.373,.293])
cap=paint('Limestone',[.62,.568,.49])
pave=paint('Granite',[.367,.332,.293])
trim=paint('Flashings',[.087,.091,.084],.52,.48)
bronze=paint('Bronze',[.071,.055,.041],.39,.62)
gold=paint('WornBronze',[.253,.153,.068],.34,.68)
dark=paint('Shadow',[.009,.012,.013],.78)
glass=paint('Reflective',[.048,.082,.111],.11,.44)
copper=paint('StandingSeam',[.09,.153,.136],.55,.45)
tile=paint('Terracotta',[.294,.081,.042])
terra=paint('TileEdge',[.174,.053,.036])
iron=paint('WroughtIron',[.037,.048,.045],.4,.56)
for i,c in enumerate([.78,.86,.93,1,1.07,1.17,1.23]):
    paint('Patina'+str(i),[.142*c,.239*c,.205*c],.49,.41)

parts=defaultdict(lambda:defaultdict(list))
info={}
def group(name,kind='ArchitecturalDetail',source='component library / estimated profiles',state='assumed'):
    global current
    current=name
    info[name]=dict(aec_id=name,aec_class=kind,aec_source=source,aec_state=state)
def local(a=0,x=0,y=0,z=0):
    global R,O
    c,s=cos(a),sin(a)
    R=np.array([[c,s,0.],[-s,c,0.],[0.,0.,1.]])
    O=np.array([x,y,z])
local()
def reset():
    parts.clear()
    info.clear()
    local()

def add(mat,t):
    parts[current][mat].append(np.asarray(t,dtype=float).reshape(-1,3,3)@R+O)
def quad(mat,a,b,c,d):
    add(mat,[[a,b,c],[a,c,d]])
cube=np.array([[-1,-1,-1],[1,-1,-1],[1,1,-1],[-1,1,-1],[-1,-1,1],[1,-1,1],[1,1,1],[-1,1,1]])*.5
faces=np.array([[0,2,1],[0,3,2],[4,5,6],[4,6,7],[0,1,5],[0,5,4],[1,2,6],[1,6,5],[2,3,7],[2,7,6],[3,0,4],[3,4,7]])
def box(m,x,y,z,w,d,h):
    if min(w,d,h)<=0:raise ValueError(f'Non-positive box in {current}')
    add(m,(cube*[w,d,h]+[x,y,z])[faces])
def beam(m,a,b,width,depth=None):
    p,q=np.array(a),np.array(b)
    u=q-p
    length=np.linalg.norm(u)
    if length<1.e-8:return
    u=u/length
    v=np.cross([0,1,0] if abs(u[1])<.97 else [1,0,0],u)
    v=v/np.linalg.norm(v)
    w=np.cross(u,v)
    add(m, (cube@np.array([u*length,v*width,w*(depth or width)])+(p+q)*.5)[faces])
def prism(m,points,y0,y1):
    # Convex section in XZ, CCW as seen from the south.
    a=np.array([[x,y0,z] for x,z in points])
    if np.cross(a[1]-a[0],a[2]-a[0])[1]>0:a=a[::-1]
    b=a+[0.,y1-y0,0.]
    t=[]
    for i in range(2,len(a)):t.extend([[a[0],a[i-1],a[i]],[b[0],b[i],b[i-1]]])
    for i in range(len(a)):t.extend([[a[i-1],b[i-1],b[i]],[a[i-1],b[i],a[i]]])
    add(m,t)
def strip(m,g):
    a=np.asarray(g)
    p=a[:-1,:-1];q=a[:-1,1:];r=a[1:,1:];s=a[1:,:-1]
    add(m,np.stack((p,q,r,p,r,s),axis=2))
def revolve(m,x,y,profile,n=48,flute=0,axis='Z',z0=0,channels=24):
    a=np.linspace(0,2*pi,n+1)
    levels=np.array(profile)
    r=levels[:,0,None]-flute*np.sin(a*channels/2)**2
    g=np.stack([r*np.cos(a),r*np.sin(a),levels[:,1,None]+a*0],-1)
    if axis=='Y':g=g[:,:,[0,2,1]]*[1,-1,1]
    strip(m,g+[x,y,z0])
def cylinder(m,x,y,z1,z2,r,n=32):
    revolve(m,x,y,[(0,z1),(r,z1),(r,z2),(0,z2)],n)
def ball(m,x,y,z,r,n=20):
    revolve(m,x,y,[(r*cos(a),z+r*sin(a)) for a in np.linspace(-pi/2,pi/2,n//2+1)],n)
def disc(m,x,y,z,r,depth=.05,n=36):
    revolve(m,x,y,[(0,-depth/2),(r,-depth/2),(r,depth/2),(0,depth/2)],n,axis='Y',z0=z)
def arc(m,x,y,z,r0,r1,d,n=36,a0=0,a1=pi):
    def p(a,r):return x+r*cos(a),z+r*sin(a)
    for a in np.linspace(a0,a1,n,endpoint=False):
        b=a+(a1-a0)/n
        prism(m,[p(a,r0),p(a,r1),p(b,r1),p(b,r0)],y-d*.5,y+d*.5)
def export(path,selection=None,*,smooth=(),finish=None,indexed=None,compact=()):
    j={'asset':{'version':'2.0','generator':'Tuligo | Building components'},'scene':0,
       'scenes':[{'nodes':[]}],'nodes':[],'meshes':[],'materials':[],'accessors':[],'bufferViews':[]}
    buf=bytearray()
    def store(a,vec):
        j['bufferViews'].append(dict(buffer=0,byteOffset=len(buf),byteLength=a.nbytes,target=34962 if vec else 34963))
        buf.extend(a.tobytes())
        acc=dict(bufferView=len(j['bufferViews'])-1,componentType=5126 if vec else 5125,
                 count=len(a),type='VEC'+str(a.shape[1]) if vec and a.shape[1]>1 else 'SCALAR')
        if vec:acc.update(min=a.min(axis=0).tolist(),max=a.max(axis=0).tolist())
        j['accessors'].append(acc)
        return len(j['accessors'])-1
    mats={}
    tris=0
    for name,g in parts.items():
        if selection and not selection(name):continue
        prim=[]
        for mat,items in g.items():
            if mat not in mats:
                rgb,rough,metal=palette[mat]
                mats[mat]=len(j['materials'])
                j['materials'].append(dict(name=mat,pbrMetallicRoughness=dict(
                    baseColorFactor=rgb+[1.],roughnessFactor=rough,metallicFactor=metal)))
            net = (indexed or {}).get(name)
            t=net.xyz[net.faces] if net else np.concatenate(items).astype('<f4')
            t=t[:,:,[0,2,1]].copy()
            t[:,:,2]*=-1
            normals=np.cross(t[:,1]-t[:,0],t[:,2]-t[:,0])
            ok=np.linalg.norm(normals,axis=1)>1e-10
            pos=t[ok].reshape(-1,3)
            if not len(pos):continue
            assert np.isfinite(pos).all()
            tris+=len(pos)//3
            if name in smooth:
                if not ok.all():
                    raise ValueError("Degenerate organic face in "+name)
                if net:
                    pos=net.xyz[:,[0,2,1]].copy()
                    pos[:,2]*=-1
                    idx=net.faces
                else:
                    pos,idx=np.unique(pos,axis=0,return_inverse=True)
                idx=idx.reshape(-1).astype('<u4')
                normal=np.zeros_like(pos,dtype=float)
                np.add.at(normal,idx,np.repeat(normals,3,axis=0))
                lengths=np.linalg.norm(normal,axis=1,keepdims=True)
                if (lengths==0).any():
                    raise ValueError("Undefined smooth normal in "+name)
                attrs={'POSITION':store(pos,True),'NORMAL':store((normal/lengths).astype('<f4'),True)}
                if net:
                    attrs['_TULIGO_PART']=store(net.labels[:,None].astype('<f4'),True)
            elif name in compact:
                # Share repeated positions without smoothing the folded faces.
                pos,idx=np.unique(pos,axis=0,return_inverse=True)
                attrs={'POSITION':store(pos,True)}
                idx=idx.reshape(-1).astype('<u4')
            else:
                attrs={'POSITION':store(pos,True)}
                idx=np.arange(len(pos),dtype='<u4')
            primitive=dict(attributes=attrs,indices=store(idx,False),material=mats[mat])
            if name in smooth:
                primitive['extras']={'tuligo_smooth':True}
            prim.append(primitive)
        j['scenes'][0]['nodes'].append(len(j['nodes']))
        j['nodes'].append(dict(name=name,mesh=len(j['meshes']),extras=info[name]))
        j['meshes'].append(dict(name=name,primitives=prim))
    if finish is not None:
        finish(j,buf,store)
    j['buffers']=[dict(byteLength=len(buf))]
    meta=json.dumps(j,separators=(',',':'),ensure_ascii=False).encode()
    meta+=b' '*(-len(meta)%4)
    path.write_bytes(struct.pack('<4sIIII',b'glTF',2,28+len(meta)+len(buf),len(meta),0x4e4f534a)+meta+struct.pack('<I4s',len(buf),b'BIN\0')+buf)
    return dict(nodes=len(j['nodes']),triangles=tris,materials=len(mats),bytes=path.stat().st_size)


