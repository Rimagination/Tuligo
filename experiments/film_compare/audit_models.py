"""Independently read the exported meshes and compare ordered triangle corners.
Blender can split seam vertices on export. Vertex indices are checked before export by geometry.py.
"""
from pathlib import Path
import json,struct,hashlib,os
import numpy as np
import cv2
from open_study import read,save
cv2.setNumThreads(1)

class Asset:
    def __init__(self,path):
        raw=path.read_bytes()
        self.hash=hashlib.sha256(raw).hexdigest()
        n=struct.unpack_from('<I',raw,12)[0]
        self.doc=json.loads(raw[20:20+n])
        self.bin=memoryview(raw)[n+28:]
        self.meshes={node['name']:self.doc['meshes'][node['mesh']]['primitives'][0] for node in self.doc['nodes']}
        assert all(not any(t in n for t in ('matrix','translation','rotation','scale')) for n in self.doc['nodes'])
    def view(self,i):
        v=self.doc['bufferViews'][i]
        start=v.get('byteOffset',0)
        return self.bin[start:start+v['byteLength']]
    def values(self,i):
        a=self.doc['accessors'][i]
        dtype={5126:'<f4',5125:'<u4',5123:'<u2',5121:'u1'}[a['componentType']]
        width=dict(VEC2=2,VEC3=3,VEC4=4,SCALAR=1)[a['type']]
        view=self.doc['bufferViews'][a['bufferView']]
        assert view.get('byteStride',width*np.dtype(dtype).itemsize)==width*np.dtype(dtype).itemsize
        return np.frombuffer(self.view(a['bufferView']),dtype,count=a['count']*width,offset=a.get('byteOffset',0)).reshape(-1,width)
    def corners(self,k):
        p=self.meshes[k]
        ix=self.values(p['indices']).ravel()
        return {key:self.values(i)[ix] for key,i in p['attributes'].items()}
    def material(self,k):
        return self.doc['materials'][self.meshes[k]['material']]
    def maps(self,k):
        m=self.material(k)
        p=m['pbrMetallicRoughness']
        for tex in (p['baseColorTexture'],p['metallicRoughnessTexture'],m['normalTexture']):
            im=self.doc['images'][self.doc['textures'][tex['index']]['source']]
            yield self.view(im['bufferView'])

def delta(a,b,plane):
    if hashlib.sha256(a).digest()==hashlib.sha256(b).digest():
        return 0
    # Compare evaluated channels. BGR decodes roughness in G and metallic in B.
    x,y=(cv2.imdecode(np.frombuffer(s,'u1'),cv2.IMREAD_COLOR) for s in (a,b))
    assert x.shape==y.shape
    diff=cv2.absdiff(x,y)
    return int((diff[:,:,:2] if plane==1 else diff).max())

def audit(ref,b):
    assert set(ref.meshes)==set(b.meshes)
    maps={}
    errors={}
    for k in b.meshes:
        m=b.material(k)['name']
        assert ref.material(k)['name']==m
        if m not in maps:
            maps[m]=[delta(x,y,j) for j,(x,y) in enumerate(zip(ref.maps(k),b.maps(k),strict=True))]
        a,c=ref.corners(k),b.corners(k)
        assert set(a)==set(c)
        pos=np.linalg.norm(a['POSITION']-c['POSITION'],axis=1)
        norm=(a['NORMAL']*c['NORMAL']).sum(1)
        uv=abs(a['TEXCOORD_0']-c['TEXCOORD_0'])
        tangent=(a['TANGENT'][:,:3]*c['TANGENT'][:,:3]).sum(1)
        errors[k]=dict(triangles=len(pos)//3,position_m=float(pos.max()),normal_cos=float(norm.min()),
                       uv_max=float(uv.max()),tangent_cos_min=float(tangent.min()))
    return dict(slots=maps,parts=errors,triangles=sum(v['triangles'] for v in errors.values()),
                position_m=max(v['position_m'] for v in errors.values()),normal_cos=min(v['normal_cos'] for v in errors.values()),
                uv_max=max(v['uv_max'] for v in errors.values()),map_error=max(max(a)for a in maps.values()))

if __name__=='__main__':
    for k in ('planter','sofa'):
        f=Path(os.environ['FBC'])/k
        ref=Asset(Path(read(f/'config.json')['source'])/'model.glb')
        rows={}
        for i in range(4):
            model=Asset(f/'product'/f'r{i}'/'model.glb')
            if model.hash not in rows: rows[model.hash]=audit(ref,model)
            row=rows[model.hash]
            print(k,i,{t:v for t,v in row.items() if t not in ('parts','slots')},flush=True)
        save(f/'model-audit.json',rows)
