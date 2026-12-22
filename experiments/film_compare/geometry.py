"""Independent vectorized implementation of the local Tuligo craft recipe in Blender Python.
Only the recipe is read during generation. Validation reads the GLB afterwards.
"""
import numpy as np
from numpy import sin,cos,pi,exp
from math import tau
import json,sys,os,time,gc,struct
from pathlib import Path
import bpy
from mathutils import Euler
F=np.float32
def vec(x,y,z):return np.stack(np.broadcast_arrays(x,y,z),axis=-1).astype(F,copy=False)
def norm(v):return v/np.sqrt((v*v).sum(-1,keepdims=True))
def grids(n,rows,offset=0,groups=1):
    i=(np.arange(groups).reshape(-1,1,1)*(n+1)*(rows+1)
       +np.arange(rows).reshape(1,-1,1)*(n+1)+np.arange(n)+offset).astype(np.int32)
    return (i[...,None]+np.array([0,1,n+2,0,n+2,n+1],np.int32)).reshape(groups,-1,3)
def turned(s):
    r,z,amp=np.array(s['profile_m'],F).T[:,:,None]
    n=s['resolution']
    u=np.arange(n,dtype=F)[None,:]
    a=F(tau)*u/n
    rad=r-amp*(.5-.5*cos(a*s.get('flutes',0)))**1.6+s.get('throw_m',0)*(.63*sin(3*a+17*z)+.37*sin(7*a-20*z))
    p=vec(rad*cos(a),rad*sin(a),z)
    p+=np.array(s.get('lean_m',[0,0,0]),F)*((z-z.min())/(z.max()-z.min()))[...,None]
    t=norm(np.roll(p,-1,1)-np.roll(p,1,1))
    v=norm(np.roll(p,-1,0)-p)+norm(p-np.roll(p,1,0))
    normals=norm(np.cross(t,v))
    rz=np.column_stack([r.ravel(),z.ravel()])
    dist=np.r_[F(0),np.cumsum(np.linalg.norm(np.roll(rz,-1,0)-rz,axis=1))]
    uv=np.stack(np.meshgrid(np.arange(n+1,dtype=F)/n,dist/dist[-1]),axis=-1)
    closed=lambda a:np.pad(a,((0,1),(0,1),(0,0)),mode='wrap')
    return closed(p),closed(normals),closed(t),uv,grids(n,len(r))

