"""Central Park South pilot. Build a removable, georeferenced facade layer.

Source JPEGs are kept intact. Control points use pixel coordinates in 960px-wide
reference views. Correspondences and inferred repeat counts are specific to this block.
"""
from pathlib import Path
from collections import defaultdict
import json, math, struct, time
import numpy as np

ROOT=Path(__file__).resolve().parents[1]/'outputs/geo-midtown'
SOURCE=ROOT/'photo-data'
FILES=['8-hi.jpg','9-hi.jpg','11-hi.jpg']
start=time.perf_counter()
plan=json.loads((ROOT/'midtown-default.json').read_bytes())
w,s,e,n=plan['bounds']
origin=np.array([(w+e)/2,(s+n)/2])
k=1-.0066943799901413165*math.sin(math.radians(origin[1]))**2
scale=6378137*math.pi/180/math.sqrt(k)*np.array([math.cos(math.radians(origin[1])),.9933056200098587/k])
data=json.loads((ROOT/plan['osm']).read_bytes())['elements']
points={r['id']:(np.array([r['lon'],r['lat']])-origin)*scale for r in data if r['type']=='node'}
ways={r['id']:r['nodes'] for r in data if r['type']=='way'}
buildings={}
for tile in (ROOT/'roads').glob('2-*.glb'):
    with tile.open('rb') as f:
        size=struct.unpack_from('<I',f.read(20),12)[0]
        for b in json.loads(f.read(size))['extras']['buildings']:
            buildings[b['osm_id']]=b

batches=defaultdict(lambda:[[],[],[]])
units=np.array([[0,1],[1,1],[1,0],[0,0]],float)
stone=(.51,.46,.385)
dark=(.026,.041,.052)
brass=(.49,.33,.15)

def quad(index,pts,uv=units,tint=(1,1,1)):
    verts,ids,colors=batches[index]
    base=len(verts)
    ids.extend([base,base+1,base+2,base,base+2,base+3])
    verts.extend([(*v,*t) for v,t in zip(pts,uv)])
    colors.extend([tint]*4)

def project(corners):
    # Project the facade's unit square into a street photograph.
    rows=[]
    for (u,v),(a,b) in zip(units,corners):
        rows.extend([[u,v,1,0,0,0,-a*u,-a*v],[0,0,0,u,v,1,-b*u,-b*v]])
    return np.append(np.linalg.solve(rows,np.ravel(corners)),1).reshape(3,3)

class Wall:
    def __init__(self,way,left,right):
        assert left in ways[way] and right in ways[way]
        self.start=points[left]
        v=points[right]-self.start
        self.width=np.linalg.norm(v)
        self.dir=v/self.width
        self.normal=np.array([self.dir[1],-self.dir[0]])
        self.height=buildings[way]['height_m']
        self.base=buildings[way]['base_m']
    def pt(self,x,z,delta=0):
        a,b=self.start+self.dir*x+self.normal*(.09+delta)
        return (a,self.base+z,-b)
    def panel(self,index,x,y,bottom,top,rect,tint=(1,1,1),out=0):
        # (left, top, right, bottom) for head-on photos. Subdivide
        # oblique patches before assigning perspective-correct UVs.
        dims=np.array([960,[540,1280,720][index]])
        if np.ndim(rect)==1:
            u,v,r,b=rect
            corners=np.array([[u,b],[r,b],[r,v],[u,v]])
            uv=corners/dims
            quad(index,[self.pt(a,h,out) for a,h in [(x,bottom),(y,bottom),(y,top),(x,top)]],uv,tint)
        else:
            H=project(rect)
            for i in range(10):
                for j in range(8):
                    grid=(units+[i,j])/[10,8]
                    uv=np.c_[grid,np.ones(4)]@H.T
                    pts=[self.pt(x+(y-x)*u,top-(top-bottom)*v,out) for u,v in grid]
                    quad(index,pts,uv[:,:2]/uv[:,2,None]/dims,tint)
    def band(self,x,y,bottom,top,depth,color=stone,back=-.11):
        p=[self.pt(u,v,d) for d in (depth,back) for u,v in [(x,bottom),(y,bottom),(y,top),(x,top)]]
        for face in [(0,1,2,3),(0,3,7,4),(1,5,6,2),(3,2,6,7),(0,4,5,1)]:
            quad(3,[p[i] for i in face],tint=color)

