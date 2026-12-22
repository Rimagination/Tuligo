"""Recalculate explicit numerical equalities in DOCX paragraphs or text.
Reject symbols, OLE/maths, powers, and mixed units rather than guessing them.
Result is a sidecar only; no source or design parameter is ever replaced.
"""
import argparse, json, re, zipfile, unicodedata, ast, operator
from xml.etree import ElementTree as ET
from decimal import Decimal, localcontext
from pathlib import Path
OPS={ast.Add:operator.add, ast.Sub:operator.sub,ast.Mult:operator.mul,ast.Div:operator.truediv}
NUM=r'(?:\d+(?:\.\d+)?|\.\d+)'
def literal(expr):
    if len(expr)>180 or not re.fullmatch(r'[0-9+*/.()\s-]+',expr):raise ValueError
    def visit(n):
        if isinstance(n,ast.Constant) and type(n.value) in (int,float):
            return Decimal(ast.get_source_segment(expr,n))
        if isinstance(n,ast.BinOp) and type(n.op) in OPS:
            return OPS[type(n.op)](visit(n.left),visit(n.right))
        if isinstance(n,ast.UnaryOp) and type(n.op) in (ast.USub,ast.UAdd):
            return (-1 if type(n.op)==ast.USub else 1)*visit(n.operand)
        raise ValueError
    return visit(ast.parse(expr,mode='eval').body)
def expressions(text):
    text=text.replace('（','(').replace('）',')').translate(str.maketrans('×÷−：＝％＋','*/-:=%+'))
    for m in re.finditer(r'(?:^|(?<=[=:;；，。]))(?=(?P<lhs>[^=:;；，。]+?)\s*=\s*(?P<num>[+-]?'+NUM+r')(?P<unit>[^\s,，。；;=]*))',text):
        lhs=m['lhs'].strip()
        rhs=m['num']
        unit=m['unit'].rstrip('.')
        if not re.fullmatch(r'(?:|%|m|m[23³²]|米[23³²]?|kg|kgss|mm|cm|km|L|t|h|d|s|min|kW|台|个|座|组)(?:/(?:d|h|s|m[23³²]|min))?',unit,re.I): continue
        if re.match(r'\s*[+*%÷×/^−\-]',text[m.end('unit'):]):continue
        # Reject partial equalities, symbols, and superscripts in the expression.
        expr=re.sub('('+NUM+')%',r'(\1/100)',lhs)
        if not re.search(r'[\d)]\s*[+\-*/]',expr):continue
        try:
            with localcontext() as ctx:
                ctx.prec=32
                val=literal(expr)
                given=Decimal(rhs)
                if unit=='%':val*=100
                quantum=Decimal(1).scaleb(given.as_tuple().exponent)
                diff=abs(given-val)
                if diff==0:state='exact'
                elif diff<=quantum/2:state='rounding'
                else:state='different'
                yield dict(expression=lhs,printed=rhs,units=unit,recomputed=format(val,'.12g'),state=state)
        except (SyntaxError,ValueError,ArithmeticError,RecursionError):continue
def paragraphs(p):
    if p.suffix.lower()=='.txt':
        yield from enumerate(p.read_text('utf-8-sig').splitlines(),1)
        return
    if p.suffix.lower()!='.docx':raise ValueError('use .docx or .txt')
    with zipfile.ZipFile(p) as z:
        doc=ET.fromstring(z.read('word/document.xml'))
    ns='{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
    for i,para in enumerate(doc.iter(ns+'p'),1):
        if any(e.tag.split('}')[-1] in ('object','oMath','drawing','pict','fldChar') for e in para.iter()):continue
        chunks=[]
        for run in para.iter(ns+'r'):
            text=''.join(t.text or '' for t in run.iter(ns+'t'))
            if any(e.get(ns+'val')=='superscript' for e in run.iter(ns+'vertAlign')):
                text=text.translate(str.maketrans('0123456789-','⁰¹²³⁴⁵⁶⁷⁸⁹⁻'))
            chunks.append(text)
        yield i,''.join(chunks)
def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('file',type=Path)
    ap.add_argument('result',type=Path)
    a=ap.parse_args()
    rows=[dict(paragraph=n,raw=t,**eq) for n,t in paragraphs(a.file) for eq in expressions(t)]
    report={'file':a.file.name,'tested':len(rows),'review':sum(e['state']=='different' for e in rows),
       'scope':'Only whole, simple numeric equalities in plain text. Confirm originals. Never replaces design inputs.', 'rows':rows}
    with a.result.open('x',encoding='utf8') as f:json.dump(report,f,ensure_ascii=False,indent=2)
    print('tested',len(rows),'review',report['review'])
    for r in rows:
        if r['state']=='different':print(r['paragraph'],r['expression'],r['printed'],'->',r['recomputed'],r['units'])
if __name__=='__main__':main()
