"""Read static GLB 2.0 triangles in metres, convert active-scene vertices from Y-up to engineering Z-up."""
import json,struct,math
import numpy as np
class Buffer:
    def __init__(self, doc, blob, offset):
        self.doc, self.blob, self.offset = doc, blob, offset
        if struct.unpack_from('<I',blob,offset-8)[0] != len(blob)-offset:
            raise ValueError("Invalid BIN chunk length")
        self.length = doc['buffers'][0]['byteLength']
        if self.length < 0 or self.length > len(blob)-offset:
            raise ValueError('Truncated buffer')

    def view(self, index):
        if type(index) is not int or index < 0:
            raise ValueError('Invalid buffer view index')
        v = self.doc['bufferViews'][index]
        start, length = v.get('byteOffset',0), v['byteLength']
        if v.get('buffer',0) != 0 or start < 0 or length <= 0 or start+length > self.length:
            raise ValueError('Buffer view outside BIN chunk')
        return memoryview(self.blob)[self.offset+start:self.offset+start+length]

    def array(self, index):
        if type(index) is not int or index < 0:
            raise ValueError("Invalid accessor index")
        acc = self.doc['accessors'][index]
        if 'sparse' in acc:
            raise ValueError("Bake sparse accessors before static inspection")
        data = self.view(acc['bufferView'])
        v = self.doc['bufferViews'][acc['bufferView']]
        item = np.dtype({5120:'i1',5121:'u1',5122:'<i2',5123:'<u2',5125:'<u4',5126:'<f4'}[acc['componentType']])
        d = {'VEC4':4,'VEC3':3,'VEC2':2,'SCALAR':1}[acc['type']]
        stride, local, n = v.get('byteStride',item.itemsize*d), acc.get('byteOffset',0), acc['count']
        if n <= 0 or local < 0 or stride < item.itemsize*d or (n-1)*stride+local+item.itemsize*d > len(data):
            raise ValueError(f"Accessor {index} outside buffer view")
        x = np.ndarray((n,d),item,data,local,(stride,item.itemsize))
        if acc.get("normalized") and item.kind in ('u','i'):
            return np.maximum(x.astype(float)/np.iinfo(item).max,-1.)
        return x

