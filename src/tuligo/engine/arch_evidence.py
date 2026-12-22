"""Native evidence for rectilinear peristyles. Do not infer missing design values."""
from collections import defaultdict
from pathlib import Path
import re

from . import arch_intake as intake

# Short W/L/H labels qualify as envelope candidates only when they stand alone.
LABELS = {
    'width': r'(?:upper (?:platform|deck) (?:w|width)|上层台基宽度?|台基顶面宽度?)',
    'length': r'(?:upper (?:platform|deck) (?:l|length)|上层台基长度?|台基顶面长度?)',
    'outer_width': r'(?:^(?:w|width)|(?:overall|outer|envelope) (?:w|width)|(?:建筑)?外廓宽度?)',
    'outer_length': r'(?:^(?:l|length)|(?:overall|outer|envelope) (?:l|length)|(?:建筑)?外廓长度?)',
    'height': r'(?:^(?:h|height)|(?:overall|envelope|building) height|建筑总高度?|总高)',
}
NUMBERS = ('zero one two three four five six seven eight nine ten eleven twelve '
           'thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty').split()
COUNT = r'(?:\d{1,3}|' + '|'.join(NUMBERS) + ')'
ENGLISH = re.compile(r'\b(' + COUNT + r')\s+(short|long)[ -]side\s+columns?\b', re.I)
CHINESE = re.compile(r'(短边|长边)(?:柱数)?[：:为 ]*\s*(\d{1,3})\s*(?:根|个)?柱?')
CORNERS = re.compile(r'includ(?:e|es|ing)\s+(?:the\s+)?corner|(?<!不)含(?:两端|角柱|转角)', re.I)
EXCLUDED = re.compile(r'exclud|not\s+includ|不含|除去', re.I)


def count_candidates(file, sid):
    for loc, line in intake.lines(file):
        for sent in re.split(r'[。.!?！？;；]', line):
            for pattern in (ENGLISH, CHINESE):
                for m in pattern.finditer(sent):
                    num, side = m.groups() if pattern == ENGLISH else m.groups()[::-1]
                    number = int(num) if num.isdigit() else NUMBERS.index(num.lower())
                    field = 'short_count' if side.lower() in ('short', '短边') else 'long_count'
                    status = 'included' if CORNERS.search(sent) and not EXCLUDED.search(sent) else 'review'
                    yield dict(field=field, value=number, source=sid, where=loc, raw=m.group(),
                               corners=status)


def collect(folder, scans):
    candidates, review = [], []
    for sid, doc in scans.items():
        labels = {idx: k for k, indices in intake.tagged(doc).items() for idx in indices}
        blocked = {r['where'][:-9] for r in doc['rows'] if r['where'].endswith(' override')}
        for i, row in enumerate(doc['rows']):
            ref = f'{sid}:{i}'
            if ('m' not in row or row.get('review') or row['where'].endswith(' override')
                    or row['where'].removesuffix(' geometry') in blocked):
                review.append(ref)
                continue
            prefix = row['context'][:min(row.get('offset', 0), 48)].strip()
            key = labels.get(i)
            for field, label in LABELS.items():
                if re.search(label + r'(?:\s+derived|\s*推算)?\s*[:：=]?\s*$', prefix, re.I):
                    key = field
                    break
            if not key:
                review.append(ref)
                continue
            candidates.append(dict(field=key, value=row['m'], ref=ref, where=row['where'],
                                   text=row['context'], derived=bool(re.search('derived|推算', prefix, re.I))))
        if Path(doc['file']).suffix.lower() in ('.txt', '.md', '.csv', '.html', '.htm'):
            candidates.extend(count_candidates(folder / doc['file'], sid))
    groups = defaultdict(list)
    for c in candidates:
        groups[c['field']].append(c)
    conflicts = [k for k, group in groups.items() if len({v['value'] for v in group}) > 1]
    agreed = {k: group[0]['value'] for k, group in groups.items()
              if k not in conflicts and all(v.get('corners') != 'review' for v in group)}
    return dict(candidates=candidates, conflicts=conflicts, review=review), agreed


def neutral(scans):
    evidence = []
    review = []
    for sid,doc in scans.items():
        overrides = {r['where'].removesuffix(' override') for r in doc['rows']
                     if r['where'].endswith(' override')}
        for i,r in enumerate(doc['rows']):
            ref = f'{sid}:{i}'
            ambiguous = ('m' not in r or r.get('review') or r['where'].endswith(' override')
                         or r['where'].removesuffix(' geometry') in overrides)
            if ambiguous:
                review.append(ref)
            item = dict(ref=ref,where=r['where'],text=r.get('context',r['raw']))
            if not ambiguous:
                item['value_m']=r['m']
            evidence.append(item)
    return dict(profile='generic',files={s:d['file'] for s,d in scans.items()},
                hashes={s:d['sha256'] for s,d in scans.items()},
                candidates=evidence,review=review)


def extract(files, *, profile='auto'):
    if profile not in ('generic','colonnade','auto'):
        raise ValueError('Unknown evidence profile')
    paths = [Path(p).resolve(strict=True) for p in files]
    if len({p.parent for p in paths}) != 1 or len(set(paths)) != len(paths):
        raise ValueError('Choose distinct files in a single project directory')
    scans = {f'S{i}': intake.scan(p) for i, p in enumerate(paths, 1)}
    if profile=='generic':
        return neutral(scans)
    report, agreed = collect(paths[0].parent, scans)
    if profile == 'auto' and not {'short_count','long_count'} <= {c['field'] for c in report['candidates']}:
        return neutral(scans)
    if all(k in agreed for k in ('short_count', 'long_count')):
        report['perimeter_columns'] = 2 * (agreed['short_count'] + agreed['long_count']) - 4
    return dict(profile='colonnade',files={k: v['file'] for k, v in scans.items()}, units='m or counts', **report,
                instructions='Candidate labels only. brief.json needs title and sources={S1:{file,ref},...} with original filenames. '
                'Only lengths go in bind. Bind width/length (upper) and height with S1:0 etc. Do not bind counts or outer fields. '
                'Use visual.envelope_m=[outer_width,outer_length,height]. If outside refers to lowest step use envelope_basis=base. '
                'observed.nx/ny=[value,source] count corners on each width/length side. '
                'Put missing deck,column_h,diameter and other design choices in assume. '
                'No start needed. Use steps (number of tiers), plinth_step (offset per interval), lowercase order, entablature (total beam height), frieze (boolean). Optional preflight: tuligo check . --json.')
