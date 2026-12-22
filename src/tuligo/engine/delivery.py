"""One dependency record for rendering, re-review, redelivery and studio inspection."""
from pathlib import Path
import json
import os
import re
import sys
from tuligo.engine.studio import digest, read, signature


def label_name(text):
    if not re.fullmatch('[a-zA-Z0-9_-]+', text):
        raise ValueError('Use a simple series name')
    return text


def receipt(root, label):
    return root/'cache'/('proof-'+label_name(label)+'.json')


def write(path, obj):
    with path.open('x', encoding='utf8') as f:
        json.dump(obj, f, ensure_ascii=False, allow_nan=False, indent=2)


def snapshot(paths):
    return {str(path): digest(path) for path in paths}


def check_files(files):
    for path, expected in files.items():
        if digest(Path(path)) != expected:
            raise ValueError('Dependency changed: '+str(path))


def install(pairs):
    """Same-volume, create-only publication. The last file is the commit marker."""
    added = []
    try:
        for source, target in pairs:
            # On Windows rename is exclusive. POSIX rename would overwrite.
            if os.name == 'nt':
                source.rename(target)
            else:
                os.link(source, target)
            added.append(target)
    except BaseException:
        for target in reversed(added):
            target.unlink(missing_ok=True)
        raise


def policy_nodes(policy):
    return dict(measure=signature({k:v for k,v in policy.items() if k!='controls'}),
                score=signature(policy.get('controls', [])))


def review_action(nodes, policy):
    now = policy_nodes(policy)
    if nodes['measure'] != now['measure']:
        return 'remeasure'
    if nodes['score'] != now['score']:
        return 'rescore'
    return 'unchanged'


def art_nodes(scene, art, post_keys):
    # The renderer exports its own field registry. Unknown inputs always dirty trace.
    trace = signature([scene, {k:v for k,v in art.items() if k not in post_keys}])
    post = signature([trace, {k:v for k,v in art.items() if k in post_keys}])
    return dict(trace=trace, post=post)


def graph(args, files, model, audit, bindings, gpu, art, policy, post_keys):
    nodes = dict(model=model, audit=audit, **policy_nodes(policy))
    nodes['scene'] = signature([model, files, bindings, args.width, args.spp,
                                args.trace_reference, gpu, sys.version, sys.platform])
    nodes.update(art_nodes(nodes['scene'], art, post_keys))
    # Byte order of the human-readable parameter files is part of an exact delivery.
    nodes['delivery'] = signature([nodes, json.dumps([art, policy], ensure_ascii=False,
                                   allow_nan=False), args.rounds, bool(args.audit)])
    return nodes


def publish(root, stage, label, record):
    files = {f.name: digest(f) for f in stage.iterdir() if f.is_file()}
    if not files:
        raise ValueError('Cannot publish an empty series')
    data = dict(version=3, label=label, files=files, **record)
    marker = receipt(root, label)
    tmp = stage/'commit.json'
    write(tmp, dict(data=data, checksum=signature(data)))
    # Legacy readers can continue to open rounds/<tag>.png. Publish summary last.
    order = sorted(files, key=lambda f:f.endswith('-summary.json'))
    install([(stage/f, root/'rounds'/f) for f in order] + [(tmp, marker)])


def verified(root, label, *, check_inputs=True):
    """Integrity check for a trusted local project, not a digital signature."""
    raw = read(receipt(root, label))
    if not isinstance(raw, dict) or not isinstance(raw.get('data'), dict):
        raise ValueError('Missing or obsolete delivery receipt')
    data = raw['data']
    if (raw.get('checksum') != signature(data) or data.get('version') != 3
            or data.get('label') != label or data.get('kind') != 'render'
            or not isinstance(data.get('files'), dict) or not data['files']):
        raise ValueError('Invalid render receipt: '+label)
    for name, expected in data['files'].items():
        if Path(name).name != name or digest(root/'rounds'/name) != expected:
            raise ValueError('Delivery changed: '+name)
    if check_inputs:
        check_files(data['inputs'])
    return data


def lookup(root, label, nodes, gpu):
    if not gpu:
        return False
    try:
        data = verified(root, label, check_inputs=False)
        if not data['repeatable'] or data['nodes']['delivery'] != nodes['delivery']:
            return False
    except (OSError, ValueError, KeyError, TypeError):
        return False
    print(json.dumps(dict(cache_hit=True, source=label,
          image=str(root/'rounds'/(label+'1.png')),
          summary=str(root/'rounds'/(label+'-summary.json')),
          visual_review_required=True)), flush=True)
    return True

