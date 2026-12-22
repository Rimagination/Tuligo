"""Comparable triangle and UV map workload. Not a visual replica of the original pastry."""
from pathlib import Path
from math import sin, cos, hypot, radians
import json
import sys


def recipe(marks):
    doc = json.loads(Path(__file__).with_name('procedural-pastry.json').read_bytes())
    base = doc['parts']['Roll']
    base['segments'] = [1024, 288]
    base['wave_m'] = 0.0
    doc['parts']['Glaze']['segments'] = [1280, 325]
    doc['parts'].pop('Stick')
    doc['materials']['Bread']['size'] = [3072, 1024]
    doc['materials']['Raspberry']['size'] = [3072, 768]
    colors = dict(Currant=[164,12,44],Cream=[247,212,168],Lemon=[253,180,18],Pistachio=[164,179,52])
    for i,(name,color) in enumerate(colors.items()):
        doc['materials'][name] = dict(seed=47+i, color=[v/255 for v in color],
                                     roughness=.29,relief=.001,size=[192,192])

    def surface(x,y):
        u=abs(hypot(x,y)-34.0)/20.1
        return 15.8 + 15.2 * max(0.,1-u**2.28)**(1/2.28) + 2.45

    for name, rods in marks.items():
        for i,(x,y,angle,length) in enumerate(rods):
            dx,dy = cos(radians(angle)),sin(radians(angle))
            radius=min(1.3,length*.5-.08)
            def point(sign):
                a=x+dx*(length*.5-radius)*sign
                b=y+dy*(length*.5-radius)*sign
                return [a*.001,b*.001,surface(a,b)*.001]
            doc['parts'][f'{name}-{i:02d}']=dict(type='capsule',from_m=point(-1),to_m=point(1),
                radius_m=radius*.001,segments=[32,13],material=name)
    change={'parts':{'Lemon-00':{'radius_m':.00112}}}
    doc['edits']=[change, {**change,'materials':{'Lemon':{'seed':203,'pores':.08}}}, {}]
    return doc


if __name__=='__main__':
    marks=json.loads(Path(sys.argv[1]).read_bytes())['mm']
    with Path(sys.argv[2]).open('x',encoding='utf8') as f:
        json.dump(recipe(marks),f,indent=2)
