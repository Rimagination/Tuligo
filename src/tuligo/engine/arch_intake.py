"""Native annotation intake. Unit conversion is separate from semantic selection."""
from pathlib import Path
import re, math, json, hashlib, argparse
from .arch_constraints import DesignError

UNITS={'mm':.001,'cm':.01,'m':1.,'ft':.3048,'in':.0254,'feet':.3048,'foot':.3048,
       'meters':1.,'meter':1.,'metre':1.,'metres':1.,'inches':.0254,'inch':.0254,
       '米':1.,'毫米':.001,'厘米':.01,"'":.3048,'′':.3048,'"':.0254,'″':.0254,'count':1.}
NUMBER=r'[+-]?(?:\d+(?:\.\d+)?|\.\d+)'
DIM=re.compile(r'(?<![\d.,])('+NUMBER+r')\s*[-–]?\s*('+
    '|'.join(map(re.escape,sorted(set(UNITS)-{'count'},key=len,reverse=True)))+r')(?![A-Za-z])',re.I)
EXTRA=re.compile(r'^[\s,-]*(\d+(?:\.\d+)?)\s*(?:[″"]|inches|inch|in\b)',re.I)

def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def read(p):return json.loads(p.read_bytes())
def write(p,v):
    with p.open('x',encoding='utf8') as f:json.dump(v,f,indent=2,ensure_ascii=False,allow_nan=False)
def lines(file):
    ext=file.suffix.lower()
    if ext=='.pdf':
        import pymupdf as fitz
        with fitz.open(file) as doc:
            for i,page in enumerate(doc,1):
                for b in page.get_text('dict')['blocks']:
                    for line in b.get('lines',[]):
                        yield f'p{i} '+','.join(f'{q:.1f}' for q in line['bbox']),''.join(s['text'] for s in line['spans'])
    elif ext=='.dxf':
        import ezdxf
        doc=ezdxf.readfile(file)
        unit={1:'in',2:'ft',4:'mm',5:'cm',6:'m'}.get(doc.units)
        for e in doc.modelspace().query('DIMENSION TEXT MTEXT'):
            pos='handle '+e.dxf.handle
            if e.dxftype()!='DIMENSION':
                yield pos,e.plain_text()
                continue
            if (e.dxf.dimtype & 15) not in (0,1) or not unit:
                yield pos+' review','[unsupported unit or dimension type]'
                continue
            val=float(e.get_measurement())
            override=e.dxf.get('text','<>').strip()
            yield pos+' geometry',f'{val:.9f} {unit}'
            if override not in ('','<>'):yield pos+' override',override
    elif ext in ('.txt','.md','.html','.htm','.csv'):
        v=file.read_text('utf-8-sig')
        if ext in ('.htm','.html'):
            from bs4 import BeautifulSoup
            v=BeautifulSoup(v,'html.parser').get_text(' ',strip=True)
        for i,line in enumerate(v.splitlines(),1):yield f'L{i}',line
    else:raise ValueError('Provide a text layer or transcribed annotation table for '+file.name)

def scan(file,unit=None):
    if unit not in (None,'m','cm','mm','ft','in'):raise ValueError('Unknown drawing unit')
    rows=[]
    for loc,text in lines(file):
        text=' '.join(text.replace('−','-').split())
        if not text:continue
        consumed=0
        for m in DIM.finditer(text):
            if m.start()<consumed:continue
            u=m[2].lower()
            val=float(m[1])*UNITS[u]
            end=m.end()
            if u in ('ft','feet','foot','′',"'"):
                sub=EXTRA.match(text[end:])
                if sub:
                    if float(sub[1])>=12:raise ValueError('Check inches at '+loc)
                    val+=math.copysign(float(sub[1])*.0254,val)
                    end+=sub.end()
            consumed=end
            rows.append(dict(where=loc,offset=m.start(),raw=text[m.start():end],unit=u,m=round(val,9),
                             context=text[max(0,m.start()-48):end+48]))
        if not unit and re.fullmatch(NUMBER,text):rows.append(dict(where=loc,raw=text,review=True))
        if unit and re.fullmatch(NUMBER,text) and not loc.endswith('override'):
            rows.append(dict(where=loc,raw=text,unit=unit,m=round(float(text)*UNITS[unit],9),context=text))
        if loc.endswith(('review','override')):
            rows.append(dict(where=loc,raw=text,review=True))
    return dict(file=file.name,sha256=sha(file),rows=rows)