class Pad:
    def __init__(self,s):
        self.s=s
        self.a,self.b,self.h=np.array(s['size_m'],F)*.5
        self.c=F(s['corner_m'])
        self.r=F(s['roll_m'])
        self.crown=F(s['crown_m'])
        self.phase=F(s['phase'])
        self.fold=F(s['fold_m'])
        self.tile=F(s['tile_m'])
        self.x,self.y=self.a-self.c,self.b-self.c
        self.per=F(4*(self.a+self.b-2*self.c)+tau*self.c)
        self.flat=self.h-self.crown-self.r
        self.px,self.py,self.pz=np.array(s.get('press_m',[0,0,0]),F)
        self.n=4*s['resolution']
    def edge(self,u):
        # Arc length around four straight runs plus four round corners.
        x,y,c=self.x,self.y,self.c
        d=(u%1)*self.per
        px,py,ox,oy=[np.empty_like(u) for _ in range(4)]
        prev=F(0)
        for tx,ty,length in [(1,0,2*x),(0,1,2*y),(-1,0,2*x),(0,-1,2*y)]:
            seg=(d>=prev)&(d<prev+length+F(pi/2)*c)
            if ty==-1:seg=d>=prev
            v=d[seg]-prev
            a=np.maximum(0,v-length)/c
            k=cos(a)
            h=sin(a)
            ox[seg]=ty*k+tx*h
            oy[seg]=-tx*k+ty*h
            px[seg]=-x*(tx-ty)+tx*np.minimum(v,length)+c*ox[seg]
            py[seg]=-y*(tx+ty)+ty*np.minimum(v,length)+c*oy[seg]
            prev+=length+F(pi/2)*c
        return px,py,ox,oy
    def pinch(self,u,t):
        phase=self.phase+F(tau)*(u%1)
        w=sin(11*phase+sin(5*phase)*1.1+1.7*t)
        h=sin(33*phase+1.6*cos(8*phase)-3.8*t)
        return self.fold*(.58+.42*cos(5*phase))*(.48*w+.13*h-.86*exp(-4.8*w*w))
    def depression(self,x,y):
        return self.pz*exp(-((x-self.px)/(self.a*.49))**2-((y-self.py)/(self.b*.29))**2)
    def points(self,u):
        x,y,ox,oy=self.edge(u)
        p=np.empty((65,u.size,3),F)
        p[32]=vec(x,y,0)
        for sign in [-1,1]:
            ix=lambda a,b:32+sign*np.arange(a,b+1)
            t=np.arange(1,6,dtype=F)[:,None]/5
            shift=self.pinch(u,t*sign)*t*t
            p[ix(1,5)]=vec(x+ox*shift,y+oy*shift,sign*t*self.flat)
            ang=np.arange(1,10,dtype=F)[:,None]*F(pi/18)
            rad=self.r+self.pinch(u,sign)
            shift=rad*cos(ang)-self.r
            p[ix(6,14)]=vec(x+ox*shift,y+oy*shift,sign*(self.flat+sin(ang)*rad))
            t=np.arange(1,19,dtype=F)[:,None]/19
            xx=(x-ox*self.r)*(1-t)
            yy=(y-oy*self.r)*(1-t)
            a,b=xx/(self.a-self.r),yy/(self.b-self.r)
            shape=np.maximum((1-a*a)*(1-b*b),0)
            tuft=shape*(self.crown-(self.depression(xx,yy) if sign>0 else 0))
            crease=self.pinch(u,sign*(1+2*t))*exp(-7*t)
            ripple=self.fold*shape*(.5*sin(7*a+2*b+self.phase)+.3*cos(9*b-a))
            p[ix(15,32)]=vec(xx,yy,sign*(self.h-self.crown+tuft+crease+ripple))
        return p
    def body(self):
        n=self.n
        u=np.arange(n+1,dtype=F)/n
        s=u%1
        p=self.points(s)
        tangent=norm(self.points(s+.92/n)-self.points(s-.92/n))
        grad=np.empty_like(p)
        grad[1:-1]=p[2:]-p[:-2]
        grad[0]=p[1]-p[0]
        grad[-1]=p[-1]-p[-2]
        normal=norm(np.cross(tangent,grad))
        ix=np.r_[0:23,22:43,42:65]
        p,normal,tangent=p[ix],normal[ix],tangent[ix]
        tangent[:23]=norm(np.array([1,0,0],F)-normal[:23]*normal[:23,:,:1])
        tangent[44:]=norm(np.array([1,0,0],F)-normal[44:]*normal[44:,:,:1])
        uv=p[:,:,:2].copy()/self.tile
        uv[:23,:,1]*=-1
        uv[23:44,:,0]=u*self.per/self.tile
        uv[23:44,:,1]=p[23:44,:,2]/self.tile
        faces=[grids(n,count,j*(n+1))[0] for j,count in [(0,22),(23,20),(44,22)]]
        tip=67*(n+1)
        for bottom in [True,False]:
            i=np.arange(n,dtype=np.int32)+(0 if bottom else 66*(n+1))
            faces.append(np.column_stack((np.full_like(i,tip+int(not bottom)),i+int(bottom),i+int(not bottom))))
        h=self.h+self.fold*(.5*sin(self.phase)+.3)
        def add(arr,more):return np.vstack((arr.reshape(-1,arr.shape[-1]),np.array(more,F)))
        return (add(p,[[0,0,-h],[0,0,h-self.depression(0,0)]]),add(normal,[[0,0,-1],[0,0,1]]),
                add(tangent,[[1,0,0],[1,0,0]]),add(uv,[[0,0],[0,0]]),np.vstack(faces))
    def thread(self):
        stitch=self.s['type']=='stitch'
        rad=F(self.s['thread_m'])
        face=F(self.s.get('face',1))
        n=self.s['stitches'] if stitch else self.n
        k,steps,groups=(6,6,n) if stitch else (10,n,1)
        a=F(pi*(.435 if stitch else .26))
        sn,cs=sin(a),cos(a)
        def locate(u):
            x,y,ox,oy=self.edge(u)
            d=self.r+self.pinch(u,face)+rad*.48
            return vec(x+ox*(cs*d-self.r),y+oy*(cs*d-self.r),face*(self.flat+sn*d)),vec(ox,oy,0)
        t=np.arange(steps+1,dtype=F)/steps
        if stitch:
            sample=np.arange(n*6+1,dtype=F)/(n*6)
            path=locate(sample)[0]
            lengths=np.r_[F(0),np.cumsum(np.linalg.norm(np.diff(path,axis=0),axis=1),dtype=F)]
            x=(np.arange(n,dtype=F)[:,None]+.043+.914*t)*lengths[-1]/n
            u=np.interp(x,lengths,sample).astype(F)
        else:u=t[None,:]
        p,out=locate(u)
        if stitch:
            p+=(out*cs+np.array([0,0,face*sn],F))*((.11-1.82*(2*t-1)**4)*rad)[None,:,None]
        a=(np.arange(k+1,dtype=F)%k)[:,None]*F(tau)/k
        normal=out[:,:,None,:]*cos(a)-vec(0,0,sin(a[:,0]))
        tangent=-out[:,:,None,:]*sin(a)-vec(0,0,cos(a[:,0]))
        p=p[:,:,None,:]+normal*rad
        v=t if stitch else t*max(1,round(self.per/(tau*rad)))
        uv=np.broadcast_to(np.stack(np.meshgrid(np.arange(k+1,dtype=F)/k,v),-1),p.shape[:-1]+(2,))
        tri=grids(k,steps,groups=groups)
        if stitch:
            base=np.arange(n,dtype=np.int32)[:,None,None]*49
            cap=np.array([[0,i+1,i] for i in range(1,k-1)],np.int32)
            tri=np.concatenate((tri,base+cap,base+42+cap[:,[0,2,1]]),axis=1)
        return p,normal,tangent,uv,tri