def read_glb(path, *, indexed=False, primitive=None, retain=True):
    """A streaming visitor may opt out of retaining the scene's triangle soup."""
    if not retain and primitive is None:
        raise ValueError('Streaming requires a primitive visitor')
    b=path.read_bytes()
    magic,version,size,n,typ=struct.unpack_from('<4sIIII',b)
    if (magic,version,size,typ)!=(b'glTF',2,len(b),0x4e4f534a):raise ValueError('Expected GLB 2.0')
    j=json.loads(b[20:20+n]);off=28+n
    if len(j['buffers'])!=1 or 'uri' in j['buffers'][0] or b[off-4:off]!=b'BIN\x00':raise ValueError('Embedded buffer required')
    if j.get('skins') or j.get('animations'):raise ValueError('Bake a static pose before auditing')
    buffer=Buffer(j,b,off)
    array=buffer.array
    nodes={};world={};seen=set()
    visited=False
    def pos(v):return v[..., [0,2,1]]*np.array([1.,-1.,1.])
    def walk(i,parent):
        nonlocal visited
        if i in seen:raise ValueError('Cyclic or repeated node')
        seen.add(i)
        if type(i) is not int or i<0:raise ValueError('Invalid node index')
        node=j['nodes'][i]
        if 'EXT_mesh_gpu_instancing' in node.get('extensions',{}):
            raise ValueError('Bake GPU instances before static inspection')
        name=f'node_{i}' if indexed else (node.get('name') or f'node_{i}')
        if name in world:raise ValueError('Duplicate node ID '+name)
        if 'matrix' in node:local=np.array(node['matrix'],float).reshape(4,4).T
        else:
            local=np.eye(4);x,y,z,w=node.get('rotation',[0,0,0,1])
            r=np.array([[1-2*y*y-2*z*z,2*x*y-2*z*w,2*x*z+2*y*w],[2*x*y+2*z*w,1-2*x*x-2*z*z,2*y*z-2*x*w],[2*x*z-2*y*w,2*y*z+2*x*w,1-2*x*x-2*y*y]])
            local[:3,:3]=r*np.array(node.get('scale',[1.,1.,1.]))
            local[:3,3]=node.get('translation',[0,0,0])
        m=parent@local
        if not np.isfinite(m).all():raise ValueError('Invalid world transform '+name)
        world[name]=pos(m[:3,3])
        if 'mesh' in node:
            group=[]
            if type(node['mesh']) is not int or node['mesh']<0:raise ValueError('Invalid mesh index')
            for pi,p in enumerate(j['meshes'][node['mesh']]['primitives']):
                if p.get('mode',4)!=4 or 'targets' in p:raise ValueError('Bake triangle primitives')
                v=array(p['attributes']['POSITION']).astype(float)
                if v.shape[1]!=3:raise ValueError('POSITION must have three components')
                indices=array(p['indices']) if 'indices' in p else np.arange(len(v),dtype='u4')[:,None]
                if indices.dtype.kind!='u' or indices.shape[1]!=1:raise ValueError('Invalid triangle indices')
                f=indices.reshape(-1,3)
                if not len(f) or f.max()>=len(v) or not np.isfinite(v).all():raise ValueError(name)
                tri=pos(v@m[:3,:3].T+m[:3,3])[f]
                if not np.isfinite(tri).all():raise ValueError('Invalid vertex transform')
                if primitive is not None:
                    primitive(buffer,i,pi,p,m,f,tri)
                visited=True
                if retain:
                    group.append(tri)
                del tri
            if not j['meshes'][node['mesh']]['primitives']:
                raise ValueError('Empty mesh '+name)
            if retain:
                nodes[name]=(np.concatenate(group),node.get('extras',{}))
        for child in node.get('children',[]):walk(child,m)
    for top in j['scenes'][j.get('scene',0)]['nodes']:walk(top,np.eye(4))
    # Release the recursive closure immediately. Otherwise the input blob
    # and every triangle survive until a cyclic GC pass on repeated audits.
    del walk
    if not visited:raise ValueError('No geometry')
    return nodes,world
def hit(tris,a,b):
    a=np.array(a,float);d=np.subtract(b,a);length=np.linalg.norm(d)
    if length<=0:raise ValueError('zero ray')
    p,q,r=tris.transpose(1,0,2);u=q-p;v=r-p
    h=np.cross(d,v);det=(u*h).sum(1);det[abs(det)<1e-12]=np.nan
    s=a-p;f=np.cross(s,u);x=(s*h).sum(1)/det;y=f@d/det;t=(f*v).sum(1)/det
    valid=t[(x>=-1e-8)&(y>=-1e-8)&(x+y<=1+1e-8)&(t>=0)&(t<=1)]
    return (a+valid.min()*d,float(valid.min()*length)) if len(valid) else (None,None)
def contacts(A,B,*,first=False):
    # Triangle separating axes including in-plane edge normals for coplanar faces.
    low=B.min(1);high=B.max(1);tol=1.e-8;count=0
    for a in A[((A.max(1)>=low.min(0)-tol)&(A.min(1)<=high.max(0)+tol)).all(1)]:
        b=B[((low<=a.max(0)+tol)&(high>=a.min(0)-tol)).all(1)]
        if not len(b):continue
        e=np.roll(a,1,axis=0)-a;f=np.roll(b,1,axis=1)-b
        n=np.cross(e[0],e[1]);m=np.cross(f[:,0],f[:,1])
        ok=(np.linalg.norm(m,axis=1)>1.e-12)&(np.linalg.norm(n)>1.e-12)
        for axis in [n,m,*np.cross(e,n),*[np.cross(f[:,i],m) for i in range(3)],*[np.cross(u,f[:,i]) for u in e for i in range(3)]]:
            axis=np.broadcast_to(axis,m.shape)
            margin=tol*np.linalg.norm(axis,axis=1)
            h=axis@a.T;k=np.einsum('ijk,ik->ij',b,axis)
            ok &= (h.min(1)<=k.max(1)+margin)&(k.min(1)<=h.max(1)+margin)
            if not np.any(ok):break
        count+=int(ok.sum())
        if first and count:
            return count
    return count
