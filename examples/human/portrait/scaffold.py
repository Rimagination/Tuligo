"""Yan calibrated head scaffold. XYZ in mm, +Z points out of the face.
Based on Google MediaPipe canonical face topology (Apache-2.0).
"""
import json, zlib, struct
from pathlib import Path
import numpy as np
from scipy.interpolate import CubicSpline
from scipy.spatial import cKDTree
from math import sin,cos,pi

def norm(v):
    return v/np.maximum(1.e-9,np.linalg.norm(v,axis=-1,keepdims=True))
def smooth(x):
    t=np.clip(x,0,1)
    return t*t*(3-2*t)
def gauss(x,y,cx,cy,sx,sy):
    return np.exp(-((x-cx)/sx)**2-((y-cy)/sy)**2)
def lin(hex):
    return np.power(np.array(list(bytes.fromhex(hex)))/255.,2.2).tolist()
def color(hex):
    return np.array(list(bytes.fromhex(hex)),float)
def glb_image(pixels):
    # Lossless glTF material lookup table (sRGB).
    def chunk(name,d):
        return struct.pack('>I',len(d))+name+d+struct.pack('>I',zlib.crc32(name+d))
    h,w,_=pixels.shape
    buf=np.clip(pixels+.5,0,255).astype('uint8')
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b''.join(b'\0'+row.tobytes() for row in buf),6))+chunk(b'IEND',b'')
def mix(a,b,amt):
    return a+(np.array(b)-a)*np.clip(amt,0,1)[...,None]
def coords(n):
    v,u=np.mgrid[:n,:n].astype('f')/n
    return u,v
def back_tint():
    u,v=coords(512)
    c=mix(color('1d3140'),color('8d9baf'),np.exp(-((u-.56)/.16)**2-((v-.48)/.21)**2))
    return c
palette={
    'Portrait':('fff9fc',1,0,'Skin'), 'WarmClay':('d7bfaa',.72,0,None),
    'Hair':('15141a',.68,0,None), 'Ivory':('ebedf1',.63,0,None),
    'Background':('ffffff',.9,0,back_tint),
}
def normals(p,f):
    n=np.zeros_like(p)
    a,b,c=p[f].transpose(1,0,2)
    h=np.cross(b-a,c-a)
    for i in range(3):np.add.at(n,f[:,i],h)
    return norm(n)

def tangents(p,n,uv,f):
    # A shared orthogonal frame for tangent-space maps and the glTF
    # anisotropy angle. Positive texture V follows each combed guide.
    i,j,k=f.T
    a,b=uv[j]-uv[i],uv[k]-uv[i]
    u,v=p[j]-p[i],p[k]-p[i]
    sign=np.sign(a[:,0]*b[:,1]-b[:,0]*a[:,1])[:,None]
    du=(u*b[:,1:]-v*a[:,1:])*sign
    dv=(v*a[:,:1]-u*b[:,:1])*sign
    t=np.zeros_like(p)
    s=np.zeros_like(p)
    for ix in (i,j,k):
        np.add.at(t,ix,du)
        np.add.at(s,ix,dv)
    t-=n*np.sum(n*t,axis=1,keepdims=True)
    bad=np.linalg.norm(t,axis=1)<1e-9
    t[bad]=np.cross(n[bad],np.eye(3)[np.argmin(abs(n[bad]),axis=1)])
    t=norm(t)
    return np.column_stack([t,np.where(np.sum(np.cross(n,t)*s,axis=1)<0,-1.,1.)])

class Scene:
    def __init__(self):
        self.by={}
    def add(self,name,mat,p,f,uv=None,normal=None):
        p=np.asarray(p,float).reshape(-1,3);f=np.array(f,int).reshape(-1,3)
        if uv is None:uv=np.zeros((len(p),2))
        if normal is None:normal=normals(p,f)
        assert np.isfinite(p).all() and np.isfinite(normal).all()
        self.by.setdefault((name,mat),[]).append((p,f,np.asarray(uv).reshape(-1,2),normal))
    def save(self,path,maps):
        b=bytearray()
        j=dict(asset=dict(version='2.0',generator='Tuligo Human / Yan'),scene=0,scenes=[dict(nodes=[])],nodes=[],meshes=[],bufferViews=[],accessors=[],materials=[],images=[],textures=[])
        ids={}
        images={}
        def texture(key):
            if key not in images:
                data=glb_image(key()) if callable(key) else maps[key]
                ix=len(j['textures'])
                j['textures'].append(dict(source=ix))
                j['images'].append(dict(name=key.__name__ if callable(key) else key,
                    mimeType='image/png',bufferView=view(data)))
                images[key]=ix
            return dict(index=images[key])
        def view(d):
            v=dict(buffer=0,byteOffset=len(b),byteLength=len(d));b.extend(d);b.extend(b'\0'*(-len(b)%4))
            j['bufferViews'].append(v)
            return len(j['bufferViews'])-1
        def acc(a,typ,idx=False,extent=False):
            a=np.asarray(a,dtype='<u4' if idx else '<f4')
            v=dict(bufferView=view(a.tobytes()),componentType=5125 if idx else 5126,count=len(a),type=typ)
            if extent:v.update(min=a.min(0).tolist(),max=a.max(0).tolist())
            j['accessors'].append(v)
            return len(j['accessors'])-1
        mesh=None
        for (name,mat),entries in self.by.items():
            if mat not in ids:
                col,r,m,tex=palette[mat]
                spec=dict(baseColorFactor=lin(col)+[1],roughnessFactor=r,metallicFactor=m)
                if tex:spec['baseColorTexture']=texture(tex)
                ids[mat]=len(j['materials'])
                material=dict(name=mat,pbrMetallicRoughness=spec,doubleSided=True)
                if mat=='Portrait':
                    material['normalTexture']=texture('SkinNormal')
                    spec['metallicRoughnessTexture']=texture('SkinMR')
                if mat in ('Strands','Roots','Locks'):
                    material['normalTexture']=texture('FiberNormal')
                    material['alphaMode']='BLEND'
                    material['extensions']={'KHR_materials_anisotropy':dict(anisotropyStrength=.78,anisotropyRotation=1.57079633)}
                if mat=='Cornea':
                    spec['baseColorFactor'][3]=.08
                    material['alphaMode']='BLEND'
                    material['doubleSided']=False
                j['materials'].append(material)
            vlist,flist,uvlist,nlist=zip(*entries)
            shift=np.cumsum([0]+list(map(len,vlist)))[:-1]
            f=np.concatenate([faces+o for o,faces in zip(shift,flist)])
            p=np.concatenate(vlist);nv=np.concatenate(nlist)
            def conv(a):return a[:,[2,1,0]]*[1,1,-1]
            pos=conv(p)/1000
            attr=dict(POSITION=acc(pos,'VEC3',extent=True),NORMAL=acc(conv(nv),'VEC3'))
            if palette[mat][-1]:
                texcoords=np.concatenate(uvlist)
                attr['TEXCOORD_0']=acc(texcoords,'VEC2')
                if 'normalTexture' in j['materials'][ids[mat]]:
                    frame=tangents(conv(p),conv(nv),texcoords,f)
                    attr['TANGENT']=acc(frame,'VEC4')
            pr=dict(attributes=attr,indices=acc(f.ravel(),'SCALAR',True),material=ids[mat],mode=4,extras=dict(tuligo_smooth=True))
            i=len(j['meshes']);nm=name+'_'+mat
            j['meshes'].append(dict(name=nm,primitives=[pr]))
            j['nodes'].append(dict(name=nm,mesh=i));j['scenes'][0]['nodes'].append(i)
        if any('extensions' in m for m in j['materials']):
            j['extensionsUsed']=['KHR_materials_anisotropy']
        if not j['images']:
            del j['images'],j['textures']
        j['buffers']=[dict(byteLength=len(b))]
        raw=json.dumps(j,separators=(',',':')).encode();raw+=b' '*(-len(raw)%4)
        path.write_bytes(struct.pack('<4sIIII',b'glTF',2,28+len(raw)+len(b),len(raw),0x4e4f534a)+raw+struct.pack('<II',len(b),0x004e4942)+b)

