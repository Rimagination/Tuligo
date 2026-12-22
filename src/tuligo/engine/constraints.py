"""Project-defined scalar constraints. No generator, model tier or shape is assumed."""
import math
from pathlib import Path

from .arch_intake import resolve, read
from .diagnostics import DesignError, limit_size

UNITS = {
    'm': ('length', 1.), 'cm': ('length', .01), 'mm': ('length', .001),
    'ft': ('length', .3048), 'in': ('length', .0254),
    'rad': ('angle', 1.), 'deg': ('angle', math.pi/180),
    'count': ('count', 1.), 'ratio': ('ratio', 1.),
}


def number(n):
    if type(n) not in (int, float) or not math.isfinite(n):
        raise ValueError('A finite number is required')
    return n


def parameters(root, doc):
    params = doc['parameters']
    if not isinstance(params, dict) or not params:
        raise ValueError('Specify named parameters')
    sources = doc.get('sources', {})
    for item in sources.values():
        p = root / item['file']
        if p.resolve().parent != root or p.name != item['file']:
            raise ValueError('Reference a document inside the project directory')
    bindings = {k: p['ref'] for k, p in params.items() if 'ref' in p}
    bound, _, _ = resolve(root, dict(sources=sources, bind=bindings)) if bindings else ({}, {}, {})
    values = {}
    for name, p in params.items():
        if not isinstance(p, dict) or not name.strip() or set(p)-{'value','unit','ref','source','assumed'}:
            raise ValueError('Invalid parameter '+name)
        if type(p.get('assumed', False)) != bool:
            raise ValueError('assumed must be Boolean')
        dim, scale = UNITS[p['unit']]
        if name in bound:
            if 'value' in p or dim != 'length' or p.get('assumed'):
                raise ValueError('Referenced lengths are immutable and cannot have a second value')
            n = bound[name]
        else:
            if not isinstance(p.get('source'),str) or not p['source'].strip():
                raise ValueError('Cite a source or assumption for '+name)
            n = number(p['value'])*scale
        if dim == 'count' and int(n) != n:
            raise ValueError('Expected an integer count for '+name)
        values[name] = number(n)
    return values


def evaluate(doc, values):
    params = doc['parameters']
    rules = doc['constraints']
    if not isinstance(rules, list) or not rules:
        raise ValueError('At least one independent constraint is required')
    ids, rows = set(), []
    for r in rules:
        if set(r)-{'id','source','unit','terms','min','max','advisory'}:
            raise ValueError('Unknown constraint fields in '+str(r.get('id')))
        label = r['id']
        if not label.strip() or label in ids or not r['source'].strip():
            raise ValueError('Constraints need unique IDs and sources')
        ids.add(label)
        if type(r.get('advisory',False)) is not bool:
            raise ValueError('advisory must be Boolean')
        dim, scale = UNITS[r['unit']]
        terms = r['terms']
        if not isinstance(terms,dict) or not terms:
            raise ValueError('No terms in '+label)
        contributions = []
        for name, factor in terms.items():
            if UNITS[params[name]['unit']][0] != dim or not number(factor):
                raise ValueError('Check units and nonzero coefficients in '+label)
            contributions.append(number(values[name]*factor/scale))
        value = number(math.fsum(contributions))
        lo = number(r['min']) if 'min' in r else -math.inf
        hi = number(r['max']) if 'max' in r else math.inf
        if lo > hi or ('min' not in r and 'max' not in r):
            raise ValueError('Specify a valid min or max in '+label)
        # Only compensate representation noise. Project tolerances belong in min/max.
        eps = 4 * math.ulp(value)
        failed = value < lo-eps or value > hi+eps
        state = ('review' if r.get('advisory') else 'mismatch') if failed else 'match'
        rows.append(dict(id=label,state=state,actual=value,rule=r))
    return rows


def options(rows, params, values, names):
    """Project each hard half-space onto one coordinate with all others fixed."""
    for name in names:
        p = params[name]
        if not p.get('assumed'):
            continue
        dim, scale = UNITS[p['unit']]
        lo, hi = -math.inf, math.inf
        for row in rows:
            r = row['rule']
            if r.get('advisory') or name not in r['terms']:
                continue
            # Solve in the requested unit, rather than subtracting mixed SI
            # magnitudes and amplifying their representation noise at the end.
            unit = UNITS[r['unit']][1]
            other = math.fsum(values[k]*a/unit for k,a in r['terms'].items() if k!=name)
            def bound(which, default):
                if which not in r:
                    return default
                return number((r[which]-other)/(scale/unit*r['terms'][name]))
            if r['terms'][name] > 0:
                lower, upper = bound('min',-math.inf), bound('max',math.inf)
            else:
                lower, upper = bound('max',-math.inf), bound('min',math.inf)
            lo, hi = max(lo,lower), min(hi,upper)
        if dim=='count':
            if math.isfinite(lo):
                lo=math.ceil(lo)
            if math.isfinite(hi):
                hi=math.floor(hi)
        other_failures = sum(row['state']=='mismatch' and name not in row['rule']['terms'] for row in rows)
        ans = dict(parameter=name,unit=p['unit'],independent_failures=other_failures)
        if lo > hi:
            ans['no_interval'] = True
        else:
            if math.isfinite(lo):ans['min']=lo
            if math.isfinite(hi):ans['max']=hi
        yield ans


def check_file(path, *, assist=False, limit=4):
    limit_size(limit)
    path = Path(path).resolve(strict=True)
    doc = read(path)
    try:
        if doc.get('profile','generic')!='generic':
            raise ValueError('This file must declare generic constraints, not a generator profile')
        values = parameters(path.parent, doc)
        rows = evaluate(doc, values)
        hard = [v for v in rows if v['state']=='mismatch']
        soft = [v for v in rows if v['state']=='review']
        result = dict(profile='generic',checked=len(rows),failed=len(hard),review=len(soft))
        if not hard and not soft:
            return result
        selected = (hard+soft)[:limit]
        result['issues'] = [dict(id=v['id'],state=v['state'],actual=v['actual'],
                              **{k:v['rule'][k] for k in ('unit','min','max','source') if k in v['rule']})
                            for v in selected]
        if assist and hard:
            names = dict.fromkeys(k for row in hard[:limit] for k in row['rule']['terms'])
            candidates = [n for n in names if doc['parameters'][n].get('assumed')]
            result['conditional_ranges'] = list(options(rows,doc['parameters'],values,candidates[:limit]))
            result['other_candidates'] = max(0,len(candidates)-limit)
        return result
    except (ValueError, KeyError, AttributeError, TypeError, IndexError, ArithmeticError) as e:
        if isinstance(e,DesignError):
            raise
        raise DesignError('INVALID_CONSTRAINTS','Check parameter names, references, units and limits.',
                          detail=str(e)) from e