# Suggest only labels immediately preceding native annotations. An unlabelled number is never guessed.
LABELS={
    'width':r'(?:台基顶面宽度?|上层台基宽度?|platform width)',
    'length':r'(?:台基顶面长[度]?|上层台基长[度]?|platform length)',
    'height':r'(?:建筑总高[度]?|总高度|overall height)',
    'column_h':r'(?:柱高[度]?|column height)',
    'diameter':r'(?:柱底直径|柱径|column diameter)',
    'deck':r'(?:台面标高|deck elevation)',
    'door_height':r'(?:门洞高[度]?|door height)',
    'door_width':r'(?:门洞宽[度]?|door width)'
}
def tagged(result):
    suggested={}
    for idx,r in enumerate(result['rows']):
        if 'm' not in r or 'override' in r['where'] or 'offset' not in r:continue
        before=r['context'][:min(r['offset'],48)]
        for key,label in LABELS.items():
            if re.search(label+r'\s*[：:=]?\s*$',before,re.I):
                suggested.setdefault(key,[]).append(idx)
    return suggested

def calibrate(anchors,measurements,tolerance=.01):
    """Two or more nonparallel, known lengths on the SAME rectified drawing."""
    from math import hypot
    def delta(a):
        x,y=a['a'];u,v=a['b']
        if x==u and y==v:raise ValueError('Zero length segment')
        return u-x,v-y
    vectors=[delta(l) for l in anchors]
    if len(anchors)<2 or not any(abs(x*v-y*u)>.2*hypot(x,y)*hypot(u,v)
        for x,y in vectors for u,v in vectors):raise ValueError('Two directions required')
    factors=[a['m']/hypot(*v) for a,v in zip(anchors,vectors)]
    if not all(math.isfinite(k) and k>0 for k in factors) or max(factors)/min(factors)-1>tolerance:
        raise ValueError('Inconsistent scales. Rectify the drawing or review the labels.')
    k=sum(factors)/len(factors)
    return {name:{'m':k*hypot(*delta(row)),'state':'derived','m_per_px':k,'anchors':anchors,
        'segment':row} for name,row in measurements.items()}

def resolve(folder,brief):
    sources=brief.get('sources',{})
    scans={}
    for sid,s in sources.items():
        p=folder/s['file']
        if p.name!=s['file'] or not s['ref'].strip():raise ValueError('Source filename and locator required')
        scans[sid]=dict(scan(p,s.get('unit')),ref=s['ref'])
    values={};evidence={}
    bindings=dict(brief.get('bind',{}))
    for k in brief.get('auto_fields',[]):
        if k in bindings:raise ValueError('Duplicate field '+k)
        refs=[sid+':'+str(i) for sid,data in scans.items() for i in tagged(data).get(k,[])]
        if not refs:raise ValueError('No labelled evidence for '+k)
        bindings[k]=refs
    for name,items in bindings.items():
        hits=[]
        for item in items if isinstance(items,list) else [items]:
            sid,sel=item.split(':',1)
            scan_result=scans[sid]
            candidates=scan_result['rows']
            if sel.isdigit():
                if int(sel)>=len(candidates):
                    raise DesignError('SOURCE_INDEX','Use zero-based row references or a unique location.',
                                      field=name,ref=item,row_count=len(candidates))
                row=candidates[int(sel)]
            else:
                found=[r for r in candidates if sel in (r['where'],r['raw'])]
                if len(found)!=1:raise ValueError(f'{name} needs one unambiguous dimension at {item}')
                row=found[0]
            if 'm' not in row or 'override' in row['where']:raise ValueError('Review ambiguous dimension '+item)
            if row['where'].endswith(' geometry') and any(
                r['where']==row['where'][:-8]+'override' for r in candidates):
                raise ValueError('DXF override requires review '+item)
            hits.append(dict(row,source=sid))
        if not hits or max(t['m'] for t in hits)-min(t['m'] for t in hits)>.000001:
            raise ValueError(f'Conflicting sources for {name}: {hits}')
        evidence[name]=dict(state='derived' if name in brief.get('derived',{}) else 'documented',formula=brief.get('derived',{}).get(name),readings=hits)
        values[name]=hits[0]['m']
    if 'calibration' in brief:
        for k,v in calibrate(**brief['calibration']).items():
            if k in values:raise ValueError('Duplicate calibration field '+k)
            values[k]=v['m'];evidence[k]=v
    for section,state in [('observed','documented'),('assume','assumed')]:
        for k,entry in brief.get(section,{}).items():
            if k in values:raise ValueError('Duplicate parameter '+k)
            if state=='documented':
                value,reason=entry
                if not reason:raise ValueError('Missing source for '+k)
            else:value,reason=entry,'Estimated for exterior representation'
            values[k]=value
            evidence[k]=dict(state=state,value=value,source=reason)
    return values,evidence,scans

if __name__=='__main__':
    a=argparse.ArgumentParser()
    a.add_argument('file',type=Path);a.add_argument('--unit',choices=['m','cm','mm','ft','in'])
    a.add_argument('--out',type=Path)
    opt=a.parse_args()
    result=scan(opt.file,opt.unit)
    result['suggested_fields']=tagged(result)
    if opt.out:write(opt.out,result)
    else:print(json.dumps(result,ensure_ascii=False,indent=2))