def sheet(n,m):
    a=(np.arange(n-1)[:,None]*m+np.arange(m-1)).ravel()
    return np.column_stack([a,a+m,a+1,a+1,a+m,a+m+1]).reshape(-1,3)
def orb(s,n,mat,c,r,detail=22,uvfunc=None,rot=0,warp=None):
    lng,lat=np.meshgrid(np.linspace(0,2*pi,detail*2,endpoint=False),np.linspace(-pi/2,pi/2,detail+1)[1:-1])
    axes=np.stack([np.cos(lng)*np.cos(lat),np.sin(lat),-np.sin(lng)*np.cos(lat)],axis=-1).reshape(-1,3)
    m=detail*2
    a=np.arange(m*(detail-2));b=a-a%m+(a+1)%m
    f=np.column_stack((a,b,a+m,b,b+m,a+m)).reshape(-1,3)
    k=np.arange(m);h=(k+1)%m;end=len(axes);top=end-m
    f=np.vstack([f,np.column_stack((k,np.full(m,end),h)),np.column_stack((top+k,top+h,np.full(m,end+1)))])
    axes=np.vstack([axes,[0,-1,0],[0,1,0]])
    M=np.array([[cos(rot),sin(rot),0],[-sin(rot),cos(rot),0],[0,0,1]])
    p=(axes*r)@M+c
    uv=None if uvfunc is None else uvfunc(p)
    if warp is None:s.add(n,mat,p,f,uv,norm((axes/r)@M))
    else:s.add(n,mat,warp(p),f,uv)
def curve(pts,num):
    pts=np.array(pts,float)
    if len(pts)==2:return np.linspace(pts[0],pts[1],num)
    return CubicSpline(np.linspace(0,1,len(pts)),pts,bc_type='natural')(np.linspace(0,1,num))
def cord(s,name,mat,pts,r,depth=1,num=24,sides=9,axis=None):
    # Catmull-like centre line, transported section frame and elliptical profile.
    P=curve(pts,num)
    t=norm(np.gradient(P,axis=0))
    guide=np.array([0.,0.,1.] if axis is None else axis)
    U=np.cross(t,guide)
    if np.min(np.linalg.norm(U,axis=1))<.07:
        U[0]=np.cross(t[0],np.eye(3)[np.argmin(abs(t[0]))])
        for i in range(1,len(t)):
            U[i]=norm(U[i-1]-t[i]*np.dot(U[i-1],t[i]))
    U=norm(U);V=np.cross(t,U)
    rad=np.interp(np.linspace(0,1,num),np.linspace(0,1,len(r)),r) if np.ndim(r) else np.full(num,r)
    ang=np.arange(sides)*(2*pi/sides)
    p=P[:,None]+rad[:,None,None]*(np.cos(ang)[None,:,None]*U[:,None]+depth*np.sin(ang)[None,:,None]*V[:,None])
    a=np.arange((num-1)*sides);b=a-a%sides+(a+1)%sides
    f=np.column_stack((a,b,a+sides,b,b+sides,a+sides)).reshape(-1,3)
    v,u=np.mgrid[0:num,0:sides]
    uv=np.stack([u/sides,v/(num-1)],axis=2)
    s.add(name,mat,p,f,uv)

