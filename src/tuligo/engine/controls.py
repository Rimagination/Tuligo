"""Project selected CAD entities into scene XY checks. This reads DXF, not model parameters."""
from pathlib import Path
import json, argparse, hashlib, math, ezdxf
def controls(path,dxf):
    config=json.loads(path.read_text('utf-8-sig'))
    doc=ezdxf.readfile(dxf)
    ox,oy=config['origin']
    fac=config['metres_per_cad_unit']
    if not (fac>0 and math.isfinite(fac)):raise ValueError('scale')
    rules=[]
    for row in config['features']:
        points=[]
        for handle in row['handles']:
            obj=doc.entitydb[handle]
            if obj.dxftype()=='LINE':points.extend([obj.dxf.start,obj.dxf.end])
            elif obj.dxftype()=='CIRCLE':points.append(obj.dxf.center)
            else:raise ValueError('unsupported reference '+handle)
        if not points:raise ValueError('empty feature')
        xy=[round((.5*(max(p[i] for p in points)+min(p[i] for p in points))-a)*fac,6) for i,a in enumerate((ox,oy))]
        src=dxf.name+' / '+','.join(row['handles'])
        if row.get('notes'):src+=' / '+row['notes']
        rules.append(dict(id=row['id'],kind='position',mesh=row['mesh'],xyz_m=xy+[None],
            source=src,tol_m=row.get('tol_m',config['tol_m'])))
    return {'metres_per_unit':1,'rules':rules,'cad_sha256':hashlib.sha256(dxf.read_bytes()).hexdigest()}
if __name__=='__main__':
    args=argparse.ArgumentParser(description=__doc__)
    for key in ('selection','dxf','out'):args.add_argument(key,type=Path)
    a=args.parse_args()
    cfg=controls(a.selection,a.dxf)
    with a.out.open('x',encoding='utf8') as f:json.dump(cfg,f,ensure_ascii=False,indent=2)
    print(len(cfg['rules']),'XY tests')