def hotel(front):
    f=Wall(265147729,2708081551,2708081559) if front else Wall(265147729,2708081559,2708081549)
    w=f.width
    # Two sampled patches above the limestone podium. Upper floors repeat
    # below the existing OSM roof, which has no modeled setbacks here.
    patch=([[243,941],[481,852],[501,334],[266,628]] if front else
           [[484,853],[728,949],[713,579],[503,335]])
    for j in range(3):
        f.panel(1,0,w,21+32*j,53+32*j,patch,(1,.94,.84) if front else (1,1,1))
    f.band(0,w,-1,4.2,.012,(.38,.35,.31))
    bays=13 if front else 11
    span=w/bays
    # The street-facing photograph resolves the first brick courses better
    # than the oblique tower shot. Match openings across the stone cornice.
    for j in range(bays):
        l,r=j*span,(j+1)*span
        for row in range(4):
            u=[221,451,684][(row+2*j)%3]
            v=[.79,.94,.86,.90,1.][(row*3+j*j)%5]
            src=(u-55,25,u+55,117)
            if row==0 and j%2:src=(279,18,391,119)
            f.panel(0,l,r,9+3*row,12+3*row,src,(v,v*.94,v*.89))
        f.panel(0,l,r,4.08,9,(626,124,737,331),out=.035)
        f.panel(0,j*span,(j+1)*span,1.75,4.08,(164,331,276,426),out=.035)
        f.panel(0,l,r,-.03,1.84,(256,426,315,493),out=.04)
        f.panel(0,l+.30*span,l+.715*span,.82,1.83,(199,395,245,427),(.67,.70,.73),out=.07)
        f.band((j+.27)*span,(j+.74)*span,.71,.84,.10)
    if front:
        # Stop above foreground traffic. The doorway, soffit and frames
        # continue below the photographed lintel as low-cost geometry.
        l,r=5*span,8*span
        f.panel(0,l,r,1.82,9,(280,124,623,422),out=.065)
        for center in (w/2-2*span,w/2+2*span):
            f.panel(0,center-1.31,center+1.31,.66,3.27,(620,357,729,425),out=.12)
        f.band(w/2-1.65,w/2+1.65,-.58,2.48,.105,dark)
        f.panel(0,w/2-1.54,w/2+1.54,-.15,2.72,(435,391,471,491),out=.124)
        for offset in (-1.54,-.76,0,.76,1.54):
            f.band(w/2+offset-.035,w/2+offset+.035,-.52,2.40,.16,brass)
        f.band(w/2-2.38,w/2+2.38,3.74,4.02,2.55,(.055,.063,.069))
        f.panel(0,w/2-2.35,w/2+2.35,3.34,4.05,(359,332,547,365),out=2.57)
    f.band(0,w,4.06,4.18,.17)
    f.band(0,w,8.86,9.23,.21)
    f.band(0,w,20.73,21.05,.24)
    f.band(0,w,116.35,117,.22)

def park_lane():
    f=Wall(289539943,2708081538,2708081545)
    w=f.width
    f.band(0,w,-1,2.8,.01,dark)
    f.panel(2,0,w,2.73,20.5,(124,5,843,553),out=.03)
    for i in range(6):
        f.panel(2,0,w,20.5+17.4*i,20.5+17.4*(i+1),(124,4,843,222),out=.03)
    for i in range(6):
        x=min(w-.20,max(.20,(i+.06)*w/5.12))
        f.band(x-.18,x+.18,13.2,125,.24,(.50,.46,.398))
        f.band(x-.23,x+.23,-.6,2.76,.13,(.50,.46,.398))
    for i in [0,1,3,4]:
        l=i*w/5
        f.panel(2,l+.22,l+w/5-.22,.10,2.75,(448,390,521,472),(.65,.72,.78),out=.04)
        f.band(l+.16,l+w/5-.16,2.66,2.84,.08,dark)
        f.band(l+.16,l+w/5-.16,.10,.25,.09,stone)
    f.band(w*.35,w*.65,3.67,4.28,2.6,(.05,.045,.04))
    f.panel(2,w*.35,w*.65,3.68,4.28,(387,502,590,525),out=2.62)
    f.panel(2,w*.395,w*.605,.02,3.53,(412,533,552,623),out=.062)
    for x in (.392,.47,.534,.61):
        f.band(w*x-.04,w*x+.04,-.2,3.5,.12,brass)
    for x in (.095,.29,.71,.905):
        f.band(w*x-.045,w*x+.045,.15,2.74,.097,(.17,.14,.1))
    f.band(0,w,124.5,125,.34)

