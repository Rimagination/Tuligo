"""Build the optional Midtown viewer layer from the existing OSM and leaf tiles.
No remote requests or changes to the original 3D Tiles. Coordinates in metres."""
import argparse, json, math, struct, time
from pathlib import Path
from collections import defaultdict
import numpy as np

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('root',type=Path,nargs='?',default=Path('outputs/geo-midtown'))
parser.add_argument('--roads',action='store_true',help='Sample the smooth road variant')
parser.add_argument('--measure',action='store_true',help='Only measure profiles of the exported road mesh')
args=parser.parse_args()
root=args.root
variant='roads' if args.roads else 'shade'
prefix='roads-' if args.roads else ''
start=time.perf_counter()
plan=json.loads((root/f'midtown-{variant}.json').read_text(encoding='utf8'))
west,south,east,north=plan['bounds']
center=np.array([(west+east)/2,(north+south)/2])
lat=math.radians(center[1])
k=1-.0066943799901413165*math.sin(lat)**2
scale=6378137*math.pi/180/math.sqrt(k)*np.array([math.cos(lat),.9933056200098587/k])
extent=scale*np.array([east-west,north-south])/2
source=json.loads((root/plan['osm']).read_bytes())['elements']
nodes={e['id']:((e['lon']-center[0])*scale[0],(e['lat']-center[1])*scale[1]) for e in source if e['type']=='node'}
depth=[]
streets=defaultdict(list)

def collect(path):
    data=path.read_bytes()
    end=20+struct.unpack_from('<I',data,12)[0]
    doc=json.loads(data[20:end])
    def stream(i):
        a=doc['accessors'][i]
        v=doc['bufferViews'][a['bufferView']]
        dim=3 if a['type']=='VEC3' else 1
        return np.frombuffer(data,'<f4' if dim==3 else '<u4',a['count']*dim,
                             end+8+v['byteOffset']).reshape(-1,dim)
    for node in doc['nodes']:
        if node['name'] in ['Water','Park','Pavement','Path','Road paint'] or 'extensions' in node:continue
        prim=doc['meshes'][node['mesh']]['primitives'][0]
        faces=stream(prim['attributes']['POSITION'])[stream(prim['indices']).reshape(-1,3)]
        if node['name']!='Road':
            depth.append(faces)
            continue
        # Index actual road triangles. Sample the rendered surface, including the terrain lift.
        q=faces[:,:,[0,2]]*[1,-1]
        for lo,hi,f,tri in zip(np.floor(q.min(1)/16).astype(int),np.floor(q.max(1)/16).astype(int),faces,q):
            for x in range(lo[0],hi[0]+1):
                for y in range(lo[1],hi[1]+1):
                    streets[x,y].append((tri,f[:,1]))
for path in sorted((root/variant).glob('2-*.glb')):collect(path)
if not streets: raise ValueError(f'No Midtown road triangles in {root/variant}')
def height(x,y):
    for ((a,b),(c,d),(e,f)),h in streets.get((math.floor(x/16),math.floor(y/16)),()):
        det=(c-a)*(f-b)-(d-b)*(e-a)
        if abs(det)<1e-8:continue
        u=((x-a)*(f-b)-(y-b)*(e-a))/det
        v=((y-b)*(c-a)-(x-a)*(d-b))/det
        if u>=-.001 and v>=-.001 and u+v<=1.001:return float(h[0]*(1-u-v)+h[1]*u+h[2]*v)

def measure_profiles():
    """Read back elevations in metres, counting only fully sampled straight segments."""
    center_errors=[]
    edge_errors=[]
    transverse=[]
    section={}
    segments=0
    for e in source:
        t=e.get('tags',{})
        if e['type']!='way' or t.get('highway') not in ('primary','secondary','tertiary','residential'):
            continue
        if 'bridge' in t or 'tunnel' in t or t.get('layer','0')!='0': continue
        pts=[nodes.get(i) for i in e.get('nodes',())]
        for a,b in zip(pts,pts[1:]):
            if a is None or b is None: continue
            d=np.subtract(b,a)
            length=np.linalg.norm(d)
            if length<50 or np.any(np.abs([a,b])>extent-10): continue
            d/=length
            n=np.array([-d[1],d[0]])
            focus=e['id']==5670253 and 221<length<222
            offsets=[-9,0,9] if focus else [-2.5,0,2.5]
            spacing=1 if focus else 5
            stations=np.arange(0,length,spacing)
            z=np.array([[height(*(a+d*s+n*r)) for r in offsets] for s in stations],float)
            if not np.isfinite(z).all(): continue
            k=10//spacing
            sag=np.abs(z[k:-k]-(z[:-2*k]+z[2*k:])*0.5)
            if focus:
                section=dict(way=e['id'],length_m=length,offsets_m=offsets,step_m=spacing,
                    transverse_max_m=np.abs(z[:,2]-z[:,0]).max(),
                    center_sag_max_m=sag[:,1].max(),park_sag_max_m=sag[:,2].max(),
                    center_10m_grade_max=np.abs(z[k:,1]-z[:-k,1]).max()/10,
                    park_60_to_70_m=abs(z[70,2]-z[60,2]),z_m=z.round(5).tolist())
            else:
                segments+=1
                center_errors.extend(sag[:,1])
                edge_errors.extend(sag[:,[0,2]].ravel())
                transverse.extend(np.abs(z[:,2]-z[:,0]))
    assert section and segments
    stats=dict(segments=segments,center_samples=len(center_errors),center_sag_p95_m=np.percentile(center_errors,95),
               side_sag_p95_m=np.percentile(edge_errors,95),transverse_p95_m=np.percentile(transverse,95))
    print(variant,stats,{k:v for k,v in section.items() if k!='z_m'})
    (root/f'{variant}-profile.json').write_text(json.dumps(dict(district=stats,park=section),indent=2),encoding='utf8')

