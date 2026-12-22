"""Which node properties did the contract actually measure? Independent of success."""
from collections import Counter
import re

from .examples import RULES


def targets(row):
    r = row['rule']
    if r['kind'] in ('count','ring','grid'):
        return row.get('names', [])
    if r['kind'] == 'prism':
        return [n for pair in r['pairs'] for n in pair]
    if r['kind'] in ('row', 'coplanar'):
        return r.get('ordered', r.get('meshes'))
    if r['kind'] == 'void':
        return [r['obstacle']] + ([r['at']] if isinstance(r['at'], str) else [])
    if r['kind'] == 'surface':
        return [r['from'], r['to']]
    if r['kind'] in ('gap', 'ports', 'intersect'):
        return [r['a'], r['b']]
    return [r['mesh']]


def coverage(nodes, rows, requirements):
    if not isinstance(requirements, list):
        raise ValueError('coverage must be a list of {pattern, require}')
    details = {name: dict(state=extra.get('aec_state', 'unknown'), rules={}, kinds=[])
               for name, (_, extra) in nodes.items()}
    for row in rows:
        if row['state'] == 'unmeasured':
            continue
        r = row['rule']
        for name in targets(row):
            if name not in details:
                continue  # empty reference node
            item = details[name]
            item['rules'][row['id']] = row['state']
            if r['kind']=='grid' and len(row['names'])>1:
                # Some other member may be the sole reason a ray hit.
                item.setdefault('group_rules',[]).append(row['id'])
                continue
            if r['kind'] not in item['kinds']:
                item['kinds'].append(r['kind'])
    groups = Counter()
    sources = Counter()
    for item in details.values():
        kinds = set(item['kinds'])
        if item.get('group_rules') and not kinds - {'metadata','count','ports'}:
            scope = 'group_only'
        elif not kinds:
            scope = 'untested'
        elif not kinds - {'metadata', 'count', 'ports'}:
            scope = 'identity_only'
        else:
            scope = 'geometry'
        item['scope'] = scope
        groups[scope] += 1
        sources[str(item['state'])] += 1
    gaps = []
    for spec in requirements:
        pattern, required = spec['pattern'], spec['require']
        if (not isinstance(required, list) or not required or set(required) - RULES.keys()
                or not isinstance(pattern, str) or not pattern):
            raise ValueError('Expected a node pattern and nonempty require list of known rule kinds')
        match = re.compile(pattern).fullmatch
        names = [n for n in nodes if match(n)]
        if not names:
            gaps.append(dict(pattern=pattern, missing_node=True))
        for n in names:
            missing = sorted(set(required) - set(details[n]['kinds']))
            if missing:
                gaps.append(dict(node=n, missing=missing))
    summary = {k: groups[k] for k in ('geometry', 'identity_only', 'group_only', 'untested')}
    summary.update(node_states=dict(sources), required_gaps=len(gaps),
                   scope='Rule kinds per node, not completeness, provenance verification or visual acceptance')
    return summary, dict(nodes=details, gaps=gaps)
