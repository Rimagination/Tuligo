"""Fit independent anterior and posterior eye surfaces to the two open eyelid loops."""
import numpy as np
from scipy.spatial import cKDTree
from scipy.ndimage import gaussian_filter1d
import scaffold as g

g.palette.update({
    'Iris':('ffffff',.53,0,'Iris'),
    'Pupil':('130f17',.55,0,None), 'Cornea':('ffffff',.045,0,None),
    'Margin':('b77470',.42,0,None), 'Liner':('522e2d',.54,0,None),
    'Lash':('24191d',.54,0,None)
})

RADIUS=18.7
IRIS=6.06
PUPIL=2.62
DEPTH=70.14
LIMBUS=DEPTH+np.sqrt(RADIUS**2-IRIS**2)
CORNEA=9.6

def sclera():
    # Limbus, conjunctiva and static contact occlusion in local ocular UVs.
    u,v=g.coords(512)
    x,y=(u-.5)*40,(v-.5)*40
    a=(x-.52)/14.15
    upper=1.25+1.31*a+5.15*np.maximum(0,1-a*a)**.77
    lower=1.25+1.31*a-3.44*np.maximum(0,1-a*a)**.77
    r=np.hypot(x,y)
    contact=.44+.56*g.smooth((upper-y-3.49)/5.4)
    contact*=.74+.26*g.smooth((y+3.49-lower)/1.82)
    corner=g.smooth((abs(x)-8.7)/5.8)
    tint=g.mix(g.color('cdb9b6'),g.color('9c5350'),corner)
    return tint*(contact*(.67+.33*g.smooth((r-IRIS)/1.08)))[...,None]

g.palette['Sclera']=('ffffff',.33,0,sclera)

def front(r):
    globe=DEPTH+np.sqrt(np.maximum(0,RADIUS**2-r**2))
    dome=LIMBUS+np.sqrt(np.maximum(0,CORNEA**2-r**2))-np.sqrt(CORNEA**2-IRIS**2)
    return np.where(r<IRIS,dome,globe)

def eye_boundary(f):
    edges=np.sort(np.vstack([f[:,[0,1]],f[:,[1,2]],f[:,[2,0]]]),axis=1)
    pairs,count=np.unique(edges,axis=0,return_counts=True)
    return np.unique(pairs[count==1])

def disk(s,name,mat,center,rad,z):
    # Shared polar rings, including a single central vertex at each pole.
    m=92
    angle=np.arange(m)*np.pi*2/m
    pts=[]; faces=[]
    for i,(r,d) in enumerate(zip(rad,z)):
        offset=len(pts)
        if abs(r)<1e-6:
            pts.append([0.,0.,d])
        else:
            pts.extend(np.column_stack((r*np.cos(angle),r*np.sin(angle),np.full(m,d))))
        if i:
            a=np.arange(m)
            b=(a+1)%m
            if offset==1:
                faces.append(np.column_stack([a*0,a+1,b+1]))
            elif len(pts)==offset+1:
                faces.append(np.column_stack([offset-m+a,offset+a*0,offset-m+b]))
            else:
                faces.extend([np.column_stack(t) for t in [
                    (offset-m+a,offset+a,offset+b),(offset-m+a,offset+b,offset-m+b)]])
    p=np.array(pts)
    tex=.5+p[:,:2]/(IRIS*2)
    if mat=='Sclera':
        tex=.5+p[:,:2]*[np.sign(center[0]),1]/40
    s.add(name,mat,p+center,np.vstack(faces),tex)

