"""Editorial timing and sparse camera studies. Never render or grant approval."""
from decimal import Decimal, ROUND_CEILING, ROUND_HALF_UP
from pathlib import Path

from .camera import read, save


def _frames(value, fps, *, minimum=False):
    if type(value) not in (int, float) or not 0 <= value <= 100000:
        raise ValueError('Use finite nonnegative seconds within the timeline')
    frames = Decimal(str(value)) * fps
    return int(frames.to_integral_value(rounding=ROUND_CEILING if minimum else ROUND_HALF_UP))


def _sheet(source):
    doc = read(source)
    if not isinstance(doc, dict) or doc.keys() - {'fps', 'beats', 'message', 'silent'}:
        raise ValueError('Expected fps and beats, with optional message and silent')
    fps, beats = doc.get('fps'), doc.get('beats')
    if type(fps) is not int or not 1 <= fps <= 120 or not isinstance(beats, list) or not beats:
        raise ValueError('Supply integer fps 1..120 and at least one beat')
    silent = doc.get('silent', False)
    if type(silent) is not bool or not isinstance(doc.get('message', ''), str):
        raise ValueError('Use boolean silent and a text message')
    start, rows, blockers = 0, [], []
    text = {'visual', 'camera', 'sound', 'check'}
    for i, beat in enumerate(beats, 1):
        if not isinstance(beat, dict) or beat.keys() - text - {'end_s', 'end_frame', 'hit_s', 'read_s'}:
            raise ValueError(f'Unknown beat fields at beat {i}')
        if 'visual' not in beat or any(not isinstance(beat[k], str) or not beat[k].strip()
                                       for k in text & beat.keys()):
            raise ValueError(f'Beat {i} needs a visual and nonempty descriptions')
        if silent and 'sound' in beat:
            raise ValueError(f'Beat {i} contradicts silent=true')
        if ('end_s' in beat) == ('end_frame' in beat):
            raise ValueError(f'Beat {i} needs exactly one of end_s or exclusive end_frame')
        end = beat['end_frame'] if 'end_frame' in beat else _frames(beat['end_s'], fps)
        if type(end) is not int or not start < end <= 100000:
            raise ValueError(f'Beat {i} collapses or exceeds the 100000-frame limit')
        hit = _frames(beat['hit_s'], fps) if 'hit_s' in beat else None
        if hit is not None and not start <= hit < end:
            raise ValueError(f'Beat {i} hit_s must fall inside its frame range')
        anchor = hit if hit is not None else start
        need = _frames(beat.get('read_s', 0), fps, minimum=True)
        if need > end - anchor:
            blockers.append(dict(beat=i, issue='reading_time', missing_frames=need-(end-anchor)))
        samples = {start, (start+end)//2, end-1}
        if hit is not None:
            samples.update(range(max(start, hit-1), min(end, hit+2)))
        rows.append(dict(start=start, stop=end, hit=hit, read_frames=need, preview=sorted(samples),
                         **{k: beat[k] for k in sorted(text & beat.keys())}))
        start = end
    return dict(fps=fps, silent=silent, frames=start, message=doc.get('message', ''),
                beats=rows, blockers=blockers)


def _changes(old, new):
    """Compare declared tracks, never infer that two media files are identical."""
    def spans(sheet):
        return [(b['start'], b['stop']) for b in sheet['beats']]
    if old['fps'] != new['fps'] or spans(old) != spans(new):
        return dict(scope='retime', preview=sorted({j for b in new['beats'] for j in b['preview']}))
    picture, sound, review, samples = [], [], [], set()
    for i, (a, b) in enumerate(zip(old['beats'], new['beats']), 1):
        if any(a.get(k) != b.get(k) for k in ('visual', 'camera', 'hit')):
            picture.append(i)
        if a.get('sound') != b.get('sound') or old['silent'] != new['silent']:
            sound.append(i)
        if a != b or old['message'] != new['message'] or old['silent'] != new['silent']:
            review.append(i)
            samples.update(b['preview'])
            samples.update((max(0, b['start']-1), min(new['frames']-1, b['stop'])))
    scope = ('picture_and_sound' if picture and sound else 'picture' if picture else
             'sound' if sound else 'review' if review else 'unchanged')
    return dict(scope=scope, picture=picture, sound=sound, review=review, preview=sorted(samples))


def plan_beats(source, previous=None, video_plan=None, output=None):
    sheet = _sheet(source)
    samples = sorted({j for b in sheet['beats'] for j in b['preview']})
    result = dict(sheet, schema=1, stage='storyboard', delivery_allowed=False,
                  guide='tuligo guide storyboard', preview=samples)
    if previous is not None:
        result['changes'] = _changes(_sheet(previous), sheet)
    if video_plan is not None:
        from .cinematography import timeline
        doc = read(video_plan)
        video = doc.get('video') if isinstance(doc, dict) else None
        if not isinstance(video, dict):
            raise ValueError('Supply a production plan with video keyframes')
        keys = video.get('keyframes')
        if not isinstance(keys, list) or not keys or not all(isinstance(k, dict) for k in keys):
            raise ValueError('Supply video.keyframes as a list of keyframe objects')
        if video.get('fps') != sheet['fps'] or keys[-1].get('frame') != sheet['frames']-1:
            result['blockers'].append(dict(issue='video_timing', expected_fps=sheet['fps'],
                                           expected_last_frame=sheet['frames']-1))
        else:
            cuts = [b['frame'] for a, b in zip(keys, keys[1:]) if a.get('curve') == 'cut']
            samples = sorted(set(samples).union(cuts, (c-1 for c in cuts)))
            poses = timeline(video, sample_frames=samples)
            result.update(preview=samples, cuts=cuts,
                          studies=[dict(frame=j, pose=p) for j, p in zip(samples, poses, strict=True)])
    result['review_required'] = bool(result['blockers'])
    if output:
        save(Path(output), result)
    return result