if args.measure:
    measure_profiles()
    raise SystemExit

def box(out,x,y,z,sx,sy,sz,color):
    vertices=[(x+i*sx*.5,y+j*sy*.5,z+k*sz*.5) for i in (-1,1) for j in (-1,1) for k in (-1,1)]
    for side in [(0,1,3,2),(4,6,7,5),(0,4,5,1),(2,3,7,6),(0,2,6,4),(1,5,7,3)]:
        for i in [0,1,2,0,2,3]: out.append((*vertices[side[i]],*color))

def sedan(color):
    faces=[]
    # Body and inset cabin, local forward is +X.
    dark=(.025,.042,.053)
    def ring(y,left,right,r):
        return [(left+.16,y,-r),(right-.21,y,-r),(right,y,-r+.23),(right,y,r-.23),
                (right-.21,y,r),(left+.16,y,r),(left,y,r-.18),(left,y,-r+.18)]
    rings=[ring(.18,-2.18,2.16,.80),ring(.50,-2.27,2.26,.92),ring(.82,-2.19,2.11,.90),
           ring(.86,-1.85,1.41,.877),ring(1.38,-1.06,.61,.705),ring(1.43,-.97,.55,.674)]
    for p,q,tone in zip(rings,rings[1:],[(.054,.062,.07),color,color,dark,color]):
        for i in range(8):
            j=(i+1)%8
            for v in (p[i],q[i],q[j],p[i],q[j],p[j]): faces.append((*v,*tone))
    for j in range(1,7):
        for i in [0,j+1,j]:faces.append((*rings[-1][i],*color))
    for s in [-1,1]:
        box(faces,2.24,.62,.57*s,.09,.14,.39,(1,.91,.68))
        box(faces,-2.25,.61,.55*s,.07,.15,.45,(.62,.016,.01))
        for x in [-1.39,1.41]:
            for i in range(12):
                def point(j,r,z):
                    a=math.pi*j/6
                    return (x+r*math.cos(a),.34+r*math.sin(a),s*z)
                for r,z,c in [(.34,.925,(.013,.014,.015)),(.19,.936,(.25,.26,.26))]:
                    for v in [point(i,r,z),point(i+1,r,z),point(0,0,z)]:faces.append((*v,*c))
                for j,z in [(i,.925),(i,.72),(i+1,.72),(i,.925),(i+1,.72),(i+1,.925)]:
                    faces.append((*point(j,.34,z),.012,.013,.014))
    if color[0]>.85:box(faces,-.22,1.54,0,.32,.22,.73,(.98,.58,.065))
    return faces

def lamp():
    faces=[]
    steel=(.16,.17,.17)
    for y,diam,h in [(.46,.26,.92),(3.8,.13,6.8),(7.37,.11,.42)]: box(faces,0,y,0,diam,h,diam,steel)
    box(faces,0,7.56,-.83,.11,.11,1.75,steel)
    box(faces,0,7.48,-1.82,.36,.19,.87,steel)
    box(faces,0,7.37,-1.84,.30,.05,.79,(.76,.80,.74))
    return faces