def fit(s,p,f,uv,groups):
    cut=eye_boundary(f[groups==3])
    for side in [-1,1]:
        prefix='L' if side<0 else 'R'
        rim=cut[p[cut,0]*side>0]
        assert len(rim)==128
        center=np.array([side*31.48,3.49,0.])
        # Relax the measured lower lid along its curve, carrying the nearby
        # skin with it. Use the extrema as the two corners on each side.
        rim=rim[np.argsort(np.arctan2(p[rim,1]-1.6,(p[rim,0]-side*32.)*side))]
        rim=np.roll(rim,-np.argmin(side*p[rim,0]))
        upper=np.arange(len(rim))>np.argmax(side*p[rim,0])
        b=p[rim].copy()
        xx=b[:,0]*side
        a=2*(xx-xx.min())/np.ptp(xx)-1
        bell=np.maximum(0,1.-a*a)**.77
        yy=1.25+1.31*a+bell*np.where(upper,5.15,-3.44)
        b[:,1]=.84*yy+.16*b[:,1]
        b=gaussian_filter1d(b,1.48,axis=0,mode='wrap')
        delta=b-p[rim]
        dist,idx=cKDTree(p[rim]).query(p,k=5)
        w=1/(dist**2+.015)
        flow=(delta[idx]*w[...,None]).sum(axis=1)/w.sum(axis=1)[:,None]
        p+=flow*np.exp(-(dist[:,0:1]/3.5)**2)
        p[rim]=b
        v=p-center
        # Skin outside the aperture has to clear the front of the globe even
        # at the upper and lower lid. Preserve the tear trough and brow.
        r=np.linalg.norm(v[:,:2],axis=1)
        q=(r<RADIUS)&(p[:,2]>62.)
        gap=front(r[q])+.55-p[q,2]
        p[q,2]+=0.5*(gap+np.sqrt(gap*gap+.09))
        # Match the UV edge with the pigmented lid instead of the old iris.
        mids=np.array([side*32.,1.25])
        b=p[rim]
        top=upper
        dist,near=cKDTree(b).query(p)
        weight=np.exp(-(dist/3.8)**2)
        bias=gaussian_filter1d(np.where(top,-4.8,3.8),2.,mode='wrap')
        uv[:,1]+=weight*bias[near]/g.dim[1]
        # A smooth, closed strip in cross section curls inward. The last row
        # ends within the eyeball, including at both canthi.
        inward=g.norm(np.c_[mids-b[:,:2],np.zeros(len(b))]*[.14,1,0])
        outer=b+.19*inward
        outer[:,2]+=.055
        inner=b+.31*inward
        deep=b+.26*inward
        inner[:,2]=np.minimum(b[:,2]-.08,front(np.linalg.norm((inner-center)[:,:2],axis=1))+.26)
        deep[:,2]=front(np.linalg.norm((deep-center)[:,:2],axis=1))-.31
        rows=np.stack((b,outer,inner,deep),axis=1)
        a=np.arange(len(b)); k=(a+1)%len(b)
        for upper,material in [(True,'Liner'),(False,'Margin')]:
            faces=[]
            for j in range(3):
                i0=a[top==upper]*4+j
                i1=k[top==upper]*4+j
                faces.extend([np.column_stack(t) for t in [(i0,i1,i0+1),(i0+1,i1,i1+1)]])
            tri=np.vstack(faces)
            ids,idx=np.unique(tri,return_inverse=True)
            s.add(prefix+'_Lid',material,rows.reshape(-1,3)[ids],idx.reshape(-1,3))
        # A hairline row of swept lashes, each with its own taper.
        rng=np.random.default_rng(101+side)
        line=outer[top]
        line=line[np.argsort(line[:,0]*side)]
        for i,t in enumerate(np.linspace(.12,.96,46)):
            root=np.array([np.interp(t,np.linspace(0,1,len(line)),u) for u in line.T])
            reach=(.72+2.28*t)*rng.uniform(.69,1.12)
            d=np.array([side*(.3+.6*t),rng.uniform(.06,.28),.92])
            path=[root-[0,0,.12],root+d*reach*.42,root+reach*(d+[side*.33,.26,0])]
            g.cord(s,prefix+'_Lashes','Lash',path,[.055,.044,.003],num=6,sides=4)
        theta=np.r_[np.linspace(np.arcsin(IRIS/RADIUS),1.14,20),np.linspace(1.24,np.pi,18)]
        disk(s,prefix+'_Globe','Sclera',center,RADIUS*np.sin(theta),DEPTH+RADIUS*np.cos(theta))
        iris=lambda r:LIMBUS-.29*(1.-(r/IRIS)**2)
        r=np.linspace(PUPIL,IRIS,18)
        disk(s,prefix+'_Iris','Iris',center,r,iris(r))
        r=np.linspace(0,PUPIL,5)
        disk(s,prefix+'_Pupil','Pupil',center,r,iris(r))
        r=np.linspace(0,IRIS,24)
        disk(s,prefix+'_Cornea','Cornea',center,r,front(r)+.012)