def generate(s):
    if s['type']=='turned':arrays=turned(s)
    else:
        pad=Pad(s)
        arrays=pad.body() if s['type']=='upholstery' else pad.thread()
    p,n,t,uv,tri=arrays
    R=np.array(Euler(np.radians(s.get('tilt_deg',[0,0,0])),'XYZ').to_matrix(),F)
    def rotate(data):return data.reshape(-1,3)@R.T
    xyz=rotate(p)+np.asarray(s['center_m'],F)
    normal=rotate(n)
    tangent=rotate(t)
    if not (np.isfinite(xyz).all() and np.isfinite(normal).all() and np.isfinite(tangent).all()):raise ValueError('invalid mesh')
    return xyz,normal,tangent,np.ascontiguousarray(uv.reshape(-1,2)),tri.reshape(-1,3)

def install(name,arrays):
    xyz,normal,tangent,uv,tri=arrays
    mesh=bpy.data.meshes.new(name)
    mesh.vertices.add(len(xyz))
    mesh.vertices.foreach_set('co',xyz.ravel())
    mesh.loops.add(tri.size)
    mesh.loops.foreach_set('vertex_index',tri.ravel())
    mesh.polygons.add(len(tri))
    mesh.polygons.foreach_set('loop_start',np.arange(0,tri.size,3,dtype=np.int32))
    mesh.polygons.foreach_set('use_smooth',np.ones(len(tri),bool))
    mesh.update(calc_edges=True)
    layer=mesh.uv_layers.new(name='UVMap',do_init=False)
    mapped=uv[tri.ravel()].copy()
    mapped[:,1]=1-mapped[:,1]
    layer.data.foreach_set('uv',mapped.ravel())
    mesh.normals_split_custom_set_from_vertices(normal.tolist())
    obj=bpy.data.objects.new(name,mesh)
    bpy.context.scene.collection.objects.link(obj)
    return mesh