models=[sedan(c) for c in [(.92,.44,.012),(.035,.041,.049),(.66,.69,.70),(.13,.18,.24),(.32,.046,.03)]]+[lamp()]
instances=[[] for m in models]
occupied=set()
for e in source:
    tags=e.get('tags',{})
    if e['type']!='way' or tags.get('highway') not in ('primary','secondary','tertiary','residential') or tags.get('tunnel')=='yes' or 'bridge' in tags:continue
    pts=[nodes.get(i) for i in e.get('nodes',())]
    seed=int(e['id'])
    lanes=int(tags['lanes']) if tags.get('lanes','').isdigit() else 2
    if not 1<=lanes<=8:continue
    # Follow the native road and lane marking widths, then check the rendered edge.
    fallback={'primary':14,'secondary':11,'tertiary':9,'residential':7}
    try:
        width=float(tags.get('width','').removesuffix(' m'))
    except ValueError:
        width=lanes*3.3+1 if 'lanes' in tags else fallback[tags['highway']]
    if not 2.4<=width<=40:continue
    one=tags.get('oneway')=='yes'
    for index,(p,q) in enumerate(zip(pts,pts[1:])):
        if p is None or q is None:continue
        dx,dy=q[0]-p[0],q[1]-p[1]
        length=math.hypot(dx,dy)
        if length<14:continue
        dx,dy=dx/length,dy/length
        for kind,gap in [('light',37),('car',31 if lanes>=3 else 48)]:
            for j,d in enumerate(range(7,int(length)-6,gap)):
                rnd=((seed*433+index*913+j*37)*2654435761)&0xffffffff
                if kind=='car' and rnd%5==0:continue
                if kind=='light' and lanes<2:continue
                d+=min(length-6-d,(rnd>>10)%19)
                side=1 if rnd%2 else -1
                if kind=='light':
                    m=5
                    off=side*(width*.5+.84)
                    sign=side
                else:
                    m=[0,1,2,3,1,0,2,4][(rnd>>11)%8]
                    lane=(rnd>>7)%lanes
                    off=(lane-(lanes-1)/2)*width/lanes
                    sign=1 if one or off>=0 else -1
                x,y=p[0]+dx*d+dy*off,p[1]+dy*d-dx*off
                if abs(x)>extent[0]-4 or abs(y)>extent[1]-4:continue
                key=(kind,round(x/6),round(y/6))
                if key in occupied:continue
                if m==5:
                    if height(x,y) is not None:continue
                    h=height(x-dy*side*1.75,y+dx*side*1.75)
                    if h is None:continue
                    h-=.34
                else:
                    h=height(x,y)
                    if h is None or any(height(x+dx*t+dy*b,y+dy*t-dx*b) is None
                                        for t in (-2,2) for b in (-.9,.9)):continue
                occupied.add(key)
                angle=math.atan2(dy*sign,dx*sign)
                instances[m].append(([x,h,-y],[0,math.sin(angle/2),0,math.cos(angle/2)]))

doc=dict(asset=dict(version='2.0',generator='Tuligo Midtown experiment'),extensionsUsed=['EXT_mesh_gpu_instancing'],extensionsRequired=['EXT_mesh_gpu_instancing'],scene=0,scenes=[dict(nodes=[])],nodes=[],meshes=[],materials=[dict(doubleSided=True,pbrMetallicRoughness=dict(metallicFactor=.12,roughnessFactor=.44))],bufferViews=[],accessors=[])
binary=bytearray()
def attr(data,position=False):
    data=np.asarray(data,dtype='<f4')
    i=len(doc['accessors'])
    doc['bufferViews'].append(dict(buffer=0,byteOffset=len(binary),byteLength=data.nbytes,target=34962))
    a=dict(bufferView=i,componentType=5126,type='VEC'+str(data.shape[1]),count=len(data))
    if position:a.update(min=data.min(0).tolist(),max=data.max(0).tolist())
    doc['accessors'].append(a)
    binary.extend(data.tobytes())
    return i

for m,items in zip(models,instances):
    if not items:continue
    v=np.asarray(m,dtype=np.float32)
    tri=v[:,:3].reshape(-1,3,3)
    normal=np.cross(tri[:,1]-tri[:,0],tri[:,2]-tri[:,0])
    normal/=np.linalg.norm(normal,axis=1,keepdims=True)
    attrs=dict(POSITION=attr(v[:,:3],True),NORMAL=attr(np.repeat(normal,3,axis=0)),COLOR_0=attr(v[:,3:]))
    index=len(doc['meshes'])
    doc['meshes'].append(dict(primitives=[dict(attributes=attrs,material=0)]))
    t,r=zip(*items)
    ext=dict(EXT_mesh_gpu_instancing=dict(attributes=dict(TRANSLATION=attr(t),ROTATION=attr(r))))
    doc['nodes'].append(dict(mesh=index,extensions=ext))
    doc['scenes'][0]['nodes'].append(index)
doc['buffers']=[dict(byteLength=len(binary))]
data=json.dumps(doc,separators=(',',':')).encode()
data+=b' '*(-len(data)%4)
(root/f'{prefix}street-kit.glb').write_bytes(struct.pack('<4sIII4s',b'glTF',2,28+len(data)+len(binary),len(data),b'JSON')+data+struct.pack('<I4s',len(binary),b'BIN\0')+binary)
# Compact static caster triangles, 1/16 metre precision. Reused for all camera angles.
np.rint(np.concatenate(depth)*16).astype('<i2').tofile(root/f'{prefix}district-depth.bin')
print(dict(seconds=round(time.perf_counter()-start,3),cars=sum(map(len,instances[:-1])),lights=len(instances[-1]),triangles=sum(map(len,depth))))
