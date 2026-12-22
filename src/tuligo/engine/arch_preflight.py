"""Validate the source-to-brief mapping before allocating a revision or starting Sculta."""
from pathlib import Path
import math

from . import arch_build, arch_evidence, arch_intake
from .arch_constraints import DesignError, limits, platform_options

REQUIRED = 'width length height deck column_h diameter nx ny'.split()


def lint(brief):
    """Report independent input errors at once so the caller can fix them in a single edit."""
    fields = ('sources','bind','observed','assume','confirm','visual','derived')
    for name in fields:
        if not isinstance(brief.get(name, {}),dict):
            raise DesignError('BRIEF_SHAPE','Expected a JSON object.',field=name)
    failures = []
    def flag(field, hint, **values):
        failures.append(dict(field=field,hint=hint,**values))

    for key in ('nx','ny'):
        if key in brief.get('bind',{}):
            flag('bind.'+key, 'Lengths alone use bind. Put column counts in observed as [count,source] including corners.')
    for key in ('outer_width','outer_length'):
        if key in brief.get('bind',{}):
            flag('bind.'+key, 'Only bind upper width and length. Put outside dimensions in visual.envelope_m.')
    for key in ('assume','observed'):
        section=brief.get(key,{})
        for name in ('cornice','pediment','architrave'):
            if name in section:
                flag(key+'.'+name, 'Unsupported component parameter. Use entablature for the total band height. '
                     'Gable rise follows from total height minus deck, column_h and entablature.')
        for name,choices in [('order',('doric','ionic','plain')),('slope_material',('tile','stone')),
                             ('roof',('gable','dome','attic')),('frieze',(True,False)),('panels',(True,False)),
                             ('arched',(True,False)),('open_bay',(True,False))]:
            if name not in section:
                continue
            val=section[name]
            if key=='observed':
                if not isinstance(val,list) or len(val)!=2:
                    flag(key+'.'+name,'Use [value,source].')
                    continue
                val=val[0]
            if not isinstance(val,type(choices[0])) or val not in choices:
                flag(key+'.'+name,'Use one of the allowed values with the given type and case.',
                     actual=val,allowed=list(choices))
    visual=brief.get('visual',{})
    if ('envelope_basis' in visual and 'envelope_basis' in brief and
            visual['envelope_basis']!=brief['envelope_basis']):
        flag('envelope_basis','Resolve conflicting envelope bases in the root and visual sections.')
    if failures:
        raise DesignError('BRIEF_FIELDS','Resolve listed fields together and recheck before building.',fields=failures)


def prepare(folder, brief):
    if not isinstance(brief, dict) or not isinstance(brief.get('title'), str) or not brief['title'].strip():
        raise DesignError('MISSING_TITLE', 'Set title to a nonempty string in brief.json.')
    lint(brief)
    for sid, spec in brief.get('sources', {}).items():
        if not isinstance(spec, dict) or not spec.get('ref') or not spec.get('file'):
            raise DesignError('SOURCE_FORMAT', 'Each source needs file and ref fields.', source=sid)
        name = spec['file']
        if Path(name).name != name or not (folder/name).is_file() or (folder/name).resolve().parent != folder:
            raise DesignError('SOURCE_FILE', 'Use a local source file in the brief folder.', source=sid, file=name)
        if Path(name).suffix.lower() == '.json':
            raise DesignError('INTERMEDIATE_INPUT', 'Use the original document in sources, '
                              'not the JSON from intake or evidence.', source=sid, file=name)
    try:
        values, evidence, scans = arch_intake.resolve(folder, brief)
    except DesignError:
        raise
    except (KeyError, ValueError, TypeError, IndexError, AttributeError) as err:
        raise DesignError('SOURCE_BINDING', 'Check original files, zero-based bind entries and '
                          'observed pairs [value,source]. Resolve conflicting readings before building.',
                          detail=str(err)[:480]) from err
    missing = [k for k in REQUIRED if k not in values]
    if missing:
        raise DesignError('MISSING_FIELD', 'Bind source values, use observed pairs for counts and '
                          'assume only for unmeasured values.', fields=missing)
    locked = sorted(k for k, e in evidence.items() if e['state'] != 'assumed')
    try:
        q, report = check_values(folder, brief, values, scans)
    except DesignError as err:
        err.issue['locked'] = locked
        if err.issue.get('field') in locked:
            err.issue.pop('suggested_m', None)
            err.issue.pop('choices',None)
            err.issue['review_required'] = True
        raise
    except (ValueError, KeyError, TypeError, OverflowError) as err:
        raise DesignError('PARAMETER_CONFLICT', 'Review assumed parameters against the template.',
                          detail=str(err), locked=locked) from err
    report.update(locked=locked, assumed=sorted(brief.get('assume', {})))
    for record in evidence.values():
        if record.get('state')=='documented' and any(
                'derived' in r.get('context','').lower() or '推算' in r.get('context','')
                for r in record.get('readings', [])):
            record.update(state='derived', formula='Marked as derived in the referenced document')
    return values, evidence, scans, q, report