def neighbours():
    # Only slivers of 40 and 30 are visible beside Park Lane. Use these as
    # material/bay references, not as surveyed full elevations.
    f=Wall(265147736,2708081545,2708081551)
    w=f.width
    f.band(0,w,-1,4,.014,(.33,.325,.30))
    for i in range(11):
        l,r=i*w/11,(i+1)*w/11
        for j in range(18):
            tone=[.66,.86,.75,.69,.81][(i*3+j*j)%5]
            f.panel(2,l,r,4+j*60.2/18,4+(j+1)*60.2/18,(856,165,959,232),tint=(tone,tone,tone*.96))
        f.band(l+.36,r-.38,-.35,3.35,.066,dark)
        f.panel(2,l+.40,r-.42,.22,3.30,(456,385,511,467),(.69,.78,.85),out=.074)
        f.band(l+1.71,l+1.78,-.35,3.35,.09,brass)
    for i in (0,8):
        for j in range(16):
            z=4.05+j*3.34
            l,r=w*(i+.35)/11,w*(i+2.66)/11
            f.band(l,r,z,z+.20,1.46,(.54,.55,.53))
            f.band(l,r,z+.21,z+.85,1.42,(.18,.23,.23),back=1.35)
            f.band(l,r,z+.86,z+.92,1.46,dark,back=1.31)
    f.band(0,w,3.43,4.11,.39)
    f.band(w*.39,w*.61,2.98,3.51,3.32,(.11,.11,.105))
    f=Wall(265147727,2708081527,2708081538)
    w=f.width
    f.band(0,w,-.9,3.5,.008,dark)
    for i in range(4):
        for j in range(4):
            f.panel(2,i*w/4,(i+1)*w/4,3.5+12*j,15.5+12*j,(1,23,112,496))
    f.band(0,w,3.40,3.67,.24)

hotel(True)
hotel(False)
park_lane()
neighbours()

credits="OSM contributors (ODbL). Street photographs by Ajay Suresh via Wikimedia Commons."
doc=dict(asset=dict(version='2.0',generator='Tuligo / Central Park South',copyright=credits),
         scene=0,scenes=[dict(nodes=[0])],nodes=[dict(mesh=0)],meshes=[dict(primitives=[])],
         images=[],textures=[],materials=[],accessors=[],bufferViews=[])
buf=bytearray()
def view(data,target=None):
    buf.extend(b'\0'*(-len(buf)%4))
    item=dict(buffer=0,byteOffset=len(buf),byteLength=len(data))
    if target:item['target']=target
    doc['bufferViews'].append(item)
    buf.extend(data)
    return len(doc['bufferViews'])-1

def accessor(a,dim,position=False):
    index=dim==1
    a=np.array(a,dtype='<u2' if index else '<f4')
    item=dict(bufferView=view(a.tobytes(),34963 if index else 34962),
              componentType=5123 if index else 5126,count=len(a),type='SCALAR' if index else f'VEC{dim}')
    if position:item.update(min=a.min(0).tolist(),max=a.max(0).tolist())
    doc['accessors'].append(item)
    return len(doc['accessors'])-1

for i,name in enumerate(FILES):
    src=json.loads((SOURCE/(name.split('-')[0]+'.json')).read_bytes())
    doc['images'].append(dict(bufferView=view((SOURCE/name).read_bytes()),mimeType='image/jpeg',
        name=src['name'],extras=dict(author="Ajay Suresh",source=src['source'],
        license=src['licenses'][0][1],use="UV projection, partial repetition and shading")))
    doc['textures'].append(dict(source=i))
triangles=0
for i in range(4):
    verts,idx,colors=batches[i]
    v=np.array(verts)
    faces=v[:,:3].reshape(-1,4,3)
    n=np.cross(faces[:,1]-faces[:,0],faces[:,2]-faces[:,0])
    n/=np.linalg.norm(n,axis=1,keepdims=True)
    assert np.isfinite(n).all() and max(idx)<65535
    attrs=dict(POSITION=accessor(v[:,:3],3,True),NORMAL=accessor(np.repeat(n,4,axis=0),3),
               COLOR_0=accessor(np.clip(colors,0,1),3))
    pbr=dict(roughnessFactor=.84,metallicFactor=0.)
    if i<3:
        attrs['TEXCOORD_0']=accessor(v[:,3:],2)
        pbr['baseColorTexture']=dict(index=i)
    doc['materials'].append(dict(pbrMetallicRoughness=pbr,doubleSided=False))
    doc['meshes'][0]['primitives'].append(dict(attributes=attrs,indices=accessor(idx,1),material=i))
    triangles+=len(idx)//3
buf.extend(b'\0'*(-len(buf)%4))
doc['buffers']=[dict(byteLength=len(buf))]
js=json.dumps(doc,separators=(',',':')).encode()
js+=b' '*(-len(js)%4)
out=ROOT/'cps-fronts.glb'
out.write_bytes(struct.pack('<4sIII4s',b'glTF',2,28+len(js)+len(buf),len(js),b'JSON')+js+struct.pack('<I4s',len(buf),b'BIN\0')+buf)
print(json.dumps(dict(bytes=out.stat().st_size,triangles=triangles,build_s=time.perf_counter()-start)))
