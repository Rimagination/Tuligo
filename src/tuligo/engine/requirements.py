"""Bind the user's priorities to actual rules and view regions, not a score for prose."""
import math
import re

from .intent import load
from .quality import fingerprint

GRADES = ('calibrated','detailed','final')
DIMENSIONS = {'size','level','position','gap','row','ring','radial','bevel'}


def goal(intent, requested, *, accepting=False):
    minimum = intent['reconstruction_target'] if intent else None
    if requested is None:
        if accepting and minimum is None:
            return 'final'
        return minimum or 'calibrated'
    if requested not in GRADES or accepting and requested == 'calibrated' and not minimum:
        raise ValueError('Invalid reconstruction grade')
    if minimum and GRADES.index(requested) < GRADES.index(minimum):
        raise ValueError('Intent requires at least '+minimum+'. Record a changed request in a new plan.')
    return requested


def _features(features, focus, rules, regions, required):
    if not isinstance(features,dict) or (required and not features):
        raise ValueError('Identify distinctive features from the references in plan.features')
    missing = [key for key in focus if key not in features]
    if missing:
        raise ValueError('Missing features: '+', '.join(missing))
    for name, spec in features.items():
        if not isinstance(name,str) or not name.strip() or not isinstance(spec,dict):
            raise ValueError('Use named feature objects')
        if not isinstance(spec.get('source'),str) or not spec['source'].strip():
            raise ValueError('Document the reference for '+name)
        ids, pairs = spec.get('rules',[]), spec.get('regions',[])
        if not isinstance(ids,list) or not isinstance(pairs,list) or not (ids or pairs):
            raise ValueError('Link '+name+' to measurement rules or [view, region] pairs')
        kinds = set()
        for key in ids:
            if key not in rules or rules[key]['kind'] in ('metadata','ports'):
                raise ValueError('Missing geometric rule for '+name+': '+str(key))
            kinds.add(rules[key]['kind'])
        for pair in pairs:
            if not isinstance(pair,list) or len(pair)!=2 or tuple(pair) not in regions:
                raise ValueError('Unknown [view, region] for '+name)
        if re.search(r'弧度|曲率|曲线|curvature|profile',name,re.I):
            if not any('edge' in regions[tuple(pair)] for pair in pairs):
                raise ValueError('Include a local edge profile for '+name)
        if re.search(r'数量|个数|根数|窗列|\bcount\b',name,re.I) and not kinds & {'count','ring'}:
            raise ValueError('Include a count or ring rule for '+name)
        if re.search(r'间距|柱距|孔距|spacing|pitch',name,re.I) and not kinds & {'gap','row','ring','position'}:
            raise ValueError('Measure separation for '+name)
        if kinds == {'count'} and not pairs and not re.search(r'数量|个数|根数|窗列|\bcount\b',name,re.I):
            raise ValueError('Count alone cannot verify '+name)


def _survey(root, data, rules):
    record = data.get('survey')
    if not isinstance(record,dict) or not isinstance(record.get('datum'),str) or not record['datum'].strip():
        raise ValueError('L5 requires survey.document and a survey.datum')
    document = root/record['document']
    dimensions = {key for key,item in rules.items() if item['kind'] in DIMENSIONS}
    if not dimensions or set(record.get('rules',[])) != dimensions:
        raise ValueError('Link all dimensional rules to the survey')
    for key in dimensions:
        tol = rules[key].get('tol_m')
        if type(tol) not in (float,int) or not math.isfinite(tol) or tol <= 0:
            raise ValueError('Specify a positive finite survey tolerance for '+key)
    if not document.is_file() or not document.stat().st_size:
        raise ValueError('Supply the survey document')
    return dict(record, document_sha256=fingerprint(document))


def bind(root, data, contract, references):
    value = data['intent']
    brief = load(root/value if isinstance(value,str) else value)
    if brief['questions']:
        raise ValueError(' '.join(brief['questions']))
    level = brief['selected']['level']
    art = [r['id'] for r in references if r.get('origin') in ('generated','concept')]
    if level in ('L4','L5') and art:
        raise ValueError('Design references cannot verify '+level+': '+', '.join(art)+
                         '. Keep art studies separate from documentary views.')
    production=brief.get('production',{})
    if production.get('reference_policy')=='documented' and any(
            r.get('origin')!='documented' for r in references):
        raise ValueError('Only documented references were authorized')
    if production.get('reference_policy')=='no_images' and any(
            r.get('origin')!='concept' for r in references):
        raise ValueError('Only independent internal dimension drawings allowed')
    if level == 'FILM':
        unknown = [r['id'] for r in references if 'origin' not in r]
        if unknown:
            raise ValueError('Declare --origin on each FILM reference: '+', '.join(unknown))
        brief['film']['origins']={r['id']:r['origin'] for r in references}
    rules = {r['id']:r for r in contract['rules']}
    regions = {(view['id'],reg['id']):reg for view in data['views'] for reg in view['regions']}
    features = data.get('features',{})
    _features(features,brief['focus'],rules,regions,level not in ('L1','L2'))
    if level in ('L4','L5','FILM') and not any(spec.get('regions') for spec in features.values()):
        raise ValueError('Link a distinctive feature to a local reference region for '+level)
    if level == 'L5':
        brief['survey'] = _survey(root,data,rules)
    brief['features'] = features
    return brief


def review_items(expected, observations, kind):
    expected = set(expected)
    if not isinstance(observations,dict) or set(observations) != expected:
        raise ValueError('Review each declared '+kind+' separately')
    pending = []
    for name, entry in observations.items():
        if not isinstance(entry,dict) or entry.get('status') not in ('pending','pass','revise'):
            raise ValueError('Supply pending, pass or revise for '+name)
        if not isinstance(entry.get('note'),str):
            raise ValueError('Supply a '+kind+' observation for '+name)
        if entry['status'] != 'pass' or not entry['note'].strip():
            pending.append('Review '+kind+' '+name+': '+entry['note'])
    return pending