def check_values(folder, brief, v, scans):
    for key, expected in brief.get('confirm', {}).items():
        if key not in v or not math.isclose(v[key], expected, rel_tol=0, abs_tol=.00001):
            raise DesignError('CONFIRM_CONFLICT', 'Recheck source binding and independent transcription.',
                              field=key, actual=v.get(key), expected=expected)
    report, data = arch_evidence.collect(folder, scans)
    # Descriptions can be ambiguous. Never infer an unlabelled count or silently
    # replace a design decision. Explicit sources take precedence over estimates.
    w, l = v['width'], v['length']
    axes = ('nx', 'ny') if w <= l else ('ny', 'nx')
    pairs = [('short_count', axes[0]), ('long_count', axes[1])]
    pairs.extend((k, k) for k in ('width', 'length', 'height', 'column_h', 'diameter', 'deck'))
    for source, field in pairs:
        if source in data and field in v and abs(data[source]-v[field]) > 1e-6:
            raise DesignError('SOURCE_CONFLICT', 'Review the labelled evidence. Do not change '
                              'the drawing to satisfy a model assumption.', field=field,
                              actual=v[field], readings=[c for c in report['candidates'] if c['field']==source])
    q = arch_build.solve(v)
    summary = dict(limits=limits(q), pitch_m=[q['x_pitch'], q['y_pitch']],
                   perimeter_columns=2*(q['nx']+q['ny'])-4, roof_rise_m=q['height']-q['roof_z'],
                   unresolved_labels=report['conflicts'], unbound_review=report['review'])
    if report['conflicts']:
        # A deliberate choice between labelled revisions is part of the record.
        # It cannot override a locked reading, a confirm value, or a geometric test.
        decisions = brief.get('selections', {})
        accepted, unresolved = {}, []
        for key in report['conflicts']:
            choice = decisions.get(key,{}) if isinstance(decisions,dict) else {}
            bound = brief.get('bind',{}).get(key)
            ref = choice.get('ref') if isinstance(choice,dict) else None
            reason = choice.get('reason') if isinstance(choice,dict) else None
            choices = [r for r in report['candidates'] if r['field']==key and 'ref' in r]
            if (isinstance(ref,str) and ref == bound and isinstance(reason,str) and reason.strip()
                    and any(r['ref']==ref and r['value']==v.get(key) for r in choices)):
                accepted[key] = dict(ref=ref,reason=reason,candidates=choices)
            else:
                unresolved.append(key)
        if unresolved:
            raise DesignError('EVIDENCE_CONFLICT', 'Resolve contradictory source labels. To select '
                              'a documented revision, bind its exact ref and cite selections[field].ref and reason.',
                              fields=unresolved)
        summary.update(selections=accepted,unresolved_labels=[])
    envelope = brief.get('visual', {}).get('envelope_m')
    if envelope is not None and (len(envelope)!=3 or not all(
            isinstance(x, (float,int)) and math.isfinite(x) and x>0 for x in envelope)):
        raise DesignError('ENVELOPE_FORMAT', 'Use three positive metres in visual.envelope_m.')
    basis = brief.get('envelope_basis',brief.get('visual',{}).get('envelope_basis'))
    if basis not in (None, 'base', 'overall'):
        raise DesignError('ENVELOPE_BASIS','Use base for a stepped footprint or overall for mesh bounds.')
    if all(k in data for k in ('outer_width','outer_length','width','length')):
        recorded = [data['outer_width'], data['outer_length'], v['height']]
        if envelope is not None and any(abs(x-y)>.002 for x,y in zip(envelope,recorded)):
            raise DesignError('ENVELOPE_CONFLICT','Review visual.envelope_m against outer dimensions.',
                              actual_m=envelope, documented_m=recorded)
        if basis is None:
            summary['outer_candidate_m'] = recorded
            summary['review_basis'] = 'Use envelope_basis=base only when outer dimensions refer to the lowest platform.'
    # Do not apply the footprint equation to a roof overhang.
    if basis == 'base':
        if envelope is None:
            raise DesignError('UNVERIFIED_ENVELOPE', 'Set visual.envelope_m for post-build verification.')
        choices = platform_options(envelope[:2], (w,l), q['steps'])
        size = [x + 2*(q['steps']-1)*q['plinth_step'] for x in (w,l)]
        if any(abs(x-y)>.002 for x,y in zip(size,envelope)):
            raise DesignError('PLINTH_OFFSETS','For a stepped base solve each half-difference '
                              'across steps-1 intervals.',field='plinth_step',actual_m=q['plinth_step'],
                              actual_base_m=size,expected_base_m=envelope[:2],
                              choices=choices or platform_options(envelope[:2], (w,l)))
        summary['footprint_m'] = size
    if envelope and abs(envelope[2]-q['height'])>.002:
        raise DesignError('HEIGHT_CONFLICT','Review height against the declared envelope.',
                          field='height',actual_m=q['height'],expected_m=envelope[2])
    return q, summary


def check(folder):
    folder = Path(folder).resolve(strict=True)
    if not (folder/'brief.json').is_file():
        raise DesignError('MISSING_BRIEF','Write brief.json using original documents. See tuligo evidence --help.')
    return prepare(folder, arch_intake.read(folder/'brief.json'))[-1]