def calibrate(source):
    global F, P, S, dim, pair, border, neutral
    neutral=np.load(source/'skin.npz')['pixels'][:468,:2]
    a=np.load(source/'measurements.npz')
    Q=a['pixels']; dim=a['dimensions']
    obj=(source/'canonical_face_model.obj').read_text().splitlines()
    V=np.array([l.split()[1:4] for l in obj if l.startswith("v ")],float)
    F=np.array([[int(x.split('/')[0])-1 for x in l.split()[1:]] for l in obj if l.startswith("f ")])
    pair=cKDTree(V).query(V*[-1,1,1])[1]
    C=Q[[33,133,362,263]].mean(0)
    raw=(Q[:468]-C)*[1,-1,-1]/5.13
    ex=np.linalg.svd(raw-raw[pair],full_matrices=False)[2][0]
    if ex[0]<0:ex*=-1
    ey=np.array([0,np.cos(.277),np.sin(.277)])
    ez=np.cross(ex,ey);ez/=np.linalg.norm(ez)
    ey=np.cross(ez,ex)
    R=np.column_stack([ex,ey,ez])
    P=raw@R+[0,0,84]
    S=(P+P[pair]*[-1,1,1])*.5
    border=edge_ring(F)
    if list(dim)!=[1086,1448]:
        raise ValueError('Expected the calibrated 1086 × 1448 Yan UV layout')

def edge_ring(f):
    edges=np.concatenate([f[:,[0,1]],f[:,[1,2]],f[:,[2,0]]])
    pairs=set(map(tuple,edges))
    rim={i:j for i,j in pairs if (j,i) not in pairs}
    o=[10]
    while rim[o[-1]]!=10:o.append(rim[o[-1]])
    assert len(o)==len(rim)
    return np.array(o)

def refine(p,f,uv,regions):
    # Loop subdivision with the same linear stencils on geometry and UV.
    val=np.column_stack([p,uv])
    half=np.vstack([f[:,[0,1]],f[:,[1,2]],f[:,[2,0]]])
    unique,idx,count=np.unique(np.sort(half,axis=1),axis=0,return_inverse=True,return_counts=True)
    idx=idx.ravel();assert np.all(count==2)
    nbr=np.vstack([unique,unique[:,::-1]])
    valence=np.bincount(nbr[:,0])
    sums=np.zeros_like(val);np.add.at(sums,nbr[:,0],val[nbr[:,1]])
    beta=np.where(valence==3,.1875,.375/valence)
    old=val+(sums-valence[:,None]*val)*beta[:,None]
    extra=.375*(val[unique[:,0]]+val[unique[:,1]])
    np.add.at(extra,idx,.125*val[f[:,[2,0,1]].T.ravel()])
    ab,bc,ca=(idx+len(val)).reshape(3,-1)
    a,b,c=f.T
    nf=np.vstack([np.column_stack(tri) for tri in [(a,ab,ca),(b,bc,ab),(c,ca,bc),(ab,bc,ca)]])
    v=np.vstack([old,extra])
    return v[:,:3],nf,v[:,3:],np.tile(regions,4)
