"""Native, fixed-topology edits on one source GLB. Never certify a changed model against its parent."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from copy import deepcopy
import hashlib
import json
import math
import struct
import subprocess
import time

from . import aec_release, camera, proof, revisions
from .delivery import check_files, snapshot, write
from .studio import digest, read

# The material bindings and background must remain fixed in this session.
LOOK_FIELDS = {'direct', 'fill', 'sun_angle', 'warmth', 'cloud_cover', 'wave_phase', 'wave_time_s',
               'exposure', 'bloom', 'haze', 'contrast', 'saturation', 'shoulder', 'glare'}
PBR_FACTORS = {'tint', 'gain', 'normal_scale', 'metallic_mul', 'roughness_mul'}


def frame_art(art, frame):
    """Absolute material overrides. A missing entry restores the source values."""
    current = {**art, **frame.get('look', {})}
    if frame.get('pbr'):
        current['pbr'] = deepcopy(art.get('pbr', {}))
        for key, spec in frame['pbr'].items():
            if key not in current['pbr']:
                raise ValueError(f'No bound PBR material {key}')
            current['pbr'][key].update(spec)
    return current


def metadata(path):
    with path.open('rb') as f:
        magic, version, total, n, typ = struct.unpack('<4sIIII', f.read(20))
        if (magic, version, total, typ) != (b'glTF', 2, path.stat().st_size, 0x4e4f534a) or n > total-28:
            raise ValueError('Expected a static GLB with an embedded buffer')
        return json.loads(f.read(n))


def finite(value):
    return type(value) in (int, float) and math.isfinite(value) and abs(value) <= 3.4e38


def binary_digest(path):
    with path.open('rb') as f:
        f.seek(12)
        f.seek(20 + struct.unpack('<I', f.read(4))[0])
        return hashlib.file_digest(f, 'sha256').hexdigest()


def verify_export(original, binary, edits, path):
    expected = deepcopy(original)
    for node in expected['nodes']:
        change = edits.get(node.get('name'))
        if not change:
            continue
        if 'scale' in change:
            x, y, z = change['scale']
            node['scale'] = [a*b for a,b in zip(node.get('scale', [1.]*3), (x,z,y))]
        if 'offset_m' in change:
            x, y, z = change['offset_m']
            node['translation'] = [a+b for a,b in zip(node.get('translation', [0.]*3), (x,z,-y))]
        if 'rotation_deg' in change:
            def product(a,b):
                x,y,z,w=a
                i,j,k,r=b
                return [w*i+x*r+y*k-z*j,w*j+y*r+z*i-x*k,
                        w*k+z*r+x*j-y*i,w*r-x*i-y*j-z*k]
            a,b,c=(math.radians(v)/2 for v in change['rotation_deg'])
            q=node.get('rotation',[0.,0.,0.,1.])
            for axis,angle in [(0,a),(2,-b),(1,c)]:
                delta=[0.,0.,0.,math.cos(angle)]
                delta[axis]=math.sin(angle)
                q=product(delta,q)
            length=math.hypot(*q)
            node['rotation']=[v/length for v in q]
    actual = metadata(path)
    for node, other in zip(expected['nodes'], actual['nodes']):
        if 'rotation_deg' in edits.get(node.get('name'), {}):
            q = other.get('rotation')
            if (not isinstance(q, list) or len(q) != 4 or not all(map(finite, q))
                    or math.dist(node['rotation'], q) > 1e-12):
                raise ValueError('Unexpected rotation: '+node['name'])
            node['rotation'] = q
    if actual != expected or binary_digest(path) != binary:
        raise ValueError(f'Unexpected change to GLB metadata or embedded geometry: {path}')


def validate(plan, doc):
    if not isinstance(plan, dict) or set(plan) != {'frames'} or not isinstance(plan['frames'], list) or not plan['frames']:
        raise ValueError('Expected a nonempty frames array')
    names = {}
    for node in doc['nodes']:
        if node.get('name'):
            names.setdefault(node['name'], []).append(node)
    active = set()
    pending = list(doc['scenes'][doc.get('scene', 0)]['nodes'])
    while pending:
        index = pending.pop()
        if index in active:
            raise ValueError('Cyclic or repeated node')
        active.add(index)
        pending.extend(doc['nodes'][index].get('children', []))
    visible = {doc['nodes'][i].get('name') for i in active}
    for frame in plan['frames']:
        if (not isinstance(frame, dict) or set(frame) - {'nodes', 'look', 'pbr'}
                or not isinstance(frame.get('nodes'), dict)):
            raise ValueError('Expected nodes and optional look in every frame')
        look = frame.get('look', {})
        if not isinstance(look, dict) or set(look)-LOOK_FIELDS or not all(map(finite, look.values())):
            raise ValueError('Use supported numeric lighting and post controls only')
        pbr = frame.get('pbr', {})
        if not isinstance(pbr, dict):
            raise ValueError('Expected material names and PBR factors')
        for key, params in pbr.items():
            if (not isinstance(key, str) or not key or not isinstance(params, dict)
                    or not params or set(params)-PBR_FACTORS):
                raise ValueError('Expected an existing material and PBR factors only')
            for param, value in params.items():
                values = value if param == 'tint' else [value]
                if (not isinstance(values, list) or len(values) != (3 if param == 'tint' else 1)
                        or not all(finite(v) and 0 <= v <= 100 for v in values)):
                    raise ValueError(f'Invalid material factor {key}.{param}')
        for name, spec in frame['nodes'].items():
            if (not name or name not in visible or len(names.get(name, [])) != 1 or
                    'mesh' not in names[name][0] or 'matrix' in names[name][0]):
                raise ValueError('Expected a unique active TRS mesh node: '+str(name))
            if not isinstance(spec, dict) or not spec or set(spec)-{'scale', 'offset_m','rotation_deg'}:
                raise ValueError('Use scale, offset_m or rotation_deg for '+name)
            for key, v in spec.items():
                if (not isinstance(v, list) or len(v) != 3 or not all(map(finite, v))
                        or (key == 'scale' and min(v) <= 0)):
                    raise ValueError('Invalid transform: '+name+' '+key)


def _components(value, n, name):
    if not isinstance(value, list) or len(value) != n or not all(map(finite, value)):
        raise ValueError(f'{name} needs {n} finite numbers')
    return value


def validate_relight(frames, art):
    relight = art.get('field_relight')
    if relight is None:
        return
    if not isinstance(relight, dict) or isinstance(art.get('softboxes'), list):
        raise ValueError('field_relight requires a field sky without softboxes')
    if not finite(art.get('field_sky')) or art['field_sky'] <= 0:
        raise ValueError('field_relight requires positive field_sky')
    for key in ('sun_rgb', 'sky_rgb', 'horizon_rgb'):
        if key in relight and min(_components(relight[key], 3, key)) < 0:
            raise ValueError(f'{key} cannot contain negative radiance')
    glow = relight.get('horizon_glow', 0)
    if not finite(glow) or glow < 0:
        raise ValueError('horizon_glow must be finite and nonnegative')
    for frame in frames:
        look = frame.get('look', {})
        angle = look.get('sun_angle', art.get('sun_angle', 1.63))
        direct = look.get('direct', art.get('direct', 7.8))
        if not finite(angle) or not .4 <= angle <= 70:
            raise ValueError('sun_angle must be a diameter in [0.4, 70] degrees')
        if not finite(direct) or direct < 0:
            raise ValueError('direct must be finite and nonnegative')


def _water_lights(spec):
    if not isinstance(spec, dict) or not isinstance(spec.get('lamps'), list):
        raise ValueError('water_lights requires a list of lamps')
    left, bottom, right, top = _components(spec.get('bounds_m'), 4, 'bounds_m')
    z, roughness = spec.get('z_m', 0), spec.get('roughness', .06)
    if not finite(z) or left >= right or bottom >= top:
        raise ValueError('water_lights requires finite z_m and ordered bounds_m')
    if not finite(roughness) or not .01 <= roughness <= 1:
        raise ValueError('water_lights roughness must be in [0.01, 1]')
    for lamp in spec['lamps']:
        if not isinstance(lamp, dict) or _components(lamp.get('position_m'), 3, 'position_m')[2] <= z:
            raise ValueError('Each lamp must be above the surface')
        if min(_components(lamp.get('intensity'), 3, 'intensity')) < 0:
            raise ValueError('Lamp intensity cannot be negative')


def validate_water(frames, doc, art):
    """Check the active surface after the same material remapping as the GLB loader."""
    timed = ['wave_time_s' in frame.get('look', {}) for frame in frames]
    height = art.get('swell_m', 0)
    if not finite(height) or height < 0:
        raise ValueError('swell_m must be finite and nonnegative')
    rows = art.get('wind_rows_m', 0)
    if not finite(rows) or rows < 0 or (rows and not height):
        raise ValueError('wind_rows_m must be nonnegative and needs positive swell_m when enabled')
    if not finite(art.get('wind_heading_deg', 90)):
        raise ValueError('wind_heading_deg must be finite')
    if 'water_lights' in art:
        _water_lights(art['water_lights'])
    wakes = art.get('boat_wakes', [])
    if not isinstance(wakes, list) or (wakes and not height):
        raise ValueError('boat_wakes needs a list of emitters and positive swell_m')
    for wake in wakes:
        if not isinstance(wake, dict) or set(wake) != {
                'origin_m', 'velocity_m_s', 'length_m', 'beam_m', 'height_m'}:
            raise ValueError('Expected boat wake origin, velocity, length, beam and height')
        for key in ('origin_m', 'velocity_m_s'):
            pair = wake[key]
            if not isinstance(pair, list) or len(pair) != 2 or not all(map(finite, pair)):
                raise ValueError('Expected finite XY components for '+key)
        if (not 1e-6 < math.hypot(*wake['velocity_m_s']) < 1e18
                or any(not finite(wake[k]) or wake[k] <= 0 for k in ('length_m', 'beam_m', 'height_m'))):
            raise ValueError('Use nonzero boat speed and positive wake dimensions')
    if any(timed):
        if not all(timed):
            raise ValueError('Specify wave_time_s for every frame of a water sequence')
        if not height:
            raise ValueError('wave_time_s requires positive swell_m in art')
    drift = any('wave_phase' in f.get('look', {}) for f in frames)
    if not (height or drift):
        return
    edited = {name for frame in frames for name in frame['nodes']}
    found = False
    pending = [(i, False) for i in doc['scenes'][doc.get('scene', 0)]['nodes']]
    while pending:
        index, inherited = pending.pop()
        node = doc['nodes'][index]
        name = node.get('name', '')
        moving = inherited or name in edited
        pending.extend((i, moving) for i in node.get('children', []))
        if 'mesh' not in node:
            continue
        for p in doc['meshes'][node['mesh']]['primitives']:
            source = doc['materials'][p['material']].get('name', '') if 'material' in p else ''
            key = art.get('aliases', {}).get(source, source)
            key = art.get('node_materials', {}).get(name, key)
            key = art.get('surface_overrides', {}).get(name, {}).get(key, key)
            found |= key == 'river'
            if wakes and key.startswith('wake_foam_'):
                suffix = key.removeprefix('wake_foam_')
                if moving or not suffix.isascii() or not suffix.isdecimal() or int(suffix) >= len(wakes):
                    raise ValueError('Use fixed wake_foam_N geometry with a valid boat_wakes index')
            if moving and (key == 'river' or (drift and key.startswith('w_'))):
                raise ValueError('Keep the animated water mesh fixed and move separate objects')
    if height and not found:
        raise ValueError('swell_m requires an active river material')


def iterate(scene, plan, folder, *, width=1920, spp=64, verify=False, full_recompute=False,
            serial_previews=False, camera_path=None, frames_only=False, gpu_edits=False,
            sobol=False, oidn_shared=None, adaptive_min=None, **camera_options):
    """Render absolute variants. Only complete batches get a manifest. Keep failed diagnostics."""
    if frames_only and verify:
        raise ValueError('Independent mesh verification requires per-frame GLB exports')
    if oidn_shared and (not Path(oidn_shared).is_absolute() or not Path(oidn_shared).is_file()):
        raise ValueError('Provide an absolute path to a trusted OIDN 2.x library')
    if adaptive_min is not None and (type(adaptive_min) is not int or not 16<=adaptive_min<=spp):
        raise ValueError('Adaptive minimum must be between 16 and the sample ceiling')
    start = time.perf_counter()
    scene, root = Path(scene).resolve(strict=True), Path(folder).resolve()
    plan = plan if isinstance(plan, dict) else read(Path(plan))
    original = metadata(scene)
    validate(plan, original)
    art = camera.read(camera_options['art']) if camera_options.get('art') else {}
    validate_relight(plan['frames'], art)
    validate_water(plan['frames'], original, art)
    if camera_path is not None and (len(camera_path)!=len(plan['frames']) or
            camera_options.get('shot') or camera_options.get('preset')=='dusk'):
        raise ValueError('Use one camera pose per frame with unlocked lighting and camera')
    if adaptive_min is not None:
        art = dict(art)
        art['adaptive']={'relative_error':.035,**art.get('adaptive',{}),'min_spp':adaptive_min}
        camera_options['art']=art
    world=camera_path is not None and isinstance(camera_path[0],dict)
    if world:
        ratio=camera_options.get('ratio',.625)
        if not all(isinstance(p,dict) for p in camera_path):
            raise ValueError('Use one camera convention per sequence')
        camera_path=[camera.camera(None,ratio,shot=p) for p in camera_path]
        sun=('azimuth_deg','elevation_deg','sun_from_right')
        if any(abs(p['height_ratio']-ratio)>1.e-8 or any(
                p.get(k)!=camera_path[0].get(k) for k in sun) for p in camera_path):
            raise ValueError('Split a sequence when changing aspect or sun direction')
        camera_options['shot']=camera_path[0]
    prepared = camera.trace(scene, root, width=width, spp=spp, prepare=True, **camera_options)
    views=[]
    if camera_path is not None:
        import numpy as np
        box=np.asarray(prepared['bounds_m'])
        for entry in camera_path:
            pose=entry if world else camera.camera(box,camera_options.get('ratio',.625),*entry)
            if not camera_options.get('no_floor') and (pose['eye_m'][2]>box[0,2])!=prepared['studio_floor']:
                raise ValueError('Split the shot at a studio floor transition')
            views.append(pose)
    write(root/'edits.json', plan)
    binary = binary_digest(root/'Plant.glb') if verify else None
    dest = root/'frames'
    dest.mkdir()
    args = proof.options([str(root), '--width', str(width), '--spp', str(spp), '--rounds', '1'])
    env = proof.environment(args)
    env['CARGO_NET_OFFLINE'] = 'true'
    program, _, _ = proof.Runtime().prepare(env, False, device=False)
    renderer = aec_release.executable(*program, 'waterframe')
    inspect = aec_release.executable(*program, 'proofs')
    files = snapshot([root/p for p in ('Plant.glb', 'art.json', 'shot.json', 'edits.json')])
    art = read(root/'art.json')
    looks = [frame_art(art, frame) for frame in plan['frames']]
    env.pop('TULIGO_TRACK_MATERIALS', None)
    if not full_recompute and any(frame.get('pbr') for frame in plan['frames']):
        env['TULIGO_TRACK_MATERIALS'] = '1'
    shelf, bindings, deps = proof.assets(root, read(root/'shot.json'), art, program[0])
    files.update(deps)
    if bindings:
        binding_file = root/'bindings.json'
        write(binding_file, bindings)
        env['AEC_PBR'] = str(binding_file)
        files.update(snapshot([binding_file]))
        shelf.lock(root/'assets.lock.json')
    frames = revisions.Frames(not full_recompute)
    results = []
    mode = '--edit-check' if verify else '--edit'
    # Pure camera paths need one copy of the GLB for the entire batch.
    static=bool(views) and not verify and not any(f['nodes'] for f in plan['frames'])
    omit_models = frames_only and not static
    engine=[renderer]
    if oidn_shared:
        engine.extend(['--oidn-shared',str(oidn_shared)])
    if sobol:
        engine.append('--sobol')
    command=engine.copy()
    if not static:
        if gpu_edits:
            command.append('--gpu-edits')
        if omit_models:
            command.append('--frames-only')
    if views:
        command.append('--sequence')
    if not static:
        command.append(mode)
    budget = [str(width), str(spp)]

    def finish(i, prefix, begin, frame_env):
        model = root/'Plant.glb' if static else prefix.with_suffix('.glb')
        image = prefix.with_suffix('.png')
        timing = read(prefix.with_suffix('.json'))
        subprocess.run([inspect, image, prefix], cwd=root, env=frame_env, check=True)
        proof.verify_frame(prefix, timing, read(dest/f'{i:04d}-quality.json'), args)
        sha = digest(image)
        if verify:
            verify_export(original, binary, plan['frames'][i]['nodes'], model)
            if not timing['edit'].get('mesh_verified'):
                raise ValueError(f'Mesh mismatch at frame {i}. See {dest}')
        if omit_models and not timing['edit'].get('frames_only'):
            raise ValueError('The renderer did not acknowledge the frames-only session')
        return dict(index=i, model=None if omit_models else ('../Plant.glb' if static else model.name), image=image.name,
                    model_sha256=None if omit_models else (prepared['scene_sha256'] if static else digest(model)),
                    image_sha256=sha, timing=timing, elapsed_s=time.perf_counter()-begin)

    # Pipeline one completed PNG through the Rust checker while the GPU traces the next.
    # Verification launches a separate GPU process, so keep that path sequential.
    pipeline = not (verify or full_recompute or serial_previews)
    pending = None
    checker = ThreadPoolExecutor(max_workers=1)
    t0 = time.perf_counter()
    try:
        for i, frame in enumerate(plan['frames']):
            begin = time.perf_counter()
            prefix = dest/f'{i:04d}'
            if not static:
                write(dest/f'{i:04d}-nodes.json', frame['nodes'])
            if views:
                write(dest/f'{i:04d}-view.json', views[i])
            settings = dest/f'{i:04d}-art.json'
            write(settings, looks[i])
            env['AEC_ART'] = str(settings)
            with prefix.with_suffix('.log').open('x', encoding='utf8') as log:
                frames.render([*command, *budget, str(prefix)], root, env, log, prepared['scene_sha256'])
            if pipeline:
                if pending is not None:
                    results.append(pending.result())
                pending = checker.submit(finish, i, prefix, begin, env.copy())
            else:
                results.append(finish(i, prefix, begin, env))
    finally:
        try:
            frames.close()
        finally:
            checker.shutdown(wait=True)
    if pending is not None:
        results.append(pending.result())
    # Release the resident Vulkan device before opening a second device for cold checks.
    # Restore the individual frame's art explicitly, since env now points at the last one.
    if verify:
        for result in results:
            begin = time.perf_counter()
            i = result['index']
            model, image = dest/result['model'], dest/result['image']
            settings = dest/f'{i:04d}-art.json'
            if (read(settings) != looks[i] or digest(model) != result['model_sha256'] or
                    digest(image) != result['image_sha256']):
                raise ValueError(f'Frame {i} changed before independent verification')
            cold = dest/f'{i:04d}-cold'
            if views:
                write(dest/f'{i:04d}-cold-view.json', views[i])
            with cold.with_suffix('.log').open('xb') as log:
                subprocess.run([*engine, *(['--sequence'] if views else []), *budget, cold], cwd=root,
                               env=dict(env, AEC_ART=str(settings), AEC_MODEL=str(model)),
                               stdout=log, stderr=subprocess.STDOUT, check=True)
            if result['image_sha256'] != digest(cold.with_suffix('.png')):
                raise ValueError(f'Cold render mismatch at frame {i}. See {dest}')
            result['cold_s'] = time.perf_counter()-begin
            result['elapsed_s'] += result['cold_s']
    batch = time.perf_counter()-t0
    check_files(files)
    manifest = root/'iterations.json'
    report = dict(schema=1, source=prepared['scene_sha256'], frames=results, full_recompute=full_recompute,
                  pipelined_previews=pipeline, frames_only=frames_only, gpu_edits=gpu_edits,
                  sobol=sobol, oidn_shared=bool(oidn_shared),
                  verified=verify, batch_s=batch, total_s=time.perf_counter()-start, warnings=prepared['warnings'],
                  delivery_allowed=False,
                  visual_review_required=True, reconstruction_verified=False)
    write(manifest, report)
    return dict(report=str(manifest), folder=str(dest), frames=len(results), batch_s=batch,
                resident_frames=sum(row['timing']['edit']['resident'] for row in results),
                verified=verify, full_recompute=full_recompute, warnings=prepared['warnings'],delivery_allowed=False,
                visual_review_required=True, reconstruction_verified=False)
