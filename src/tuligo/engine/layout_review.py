"""Check a pre-model layout without a modelling engine. All lengths are in metres."""
import argparse,math,json,fnmatch
from itertools import combinations
from pathlib import Path
def review(data):
    units={};alerts=[];links=[]
    def add(level,id,msg):alerts.append(dict(severity=level,id=id,detail=msg))
    if not data.get('units'):raise ValueError('empty layout')
    if not math.isfinite(float(data['datum_m'])):raise ValueError('datum')
    for u in data['units']:
        k=u['id']
        if not k or k in units:raise ValueError('missing or duplicate ID '+k)
        units[k]=u
        if u['state'] not in {'assumed','conflict','documented','derived'}:add('error',k,'state')
        if not u['class'] or not u['source']: add('error',k,'classification or source missing')
        if u['state'] in {'assumed','conflict'} and not u.get('note'):add('review',k,'record basis and impact')
        if not all(math.isfinite(float(u[n])) for n in ['x','y','w','h']) or min(u['w'],u['h'])<=0:
            add('error',k,'invalid placement')
        if 'site_wh' in data:
            w,h=data['site_wh']
            if min(u['x']-u['w']/2,u['y']-u['h']/2,w-u['x']-u['w']/2,h-u['y']-u['h']/2)<-.02:
                add('review',k,'outside rectangular site bounds (>20 mm)')
        for lo,hi in [('bottom','top'),('bottom','water'),('water','top')]:
            if u.get(lo) is not None and u.get(hi) is not None and u[lo]>u[hi]:add('review',k,lo+' above '+hi)
    for a,b in combinations(units.values(),2):
        ox=(a['w']+b['w'])*.5-abs(a['x']-b['x'])
        oy=(a['h']+b['h'])*.5-abs(a['y']-b['y'])
        if min(ox,oy)>.02:add('review',a['id']+' / '+b['id'],'XY envelope overlap %.3f x %.3f m; inspect shape and elevation'%(ox,oy))
    for edge in data.get('links',[]):
        uid=edge['from']+' > '+edge['to']
        ends=[[k for k in units if fnmatch.fnmatchcase(k,edge[e])] for e in ('from','to')]
        if not all(ends):add('error',uid,'unknown endpoint')
        if not all(edge.get(n) for n in ['direction','medium','ports']):add('review',uid,'incomplete flow basis')
        for a in ends[0]:
            for b in ends[1]:
                if a==b:add('review',uid,'self-loop')
                links.append([a,b,edge.get('medium')])
                if edge.get('mode')=='gravity' and all(units[k].get('water') is not None for k in [a,b]):
                    if units[b]['water']>units[a]['water']+.001:add('review',uid,'gravity surface rises')
    return dict(units=len(units),expanded_links=links,issues=alerts,errors=sum(e['severity']=='error' for e in alerts))
if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('layout',type=Path);ap.add_argument('out',type=Path)
    a=ap.parse_args()
    report=review(json.loads(a.layout.read_text('utf-8-sig')))
    with a.out.open('x',encoding='utf8') as f: json.dump(report,f,ensure_ascii=False,indent=2)
    print('units',report['units'],'links',len(report['expanded_links']),'issues',len(report['issues']))
    for r in report['issues'][:12]:print(r['id'],r['detail'])
    if report['errors']: raise SystemExit(2)
