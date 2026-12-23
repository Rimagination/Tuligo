"""Image-space feedback on editable skins. Cameras, references and test areas are immutable."""
from copy import deepcopy
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

import numpy as np

from ..modeling import model
from .camera import basis, camera, read, save, trace
from .fitting import _slot
from .glb import hit, read_glb
from .organic import KINDS, build, dependency, required_links, verify
from .quality import fingerprint, validate
from .reconstruction import _board, _photo, compare, load_reference, project
from .regions import describe_regions, measure


class View:
    def __init__(self, root, spec):
        if set(spec)-{'reference','shot','min_iou','regions','landmarks','foreground','background','visible'}:
            raise ValueError("Unknown organic view field")
        self.ref = (root / spec['reference']).resolve()
        info, self.photo, self.mask = load_reference(self.ref)
        self.size = self.photo.size
        w,h = self.size
        shot = spec.get('shot', info['shot'])
        if not shot or (info['shot'] and shot != info['shot']):
            raise ValueError("Supply a locked camera consistent with the reference")
        self.shot = camera(None, h/w, shot=shot)
        if abs(self.shot['height_ratio']*w-h) > .51:
            raise ValueError('Wrong reference aspect ratio')
        self.minimum = spec.get('min_iou', 0)
        if not 0 <= self.minimum <= 1:
            raise ValueError('Invalid min_iou')
        self.regions = spec.get('regions', [])
        describe_regions(self.mask, self.regions)
        self.probes = []
        for kind, value in (('background', False), ('foreground', True)):
            for x,y in spec.get(kind, []):
                if not (0 <= x < w and 0 <= y < h) or self.mask[y,x] != value:
                    raise ValueError(f"Reference mask conflicts with {kind} at {x},{y}")
                self.probes.append((x,y,value))
        self.targets = spec.get('landmarks', [])
        for t in self.targets:
            x,y = t['xy']
            if (set(t) - {'part','xy','tol_px','uv'} or ('uv' in t and np.shape(t['uv']) != (2,))
                    or not (0 <= x < w and 0 <= y < h and 0 < t['tol_px'] < np.inf)):
                raise ValueError('Invalid landmark location or tolerance')
        self.eye, self.frame = basis(self.shot)
        self.focal = w*self.shot['lens_mm']/self.shot['sensor_mm']
        self.visible = spec.get('visible', [])
        self.rays = []
        for item in self.visible:
            x,y = item['xy']
            if not (0 <= x < w and 0 <= y < h and self.mask[y,x]):
                raise ValueError("Visible part sample must lie inside reference foreground")
            self.rays.append(self.frame @ [(x+.5-w/2)/self.focal, (h/2-y-.5)/self.focal, 1])

    def probe(self, tri):
        # A foreground silhouette alone cannot tell a buried pupil from an exposed one.
        if not self.rays:
            return []
        lo, hi = tri.min((0,1)), tri.max((0,1))
        far = np.linalg.norm(lo-self.eye)+np.linalg.norm(hi-lo)+1
        distances = []
        for direction in self.rays:
            # Cull only by a conservative ray/box test, never by rounded pixels.
            active = direction != 0
            t = (np.array([lo,hi])[:,active]-self.eye[active])/direction[active]
            depth = None
            if t.min(0).max() <= t.max(0).min()+1e-9:
                depth = hit(tri,self.eye,self.eye+direction*far)[1]
            distances.append(np.inf if depth is None else depth)
        return distances

    def landmarks(self, nodes, skins):
        # Explicit UV when an anatomical landmark is known, otherwise projected bounding-box centre.
        result = []
        for t in self.targets:
            part = t['part']
            if 'uv' in t:
                pt, _ = skins[part].sample(t['uv'])
            else:
                tri = nodes[part][0]
                pt = (tri.min((0,1))+tri.max((0,1)))/2
            x,y,z = (pt-self.eye) @ self.frame
            if z <= 0:
                raise ValueError('Landmark behind camera')
            xy = np.array(self.size)/2 + np.array([x,-y])*self.focal/z
            error = float(np.linalg.norm(xy-t['xy']))
            result.append(dict(**t, actual=xy.tolist(), error_px=error))
        return result

    def score(self, nodes, skins, predicted, depths):
        iou, regions = measure(self.mask, predicted, self.regions)
        loss, failures = 1-iou, []
        if iou < self.minimum:
            failures.append('silhouette')
        for x,y,value in self.probes:
            if predicted[y,x] != value:
                failures.append(f'mask/{x},{y}')
                loss += 1
        visible = []
        for i,item in enumerate(self.visible):
            if item['part'] not in nodes:
                raise ValueError('Unknown visible part '+item['part'])
            closest = min(depths, key=lambda k: depths[k][i])
            actual = closest if np.isfinite(depths[closest][i]) else None
            visible.append(dict(**item,actual=actual))
            if actual != item['part']:
                failures.append(f"visibility/{i}/{item['part']}")
                loss += 1
        for rule,row in zip(self.regions, regions):
            x,y,r,b = rule['box_xyxy']
            loss += (row['missing_px'] + row['excess_px']) / ((r-x)*(b-y))
            if row['failed']:
                failures.append('region/'+row['id'])
            if 'mean_error_px' in row:
                loss += row['mean_error_px']/max(r-x,b-y)
        landmarks = self.landmarks(nodes, skins)
        for i,t in enumerate(landmarks):
            if t['error_px'] > t['tol_px']:
                failures.append(f"landmark/{i}/{t['part']}")
            loss += t['error_px']/max(self.size)
        return dict(iou=iou, regions=regions, landmarks=landmarks, visible=visible, failures=failures, loss=loss)