def skull():
    # Average the two sides in head space. Gently constrain monocular depth in the
    # nose, chin and orbital regions while retaining observed XY and UV detail.
    h=S*.93+P*.07
    x,y,d=h.T;a=abs(x)
    g=lambda *r:gauss(a,y,*r)
    h[:,2]-=9*g(0,-28,15,34)+5.2*g(0,16,24,30)+5.6*g(0,-65,28,26)
    h[:,2]-=4.2*g(23,16,32,12)
    h[:,2]-=2.8*g(0,20,17,14)+1.8*g(31,0,15,9)
    h[:,2]+=6.8*g(0,-109,35,19)+2.4*g(31,2,14,6)
    h[:,2]-=1.35*g(0,-70,18,2.3)
    # An extra ring above the detected forehead and behind each temple, then
    # extend over the cranium and under the jaw. Same number of vertices per ring.
    def belt(l):
        a=np.array(l,float)
        return np.vstack([a,a[-2:0:-1]*[-1,1,1]])
    r1=belt([[0,78,95],[-20,78,92],[-43,73,84],[-57,65,71],[-69,51,54],[-74,33,38],[-74,17,22],[-74,-1,11],[-72,-18,5],[-69,-33,4],[-65,-49,5],[-59,-65,10],[-54,-78,19],[-47,-89,32],[-39,-98,43],[-32,-105,51],[-25,-111,58],[-13,-116,62],[0,-118,64]])
    r2=belt([[0,114,71],[-24,113,68],[-46,105,55],[-63,90,42],[-75,68,23],[-79,44,9],[-79,21,-5],[-77,1,-14],[-73,-16,-19],[-67,-33,-20],[-60,-49,-19],[-57,-63,-12],[-51,-76,-3],[-44,-84,9],[-35,-92,18],[-27,-97,28],[-20,-102,32],[-11,-107,37],[0,-109,38]])
    r3=belt([[0,138,25],[-29,134,20],[-45,124,11],[-64,107,-5],[-74,82,-17],[-79,51,-27],[-78,29,-41],[-74,8,-48],[-68,-13,-48],[-57,-33,-48],[-51,-46,-45],[-46,-58,-36],[-42,-67,-31],[-37,-74,-27],[-31,-79,-22],[-25,-84,-17],[-17,-88,-14],[-9,-91,-11],[0,-93,-9]])
    th=np.arange(36)*pi/18
    def arc(w,h,d):
        return np.column_stack([-w*np.sin(th),23+h*np.cos(th),np.full_like(th,d)])
    rings=[r1,r2,r3,arc(70,108,-65),arc(52,80,-94),arc(24,39,-108)]

    # Neck is grown from a submandibular opening in the cranium, not
    # intersecting primitives. Its entire surface has the same skin material.
    q=neutral.copy()
    uv1=q[border].copy()
    uv1[:7,1]-=[110,111,125,108,87,49,20]
    uv1[30:,1]-=[20,49,87,108,125,111]
    uv1[7:30,0]=546+(uv1[7:30,0]-546)*.95
    uv1[12:25,1]-=16
    uv2=uv1.copy()
    uv2[:7,1]=79;uv2[30:,1]=79
    uv2[7:30,0]=546+(uv2[7:30,0]-546)*.91
    uv2[11:26,1]-=18
    for uu in (uv1,uv2,q):
        xx,yy=uu.T
        xx[:]=546+(xx-546)*(1-.071*smooth((np.abs(xx-546)-275)/75)*smooth((yy-418)/106))
    # Preserve real fine roots on the forehead and sideburns. Let the comb
    # surface emerge only from inside the dark hair area of the reference.
    uv1[:11]=[[545,99],[439,83],[332,86],[221,105],[162,191],[146,285],[151,374],[163,471],[180,558],[199,614],[224,698]]
    uv2[:11]=[[545,47],[446,57],[324,70],[213,96],[139,178],[119,258],[118,360],[144,449],[163,525],[190,608],[218,674]]
    for i in range(1,11):
        for arr in (uv1,uv2):arr[36-i]=[1086-arr[i,0],arr[i,1]]
    p=np.vstack([h,*rings,[0,23,-113]])
    uv=np.vstack([q,uv1,uv2,*[uv2 for _ in range(4)],[720,324]])/dim
    prev=border;faces=[F]
    lid=np.array([33,7,163,144,145,153,154,155,133,173,157,158,159,160,161,246])
    eye=np.isin(F,np.r_[lid,pair[lid]]).all(axis=1)
    groups=[np.where(eye,3,0)]
    for k in range(len(rings)):
        nxt=468+36*k+np.arange(36)
        a=prev;b=np.roll(prev,-1);c=nxt;d=np.roll(nxt,-1)
        keep=np.ones(len(a),bool)
        if k in (2,3):keep[13:23]=False
        faces.extend([np.column_stack([b,a,c])[keep],np.column_stack([b,c,d])[keep]])
        group=np.zeros(36,int)
        if k>=1:
            group[:]=1
            group[:7]=2;group[28:]=2
            if k==1:group[:12]=0;group[24:]=0
        groups.extend([group[keep],group[keep]])
        prev=nxt
    faces.append(np.column_stack([np.roll(prev,-1),prev,np.full(36,len(p)-1)]))
    groups.append(np.full(36,2))
    edge=np.r_[504+np.arange(13,24),540+23,576+np.arange(23,12,-1),540+13]
    # Remove nine vertices interior to the opening before applying Loop.
    th=np.r_[np.linspace(-1.22,1.22,11),1.64,np.linspace(2.03,2*pi-2.03,11),2*pi-1.64]
    for k,(yy,rx,rz,cz) in enumerate([(-111,45,47,-9),(-127,46,47,-8),(-149,48,49,-6),(-171,60,58,-4),(-196,88,64,-5),(-236,112,73,-12)]):
        x=rx*np.sin(th);d=cz+rz*np.cos(th)
        y=np.full_like(x,yy)-np.maximum(np.cos(th),0)*7
        y+=np.minimum(1,3-k if k<3 else 0)*(-np.cos(th)+1)*7
        row=np.column_stack([x,y,d])
        if k<3:
            row[:,2]+=np.exp(-((abs(x)-30+k*4)/9)**2)*np.maximum(.0,np.cos(th))*4
        if k==0:row=.37*p[edge]+.63*row
        nxt=len(p)+np.arange(len(th))
        p=np.vstack([p,row])
        uv=np.vstack([uv,np.zeros((len(th),2))])
        b=np.roll(edge,-1);d=np.roll(nxt,-1)
        faces.extend([np.column_stack([b,edge,nxt]),np.column_stack([b,nxt,d])])
        groups.extend([np.ones(len(th),int)]*2);edge=nxt
    faces.append(np.column_stack([np.roll(edge,-1),edge,np.full(len(edge),len(p))]))
    groups.append(np.ones(len(th),int))
    p=np.vstack([p,[0,-251,-15]]);uv=np.vstack([uv,[.5,.87]])
    ids,fi=np.unique(np.vstack(faces),return_inverse=True)
    p=p[ids];uv=uv[ids];f=fi.reshape(-1,3);regions=np.concatenate(groups)
    for _ in range(3):p,f,uv,regions=refine(p,f,uv,regions)
    X,Y=(uv*dim).T
    xx,yy,dd=p.T
    front=smooth((dd-66)/16)
    # Distinct curved cornea, upper/lower lid margins and recessed tear trough.
    dx=abs(X-545)
    u=(dx-167)/85
    y=Y-514+u*10
    region=np.exp(-(u/.966)**8)
    upper=-23*(1-u*u);lower=19*(1-u*u)
    dep=region*(2.7*np.exp(-((y+2)/25)**2-(u/.84)**2)
               +1.67*np.exp(-((y-upper+4)/6.1)**2)
               -1.55*np.exp(-((y-upper+14)/7.6)**2)
               +1.14*np.exp(-((y-lower-2)/6)**2)
               -.96*np.exp(-((y-lower-12)/11)**2))
    dep-=1.9*gauss(dx,Y,53,761,15,7)
    dep+=1.1*gauss(dx,Y,70,742,16,22)-.97*gauss(dx,Y,90,744,7,19)
    dep+=.73*gauss(dx,Y,0,745,39,19)-1.7*gauss(dx,Y,0,801,13,29)
    lip=(X-544)/127;v=Y-(885+4*np.exp(-(lip/.17)**2)-3*lip**2)
    dep+=np.exp(-lip**4)*(1.8*np.exp(-((v+18)/13)**2)+2.7*np.exp(-((v-24)/19)**2)
                          -2.05*np.exp(-(v/6)**2)-1.04*np.exp(-((v-72)/15)**2))
    dep-=1.68*gauss(dx,Y,126,883,14,11)
    p[:,2]+=front*dep
    print("head and neck",len(p),len(f),"Euler",len(p)-len(f)//2)
    return p,f,uv,regions


def ear(s,sg,clay):
    # Shell of the auricle in local anatomical axes. Use the visible ear
    # as the UV reference for both sides. Helix, scapha, antihelix and bowl.
    t=np.arange(64)*pi/32
    xf=np.array([.6,0,-.8]);zf=np.array([.8,0,.6])
    rings=[(.015,-8),(.52,-6),(.91,-3),(1,0),(.95,2.7),(.83,4.5),(.75,2.3),(.69,.04),(.55,2.6),(.44,3),(.39,.8),(.16,-.5),(.015,-.5)]
    vv=[];tex=[]
    for r,z in rings:
        h=29.0*np.sin(t)*r
        b=15.9*r*np.cos(t)*(1+h*.007)+.15*h
        dz=z+2.1*np.exp(-((h+19)/8)**2)+1.5*np.cos(t)*r
        p=[76,-23,-5]+b[:,None]*xf+dz[:,None]*zf
        p[:,1]+=h
        vv.append(p*[sg,1,1])
        tex.append(np.column_stack([np.clip(948+3.0*b,893,997),583-4.01*h+.73*b])/dim)
    a=np.arange(64*(len(vv)-1));b=a-a%64+(a+1)%64
    f=np.column_stack([a,b,b+64,a,b+64,a+64]).reshape(-1,3)
    # Close the two tiny polar rings.
    a=np.arange(1,63);b=64*(len(vv)-1)
    f=np.vstack([f,np.column_stack([a*0,a+1,a]),np.column_stack([a*0+b,b+a,b+a+1])])
    if sg==-1:f=f[:,::-1]
    s.add('Auricle','WarmClay' if clay else 'Portrait',vv,f,tex)
def torso(s,clay=False):
    if clay:return
    orb(s,'Robe','Ivory',[0,-241,-5],[208,79,85],30)
    for sg in [-1,1]:
        orb(s,'Robe','Ivory',[sg*104,-211,-37],[117,66,80],26,rot=-sg*.32)
        # Broad overlapping silk panels with a rolled hem.
        trace=curve([(21,-139,-65),(43,-126,-38),(50,-124,2),(46,-133,33),(30,-156,52),(-4,-194,70),(-52,-238,86),(-87,-275,81)],52)
        def strip(dx,depth,width,mat):
            surface=[]
            for i in range(16):
                a=i/15
                u=dx+a*width
                path=trace.copy()
                path[:,0]=sg*(path[:,0]+u)
                path[:,1]+=u*(-.24)-3.*a**3-.008*max(0,u-20)**2
                path[:,2]+=depth+2.8*sin(a*pi)-2*sg-1.4*(a-.5)**2
                surface.append(path)
            f=sheet(len(surface),len(trace))
            s.add('Hanfu',mat,surface,f if sg<0 else f[:,::-1])
            cord(s,'Hem',mat,surface[0],1.6,.86,52,12)
        strip(-2,0,35,'Ivory')
        strip(14,2,23,'Mist')
        strip(17,4,38,'Ivory')
        strip(47,2,39,'Mist')
        orb(s,'Robe','Ivory',[sg*63,-202,-28],[59,68,65],24,rot=sg*.37)
def extras(s,clay):
    for sg in [-1,1]: ear(s,sg,clay)
    torso(s,clay)
    if not clay:groom(s)
palette.update({'Mist':('cdd5df',.67,0,None),'Silver':('b9c4ce',.52,.43,None)})

palette.update({'Strands':('ffffff',.51,0,'Cards'),'Down':('12131a',.81,0,None),
                'Filaments':('252531',.73,.03,None),'Rim':('434454',.68,.06,None)})
def groom(s):
    rng=np.random.default_rng(518)
    def sample_paths(guide,u,t):
        # Paired sampling on a smooth guide surface. One guide family per part.
        x=u*(len(guide)-1);y=t*(guide.shape[1]-1)
        i=np.minimum(np.floor(x).astype(int),len(guide)-2)
        j=np.minimum(np.floor(y).astype(int),guide.shape[1]-2)
        du=(x-i)[...,None];dv=(y-j)[...,None]
        return ((1-du)*((1-dv)*guide[i,j]+dv*guide[i,j+1])
               +du*((1-dv)*guide[i+1,j]+dv*guide[i+1,j+1]))
    def surface(ctrl,nu,nt):
        p=np.array(ctrl,float)
        a=CubicSpline(np.linspace(0,1,p.shape[0]),p,axis=0,bc_type='natural')(np.linspace(0,1,nu))
        return CubicSpline(np.linspace(0,1,p.shape[1]),a,axis=1,bc_type='natural')(np.linspace(0,1,nt))
    def wisp(path,r=.065,mat='Filaments',name='Loose_strands'):
        p=np.asarray(path,float)
        if len(p)>=30:
            p=p[np.linspace(0,len(p)-1,int(len(p)*.72)).round().astype(int)]
        along=norm(np.gradient(p,axis=0))
        L=norm(np.cross(along,np.array([.02,.013,1.])))
        B=np.cross(along,L)
        f=np.linspace(0,1,len(p))
        width=(r*(.01+np.sin(f*pi)**.55))[...,None]
        # Thin, crossed tapered ribbons retain thickness from the side.
        a=np.stack([p-L*width,p+L*width],axis=1)
        s.add(name,mat,a,sheet(len(p),2))
        if r>.105:
            a=np.stack([p-B*width*.65,p+B*width*.65],axis=1)
            s.add(name,mat,a,sheet(len(p),2))
    def stroke(p,w,depth,sg,root,tip=None,mat='Strands'):
        path=curve(np.array(p)*[sg,1,1],42)
        tangent=norm(np.gradient(path,axis=0))
        side=norm(np.cross(tangent,[0,0,1]))
        out=norm(np.cross(side,tangent))
        u,t=np.meshgrid(np.linspace(-1,1,5),np.linspace(0,1,len(path)),indexing='ij')
        radius=np.interp(t,np.linspace(0,1,len(w)),w)
        pos=path[None,:,:]+radius[...,None]*(side[None]*u[...,None]+depth*out[None]*(1-u*u)[...,None])
        uv=np.stack([(int(root*8)+.5+.49*u)/8,t*.998+.001],-1)
        s.add('Temple',mat,pos,sheet(*u.shape),uv)
        for j in range(8):
            z=rng.uniform(-1,1)
            r=radius[0,:,None]
            q=path+r*(z*side+(1-z*z)*out*depth)
            q+=rng.uniform(-.74,.74)*side*np.sin(t[0]*pi)[:,None]**1.4
            wisp(q,rng.uniform(.04,.113),'Filaments' if j%3 else 'Down')
    def panel(g,sign,part,clumps,hairs,scale=1):
        nu,nt,_=g.shape
        u,t=np.meshgrid(np.linspace(0,1,nu),np.linspace(0,1,nt),indexing='ij')
        normal=norm(np.cross(np.gradient(g,axis=0),np.gradient(g,axis=1)))
        radial=g-[0,36,-14]
        sg=1 if np.median(np.sum(normal*radial,axis=2))>0 else -1
        if part=='Lengths':sg=1 if np.median(normal[:,:,2])>0 else -1
        normal*=sg
        # Large forms are continuous, with broken-up corrugation following growth.
        k=u+.012*np.sin(8*u+5*t+sign)+.008*np.sin(16*u+3*t)
        h=(np.sin(24*k+sign)+.45*np.cos(41*k+7*t)+.26*np.sin(122*k+t))*np.sin(pi*t)**.72
        g=g+h[...,None]*normal*.92
        uv=np.stack([.025+.95*u+.009*np.sin(21*u+7*t),t*.97+.014],-1)
        if part=='Back':
            uv[:,:,1]=.248+.74*t
        tri=sheet(nu,nt)
        s.add(part,'Roots' if part=='Combed' else 'Locks',g,tri if sg==1 else tri[:,::-1],uv)
        def at(a,b,ofs):
            a=np.clip(a,0,1);b=np.clip(b,0,1)
            return sample_paths(g,a,b)+sample_paths(normal,a,b)*np.asarray(ofs)[...,None]
        for j in range(clumps):
            w=rng.uniform(.009,.063)
            x=rng.uniform(.012,.988)
            y=rng.uniform(-.06,.39)
            length=min(1.0-y,rng.uniform(.37,.94))
            bend=rng.normal(0,.025)
            rise=rng.uniform(.6,3.9)*scale
            c,f=np.meshgrid(np.linspace(-1,1,5),np.linspace(0,1,26),indexing='ij')
            v=np.sin(pi*f)**.76
            a=x+bend*np.sin(f*pi)+c*w*(.1+.89*v)+.008*np.sin(9*f+2*x)
            b=y+f*length
            lift=rise*v*(1-.75*c*c)-.67
            pos=at(a,b,lift)
            # sink roots and sides into the parent sheet
            pos-=sample_paths(normal,np.clip(a,0,1),np.clip(b,0,1))*(c**6*1.11)[...,None]
            offset=rng.uniform(.12,.88)
            uv=np.stack([(int(offset*8)+.5+.49*c)/8,f*.998+.001],-1)
            tri=sheet(*c.shape)
            s.add(part,'Strands',pos,tri if sg==1 else tri[:,::-1],uv)
        # Short tapered glints, longer silhouettes and occasional loose hairs.
        f=np.linspace(0,1,30)
        for j in range(hairs):
            mid=rng.uniform(.009,.991)
            start=rng.uniform(0,.45)
            end=rng.uniform(max(start+.21,.52),1)
            a=mid+rng.normal(0,.025)*np.sin(pi*f)+.005*np.sin(f*9+mid*23)
            b=start+f*(end-start)
            off=(rng.uniform(.61,3.5) if j%8 else rng.uniform(3.5,9.3))*np.sin(f*pi)**.78-.72
            path=at(a,b,off)
            mat='Rim' if j%8==0 else ('Down' if j%3 else 'Filaments')
            wisp(path,rng.uniform(.03,.102),mat)
    face=next(v for (n,m),v in s.by.items() if n=='Face')[0][0]
    frontpts=face[(face[:,2]>21)&(face[:,1]>-46)]
    # Foundations are completely behind the outer groom.
    orb(s,'Inner','Down',[0,59,-25],[73,80,82],20)
    orb(s,'Inner','Down',[0,82,-66],[57,48,47],18)
    orb(s,'Inner','Down',[0,-64,-85],[77,164,35],22)
    for sg in [-1,1]:
        crown=[
            [[-2,66,93],[0,83,98],[3,110,85],[1,132,61],[0,149,12],[4,141,-45],[1,116,-92],[0,77,-109]],
            [[17,69,90],[21,86,99],[26,110,85],[28,132,56],[23,147,11],[20,139,-42],[23,114,-87],[12,81,-115]],
            [[36,69,83],[44,81,93],[50,102,81],[54,122,56],[51,138,9],[48,130,-41],[40,108,-87],[28,78,-116]],
            [[49,61,76],[57,72,86],[64,86,78],[70,106,55],[71,118,9],[65,117,-37],[56,103,-81],[39,74,-112]],
            [[57,52,69],[65,63,74],[76,76,65],[82,89,41],[85,102,9],[80,103,-35],[68,93,-71],[47,68,-110]],
            [[62,38,58],[71,46,65],[82,59,54],[89,72,34],[91,79,5],[89,81,-35],[77,73,-71],[52,61,-109]],
            [[65,23,47],[73,30,54],[80,40,46],[91,49,24],[94,57,-3],[92,59,-36],[81,58,-76],[59,49,-108]],
            [[68,7,35],[72,11,43],[80,21,34],[88,26,16],[91,34,-9],[90,35,-40],[80,34,-77],[61,31,-107]],
            [[68,-14,32],[72,-7,35],[76,-1,24],[79,6,7],[81,13,-14],[83,14,-45],[78,13,-78],[64,11,-105]],
            [[69,-29,25],[73,-25,24],[77,-17,20],[78,-6,6],[80,4,-12],[84,-2,-42],[82,-7,-69],[64,-13,-103]]
        ]
        g=surface(crown,85,80)
        g[:,:,0]*=sg
        g[0,:,0]=np.linspace(-3,0,g.shape[1])
        if sg==-1:g[1:,:,1]+=np.sin(np.linspace(0,pi,len(g)-1))[:,None]*2
        # Lower the thickness immediately over the forehead.
        g[:,:,2]-=np.exp(-((g[:,:,1]-87)/18)**2)*smooth((g[:,:,2]-50)/39)*4.1
        # Sink the front edge well inside the head, including the temples.
        # The textured root zone remains visible ahead of the raised hair.
        u,t=np.meshgrid(np.linspace(0,1,len(g)),np.linspace(0,1,g.shape[1]),indexing='ij')
        k=np.exp(-(t/.226)**2)
        g[:,:,2]-=k*(11.2-6*smooth((u-.58)/.32))
        g[:,:,0]-=sg*k*9.6*smooth((u-.36)/.40)
        g[:,:,1]+=k*2.7*np.sin(u*21)
        g[:,:,0]*=.958
        panel(g,sg,'Combed',65,172,.74)


        # Root wisps are anchored to the curved skin, then travel over the
        # hairline into the comb direction. Each small fan has its own length.
        skin=frontpts[frontpts[:,0]*sg>-8]
        tree=cKDTree(skin[:,:2])

        # Tapered transitional locks follow the projected scalp depth.
        # Each begins just beneath the skin, crosses the boundary of the
        # main groom at its own angle, then tapers back into the crown.
        local=np.random.default_rng(811+sg)
        for h in range(199):
            a=local.uniform(.004,.417)
            b=local.uniform(.014,.052)
            tip=sample_paths(g,a,0.)
            tip[0]-=sg*1.5
            tip[1]+=local.uniform(1.0,9.4)+smooth((a-.27)/.14)*5.
            dist,ix=tree.query(tip[:2],k=6)
            tip[2]=np.average(skin[ix,2],weights=1/(dist+.08))
            d=np.array([sg*a*.72,.42,1.-.38*a])
            w=np.array([sg*(1-a*.44),-.81*a,-.53*a])
            end=sample_paths(g,a+b,.39)
            mid=sample_paths(g,a+b*.53,.235)
            t1=tip+d*1.35+(mid-tip)*.29
            t1[2]=tip[2]+local.uniform(-1.14,1.12)
            t1[1]+=local.uniform(-1,2.1)
            mid[2]=max(mid[2],.77*tip[2]+.23*mid[2])
            mid+=d*local.uniform(.98,2.3)
            spine=curve([tip-2*d,t1,mid,end+d*4, sample_paths(g,a+b,.57)-d*3],24)
            across,t=np.meshgrid(np.linspace(-1,1,3),np.linspace(0,1,len(spine)),indexing='ij')
            width=local.uniform(.11,.73)*(.02+np.sin(t*pi)**.77)
            path=spine[None]+(w*across[...,None]+d*(1-across**2)[...,None]*.27)*width[...,None]
            uv=np.stack([(local.integers(0,8)+.5+.49*across)/8,t*.998+.001],-1)
            s.add('Parting','Strands',path,sheet(*t.shape),uv)
        for _ in range(127):
            a=rng.uniform(.006,.759)
            near=sample_paths(g,a,.0)
            root=near.copy()
            root[1]-=rng.uniform(-1,4.2)*(1-.4*a)
            root[0]-=sg*(rng.random()*3.4+.7)*smooth((a-.29)/.52)
            dist,ix=tree.query(root[:2],k=4)
            root[2]=np.average(skin[ix,2],weights=1/(dist+.1))
            reach=rng.uniform(.18,.43)
            strike=rng.uniform(.001,.021)
            target=sample_paths(g,a+strike,.178)
            tangent=sample_paths(g,a+strike,.32)-target
            lift=np.array([sg*a*1.8,1.,2.7])
            for k in range(2):
                delta=rng.normal(0,.62,3)
                p0=root+delta-[0.,0.,rng.uniform(.38,1.52)]
                p1=root+delta*.82+.24*(target-root)+lift*rng.uniform(.41,.98)
                p2=target+.25*delta+lift*.8
                p3=sample_paths(g,a+strike+.002,reach)+lift*rng.uniform(.22,1.05)
                p4=p3+.65*tangent-lift*1.83
                path=curve([p0,p1,p2,p3,p4],23)
                wisp(path,rng.uniform(.017,.054),'Down' if k%3 else 'Filaments','Hairline')
        for j in range(24):
            a=rng.uniform(.03,.96)
            f=np.linspace(0,.73,32)
            q=sample_paths(g,a+.03*np.sin(4*f),f)
            q+=np.array([sg*(2.8+3*a),rng.uniform(3,7),rng.uniform(2,6)])*np.sin(f[:,None]*4.28)
            wisp(q,rng.uniform(.048,.113),'Filaments')
        curtain=[
            [[-5,63,-102],[-5,0,-129],[-5,-76,-124],[-5,-147,-123],[-4,-230,-123],[-5,-302,-114]],
            [[60,72,-92],[72,14,-100],[82,-80,-99],[86,-152,-96],[103,-216,-104],[130,-284,-87]],
            [[82,49,-50],[96,-12,-59],[110,-81,-56],[112,-144,-48],[129,-212,-59],[143,-283,-23]],
            [[80,37,-47],[91,-18,-42],[98,-70,-31],[105,-146,9],[121,-207,9],[134,-291,55]],
            [[72,22,-55],[79,-24,-41],[85,-86,-21],[89,-118,13],[122,-216,32],[147,-288,51]],
            [[61,17,-56],[64,-31,-32],[62,-76,-26],[60,-123,-34],[67,-194,-19],[80,-285,-16]],
            [[40,13,-51],[36,-48,-64],[33,-89,-38],[36,-128,-31],[39,-201,-35],[42,-301,-47]],
            [[-4,8,-48],[-4,-50,-45],[-4,-82,-42],[-4,-139,-39],[-4,-207,-31],[-4,-267,-56]]
        ]
        g=surface(curtain,69,66);g[:,:,0]*=sg
        g[:,:,0]*=1.-.20*smooth((g[:,:,1]+18.)/60.)
        # Keep rear locks behind the robe instead of clipping off the front
        # of the sheet against the two shoulder ellipsoids.
        fall=smooth((-g[:,:,1]-58.)/96.)
        g[:,:,2]-=fall*(76.+.41*g[:,:,2])
        panel(g,sg,'Lengths',27,81,.89)
        # Loosely draped, slightly asymmetric lengths behind and over the shoulder.
        for i in range(12):
            a=local.random()
            x=80+a*23
            bend=local.normal(0,3.6)
            stroke([(65,42,-35),(77+a*13,-14,-41),(x,-61,-24),(x+sg*5,-92,9),
                    (x+sg*4+bend,-131,45),(x+sg*6+bend*2,-191,70),
                    (x+17-bend,-241,84),(x+37+bend,-292,71)],
                   [2.5,3.8,4.,4.6,4.5,3.,2.,.03],.31,sg,local.uniform(.12,.86))
        for i in range(9):
            x=rng.uniform(72,99)
            stroke([(70,28,-37),(80,-20,-42),(x,-61,-22),(x-5,-103,-20),(x+8,-136,-24),(x+11,-188,-44),(x+31,-268,-47)],
                   [2,2.9,2.2,2.1,1.9,1.4,.01],.27,sg,rng.uniform(.1,.89))
        for i in range(4):
            a=rng.uniform(-2,2)
            stroke([(61,54,49),(68+a,31,47),(72+a,11,35),(73+a,-8,22),(71+a,-26+a*4,14)],
                   [2.2,3.8,2.6,1.63,.005],.37,sg,rng.uniform(.1,.9))
        # Fine swept, separated tips cover the ear junction from oblique views.
        for i in range(26):
            a=local.uniform(-4.,2.)
            x=local.uniform(-1.5,2.)
            lock=curve([(52+a,77,78),(65+a,50,71),(71+x,28,56+a),
                        (74+x,10,39+a),(74+x,-6,27+a),(71+x,-31+a*3.,18+a)],32)
            wisp(lock*[sg,1,1],local.uniform(.04,.128),'Down')
        if sg==1:
            for j in range(2):
                a=rng.uniform(-1.6,1.1)
                stroke([(1,125,56),(24,110,84),(44,88,98),(52+a,64,95),(55+a,36,88),(57+a,5,83),(55+a,-27,78),(51+a,-52+9*a,76)],
                    [.54,1.12,.91,.51,.28,.17,.078,.008],.28,sg,rng.uniform(.12,.85))
            for j in range(12):
                a=rng.uniform(-6,5)
                q=curve([(31,105,91),(44+a,78,99),(53+a,45,96),(55+a*1.09,11,91),(56+a,-24,89),(50+a,-60-2*a,87),(40+a*1.3,-74+3.9*a,85)],39)
                wisp(q,rng.uniform(.027,.072),'Down')
        else:
            for j in range(7):
                a=rng.uniform(-5,4)
                path=curve([(25,109,88),(54+a,81,84),(67+a,46,74),(72+a,9,61),(72+1.3*a,-26,55),(65+a,-61+4*a,59)],34)
                wisp(path*[-1,1,1],rng.uniform(.053,.131),'Down')
    # Blend the combed crown into a single curved back layer. The lower
    # silhouette sits farther back than the inner curtain as it crosses silk.
    back=np.array([
        [[0,129,-7],[0,141,-51],[0,120,-98],[0,85,-125],[0,37,-143],[0,-45,-146],[0,-105,-149],[0,-177,-170],[0,-281,-163]],
        [[22,129,-7],[22,138,-47],[21,118,-97],[24,86,-124],[32,38,-140],[39,-47,-141],[41,-103,-147],[42,-181,-169],[54,-289,-163]],
        [[46,109,-8],[47,118,-45],[45,104,-90],[46,78,-116],[57,30,-122],[69,-49,-124],[73,-109,-133],[81,-186,-157],[95,-282,-150]],
        [[57,90,-9],[65,94,-38],[63,82,-77],[69,62,-94],[77,13,-94],[96,-45,-93],[103,-98,-100],[116,-174,-135],[138,-284,-129]],
        [[68,56,-8],[76,61,-28],[76,45,-53],[83,27,-64],[92,-12,-66],[109,-62,-64],[115,-115,-82],[129,-184,-115],[150,-272,-93]],
        [[62,31,-11],[71,22,-22],[76,9,-38],[80,-13,-40],[91,-35,-46],[99,-74,-44],[110,-129,-62],[117,-186,-86],[136,-277,-62]],
    ],float)
    guide=surface(np.concatenate([back[:0:-1]*[-1,1,1],back]),101,76)
    a,b=np.meshgrid(np.linspace(-1,1,101),np.linspace(0,1,76),indexing='ij')
    guide[:,:,0]+=3.3*np.sin(10*a+7*b)*b
    guide[:,:,2]+=4.4*np.cos(18*a+6*b)*b
    panel(guide,1,'Back',55,80,1.35)