def compare(src,data,meshes):
    raw=src.read_bytes()
    jlen=struct.unpack_from('<I',raw,12)[0]
    doc=json.loads(raw[20:20+jlen])
    def values(index,n,dtype='<f4'):
        a=doc['accessors'][index]
        view=doc['bufferViews'][a['bufferView']]
        offset=jlen+28+view.get('byteOffset',0)+a.get('byteOffset',0)
        return np.frombuffer(raw,dtype,count=a['count']*n,offset=offset).reshape(-1,n)
    def zup(v):return v[:,[0,2,1]]*np.array([1,-1,1],F)
    checks={}
    assert set(data)=={node['name'] for node in doc['nodes']}
    for node in doc['nodes']:
        key=node['name']
        mesh=meshes[key]
        xyz,normal,tan,uv,tri=data[key]
        prim=doc['meshes'][node['mesh']]['primitives'][0]
        a=prim['attributes']
        pts=np.empty_like(xyz)
        mesh.vertices.foreach_get('co',pts.ravel())
        idx=np.empty_like(tri)
        mesh.loops.foreach_get('vertex_index',idx.ravel())
        assert np.array_equal(idx,values(prim['indices'],1,'<u4').reshape(-1,3)),key
        assert np.array_equal(pts,xyz)
        ref=zup(values(a['POSITION'],3))
        corners=np.empty((idx.size,3),F)
        mesh.corner_normals.foreach_get('vector',corners.ravel())
        evaluated_cos=(corners*zup(values(a['NORMAL'],3))[idx.ravel()]).sum(-1)
        luv=np.empty((idx.size,2),F)
        mesh.uv_layers.active.data.foreach_get('uv',luv.ravel())
        luv[:,1]=1-luv[:,1]
        mapped_error=np.max(abs(luv-values(a['TEXCOORD_0'],2)[idx.ravel()]))
        err=np.linalg.norm(pts-ref,axis=1)
        diff=np.abs(uv-values(a['TEXCOORD_0'],2))
        nd=(normal*zup(values(a['NORMAL'],3))).sum(-1)
        td=(tan*zup(values(a['TANGENT'],4))).sum(-1)
        checks[key]=dict(vertices=len(pts),triangles=len(tri),indices_equal=True,
             position_max_m=float(err.max()),position_rms_m=float(np.sqrt((err**2).mean())),
             uv_max=float(diff.max()),normal_cos_min=float(nd.min()),tangent_cos_min=float(td.min()),
             bpy_normal_cos_min=float(evaluated_cos.min()),bpy_uv_max=float(mapped_error))
    return checks

if __name__=='__main__':
    root=Path(os.environ['FBC'])
    args=sys.argv[sys.argv.index('--')+1:]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    for item in ['planter','sofa']:
        folder=root/item
        p=Path(json.loads((folder/'config.json').read_bytes())['source'])
        specs=json.loads((p/'recipe.json').read_bytes())['parts']
        rows=[]
        for i in range(int(args[1])+1):
            bpy.ops.wm.read_factory_settings(use_empty=True)
            gc.collect()
            tic=time.perf_counter()
            data={k:generate(s) for k,s in specs.items()}
            gen=time.perf_counter()
            meshes={k:install(k,arrays) for k,arrays in data.items()}
            bpy.context.view_layer.update()
            end=time.perf_counter()
            rows.append(dict(native_arrays_s=gen-tic,bpy_mesh_s=end-gen,geometry_s=end-tic))
            print('GEOMETRY',item,i,rows[-1],flush=True)
        check=compare(p/'model.glb',data,meshes)
        (folder/(args[0]+'.json')).write_text(json.dumps(dict(version=bpy.app.version_string,rounds=rows,check=check),indent=2))
        print('MATCH',item,max(v['position_max_m'] for v in check.values()),min(v['normal_cos_min'] for v in check.values()),flush=True)