class Evaluator:
    """Reuse unchanged components; parent changes invalidate their descendants."""
    def __init__(self, views, recipe, initial_path=None):
        self.views = views
        self.links = required_links(recipe)
        self.cache = {}
        self.checked = {}
        self.initial_path = initial_path
        self.fused = 'fusion' in recipe

    def fused_trial(self, recipe):
        from .fusion import regions
        # A single edit can change the whole surface. Score the actual remesh.
        with TemporaryDirectory() as folder:
            path = self.initial_path
            if path is None:
                path = Path(folder)/'trial.glb'
                model(recipe,path)
            self.initial_path = None
            nodes,_ = regions(path, recipe['fusion'])
        skins = {}
        for part in recipe['parts']:
            skins[part['name']] = build(part, skins)
        scores = []
        for v in self.views:
            mask,clipped = project(nodes,v.shot,v.size)
            if clipped:
                raise ValueError("Clipped fused mesh")
            depths = {k:v.probe(t) for k,(t,_) in nodes.items()}
            scores.append(v.score(nodes,skins,mask,depths))
        return scores,nodes,skins

    def trial(self, recipe):
        if self.fused:
            return self.fused_trial(recipe)
        nodes, skins, keys = {}, {}, {}
        masks = [np.zeros((v.mask.size+7)//8, dtype=np.uint8) for v in self.views]
        depths = [{} for _ in self.views]
        for part in recipe['parts']:
            name = part['name']
            parent = dependency(part)
            if parent and parent not in keys:
                raise ValueError('Parent must precede child')
            key = (part, keys.get(parent))
            if name not in self.cache or self.cache[name][0] != key:
                skin = build(part, skins)
                tri = skin.triangles().astype('f4').astype(float)
                projections = []
                for v in self.views:
                    mask, clipped = project({name:(tri,{})}, v.shot, v.size)
                    if clipped:
                        raise ValueError('Clipped part '+name)
                    projections.append((np.packbits(mask),v.probe(tri)))
                self.cache[name] = (deepcopy(key), skin, (tri,{}), projections)
            keys[name], skins[name], nodes[name], layers = self.cache[name]
            for (layer,d),mask,depth in zip(layers, masks, depths):
                mask |= layer
                depth[name] = d
        scores = [v.score(nodes, skins, np.unpackbits(m,count=v.mask.size).reshape(v.mask.shape).view(bool),d)
                  for v,m,d in zip(self.views,masks,depths)]
        return scores, nodes, skins

    def check(self, nodes):
        if self.fused:
            return  # Every fused trial has passed model()'s exported mesh checks.
        for pair in self.links:
            a,b = pair
            if pair in self.checked:
                first, second = self.checked[pair]
                if nodes[a] is first and nodes[b] is second:
                    continue
            verify(nodes, [pair])
            self.checked[pair] = nodes[a],nodes[b]


def _prefer(candidate, current):
    # Preserve every passed constraint. Allow a trade between views only when
    # it resolves a failed check and improves the aggregate objective.
    solved = any(len(n['failures']) < len(o['failures']) for n,o in zip(candidate,current))
    for new,old in zip(candidate, current):
        if not set(new['failures']) <= set(old['failures']):
            return False
        if new['loss'] > old['loss']+1e-10 and not (solved and not new['failures']):
            return False
    return sum(v['loss'] for v in candidate) < sum(v['loss'] for v in current)-1e-10


CHARACTER_ROUNDS = 2
CHARACTER_TRIALS = 12


def _character_errors(view, score):
    """Only unmet requirements drive a single-view study. Keep raw scores for review."""
    errors = {k: 1. for k in score['failures'] if k.startswith(('mask/', 'visibility/'))}
    if score['iou'] < view.minimum:
        errors['silhouette'] = view.minimum - score['iou']
    for i,t in enumerate(score['landmarks']):
        if t['error_px'] > t['tol_px']:
            errors['landmark', i] = (t['error_px']-t['tol_px']) / max(view.size)
    for rule,row in zip(view.regions, score['regions']):
        x,y,r,b = rule['box_xyxy']
        for metric in row['failed']:
            if metric == 'min_iou':
                excess = rule[metric] - row['iou']
            elif metric == 'max_mismatch_px':
                excess = (row['missing_px'] + row['excess_px'] - rule[metric]) / ((r-x)*(b-y))
            else:
                span,lines = (r-x,b-y) if rule['edge'] in ('left','right') else (b-y,r-x)
                excess = max(0, row[metric]-rule[metric])/span + row['unmatched_lines']/lines
            errors['region',row['id'],metric] = excess
    return errors


def _character_improves(view, candidate, current):
    new = _character_errors(view, candidate)
    old = _character_errors(view, current)
    # A fixed eye or gap outweighs a better silhouette within tolerance.
    # Never buy it with a new failure, even within the same local region.
    if not new.keys() <= old.keys():
        return False
    if len(new) < len(old):
        return True
    return (all(new[k] <= old[k] for k in new)
            and any(old[k]-new[k] >= .005 for k in new))


def optimize(recipe, adjust, rounds, evaluator, *, character=False):
    slots = [_slot(recipe, spec) for spec in adjust]
    if len({(id(obj),k) for obj,k in slots}) != len(slots):
        raise ValueError('Duplicate adjustment')
    initial, nodes, _ = evaluator.trial(recipe)
    evaluator.check(nodes)
    moves, trials, best = [], [], initial
    limit = min(rounds, CHARACTER_ROUNDS) if character else rounds
    stop = None
    sweeps = 0
    if character:
        if not initial[0]['failures']:
            stop = 'checks_met'
        elif not adjust or not rounds:
            stop = 'baseline_only'
    for n in range(limit if adjust else 0):
        if stop:
            break
        sweeps += 1
        previous_moves = len(moves)
        for spec,(obj,key) in zip(adjust, slots):
            start = choice = obj[key]
            step = spec['step'] * .5**n
            for delta in (-step, step):
                value = max(spec['min'], min(spec['max'], start+delta))
                if value == start:
                    continue
                trial = dict(part=spec['part'],path=spec['path'],before=start,value=value,round=n+1)
                trials.append(trial)
                obj[key] = value
                try:
                    scores, nodes, _ = evaluator.trial(recipe)
                    trial['loss'] = [v['loss'] for v in scores]
                    better = (_character_improves(evaluator.views[0], scores[0], best[0])
                              if character else _prefer(scores,best))
                    if better:
                        evaluator.check(nodes)
                        best, choice = scores, value
                except ValueError as error:
                    trial['rejected'] = str(error)
                finally:
                    obj[key] = choice
                if character:
                    if not best[0]['failures']:
                        stop = 'checks_met'
                    elif len(trials) >= CHARACTER_TRIALS:
                        stop = 'trial_limit'
                    if stop:
                        break
            if choice != start:
                moves.append(dict(part=spec['part'], path=spec['path'], round=n+1,
                                  before=start, after=choice, loss=[v['loss'] for v in best]))
            if stop:
                break
        if character and not stop and len(moves) == previous_moves:
            stop = 'no_progress'
    history = dict(initial=initial, selected=best, moves=moves, trials=trials)
    if character:
        history['character'] = dict(stop=stop or 'round_limit', sweeps=sweeps,
                                    max_sweeps=limit, max_trials=CHARACTER_TRIALS)
    return history


def lighting_trials(path, out, views, spec, spp):
    """Only compare exposures at identical pixels of the same immutable geometry."""
    art = spec.get('art', {})
    base = art.get('exposure', .89)
    trials, best, selected = [], None, base
    exposures = list(dict.fromkeys([base, *spec['exposures']]))
    if len(exposures) > 8 or not all(type(x) in (float,int) and 0 < x <= 10 for x in exposures):
        raise ValueError("Use up to eight exposure values in (0,10]")
    for i,exposure in enumerate(exposures):
        errors = []
        for j,v in enumerate(views):
            shot = trace(path, out/f'light-{i}-{j}', width=v.size[0], shot=v.shot, spp=spp,
                         art=dict(art,exposure=exposure))
            actual = np.asarray(_photo(shot['image']).convert('RGB'),float)[v.mask]
            target = np.asarray(v.photo.convert('RGB'),float)[v.mask]
            errors.append(float(np.abs(actual-target).mean()/255))
        trials.append(dict(exposure=exposure, rgb_mae=errors))
        if best is None or (sum(errors)<sum(best) and all(a<=b for a,b in zip(errors,best))):
            best, selected = errors, exposure
    return dict(art,exposure=selected), trials


def run(plan, folder, *, rounds=3, render=False, spp=64, character=False):
    if type(rounds) is not int or not 0 <= rounds <= 16:
        raise ValueError('Use 0 to 16 rounds')
    root, out = Path(plan).resolve().parent, Path(folder).resolve()
    spec = read(plan)
    if character and len(spec['views']) != 1:
        raise ValueError('Use --character only for one reference view. Keep multi-view checks in ordinary organic mode.')
    if set(spec)-{'recipe','views','adjust','orbit','art','exposures'}:
        raise ValueError('Unknown organic plan field')
    if not isinstance(spec.get('art',{}),dict) or len(spec.get('orbit', [])) > 12:
        raise ValueError('Use an art object and up to 12 orbital views')
    recipe = read(root/spec['recipe'])
    if any(p['kind'] not in KINDS for p in recipe['parts']):
        raise ValueError('Organic fitting accepts only organic, oval and patch parts')
    views = [View(root, v) for v in spec['views']]
    if not views:
        raise ValueError('At least one reference view required')
    out.mkdir(parents=True,exist_ok=False)
    save(out/'plan.json', spec)
    save(out/'initial.json', recipe)
    initial_stats = model(recipe, out/'initial.glb')
    evaluator = Evaluator(views, recipe, out/'initial.glb')
    history = optimize(recipe, spec.get('adjust', []), rounds, evaluator, character=character)
    save(out/'recipe.json', recipe)
    path = out/'model.glb'
    if (character or evaluator.fused) and not history['moves']:
        shutil.copyfile(out/'initial.glb',path)
        stats = initial_stats
    else:
        stats = model(recipe, path)
    quality = validate(path)
    save(out/'quality.json',quality)
    if evaluator.fused:
        from .fusion import regions
        nodes,_ = regions(path,recipe['fusion'])
        history['fusion'] = stats['fusion']
        skins = {}
        for part in recipe['parts']:
            skins[part['name']] = build(part,skins)
    else:
        nodes, _ = read_glb(path)
        _, _, skins = evaluator.trial(recipe)
    history.update(scene_sha256=fingerprint(path), contacts=stats.get('contacts', []), rounds=rounds)
    art = spec.get('art', {})
    if render and spec.get('exposures'):
        art, history['lighting'] = lighting_trials(path, out, views, spec, spp)
    save(out/'art.json', art)
    boards, failures = [], []
    cold = []
    for i,v in enumerate(views, 1):
        mask, clipped = project(nodes,v.shot,v.size)
        depths = {name:v.probe(t) for name,(t,_) in nodes.items()} if v.visible else {}
        score = v.score(nodes,skins,mask,depths)
        cold.append(score)
        selected = history['selected'][i-1]
        if (clipped or score['failures'] != selected['failures'] or score['iou'] != selected['iou']
                or not np.isclose(score['loss'],selected['loss'],rtol=0,atol=1e-8)):
            raise ValueError('Exported view does not match the selected geometry')
        failures.extend(f'view-{i}/'+k for k in score['failures'])
        before = out/f'initial-{i}'
        compare(out/'initial.glb', v.ref, before, shot=v.shot, regions=v.regions, min_iou=v.minimum)
        check = compare(path, v.ref, out/f'view-{i}', previous=before, render=render, spp=spp,
                        art=art)
        boards.append(check['board'])
    history['verified'] = cold
    save(out/'history.json',history)
    study = {}
    if character:
        from .preview import preview
        board = preview(path, out/'turntable.png', width=320, height=384, turntable=True)
        boards.insert(0, board['output'])
        study['character'] = dict(**history['character'], turntable=board['output'],
                                  warnings=board['warnings'],
                                  next_step='Review volume, expression, gaps and contacts in all four views. '
                                            'Repair visible defects or unmet checks directly. Do not restart pixel search.')
    if render and spec.get('orbit'):
        images = []
        for i,angle in enumerate(spec['orbit']):
            shot = trace(path, out/f'orbit-{i}', width=420, ratio=1.45, lens=105,
                         azimuth=float(angle),elevation=14,art=art,spp=spp)
            images.append((f'{angle} deg',_photo(shot['image'])))
        _board(out/'orbit.png',images)
        boards.append(str(out/'orbit.png'))
    return dict(folder=str(out), **study, **({'fusion':stats['fusion']} if evaluator.fused else {}),
                views=[dict(before=a['iou'],after=b['iou'])
                for a,b in zip(history['initial'],cold)], contacts=len(history['contacts']),
                moves=len(history['moves']),trials=len(history['trials']),boards=boards,
                passed_geometry=quality['passed'],failures=failures,
                review_required=bool(failures or not quality['passed']),
                visual_review_required=True,delivery_allowed=False)
