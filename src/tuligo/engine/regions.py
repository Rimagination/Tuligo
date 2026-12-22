"""Image-space tests for local shape, including internal openings and profiles."""
import math

import numpy as np


def _crop(mask, region):
    x, y, right, bottom = region['box_xyxy']
    if (any(type(v) is not int for v in (x,y,right,bottom))
            or not (0 <= x < right <= mask.shape[1] and 0 <= y < bottom <= mask.shape[0])):
        raise ValueError('Region must be an in-frame half-open pixel rectangle')
    return mask[y:bottom, x:right]


def _line(mask, region):
    """First occupied pixel from the selected edge, in full-frame coordinates."""
    x, y, right, bottom = region['box_xyxy']
    edge = region['edge']
    data = _crop(mask, region)
    if edge in ('top', 'bottom'):
        data = data.T
    if edge in ('bottom','right'):
        values = (bottom if edge=='bottom' else right) - 1 - data[:, ::-1].argmax(1)
    else:
        values = (y if edge=='top' else x) + data.argmax(1)
    return np.where(data.any(1), values, -1)


def describe_regions(mask, regions):
    """Derive the baseline before considering a candidate or its camera projection."""
    if not isinstance(regions, list):
        raise ValueError('Expected a list of regions')
    result = {}
    for r in regions:
        key = r['id']
        if not isinstance(key, str) or not key.strip() or key in result:
            raise ValueError('Supply unique nonempty region ids')
        if set(r) - {'id','box_xyxy','edge','max_error_px','min_iou','max_mismatch_px'}:
            raise ValueError('Unknown region settings for '+key)
        target = _crop(mask, r)
        info = dict(box_xyxy=r['box_xyxy'], foreground_px=int(target.sum()),
                    fill_fraction=float(target.mean()))
        if 'min_iou' in r and (type(r['min_iou']) not in (int,float) or not 0 < r['min_iou'] <= 1):
            raise ValueError('Region min_iou must be in (0,1]')
        if 'max_mismatch_px' in r and (type(r['max_mismatch_px']) is not int
                                      or not 0 <= r['max_mismatch_px'] < target.size):
            raise ValueError('Invalid max_mismatch_px')
        if 'edge' in r or 'max_error_px' in r:
            if (r.get('edge') not in ('top','bottom','left','right')
                    or type(r.get('max_error_px')) not in (int,float)
                    or not math.isfinite(r['max_error_px']) or r['max_error_px'] < 0):
                raise ValueError('Specify edge and a nonnegative max_error_px')
            if not target.any() or target.all():
                raise ValueError('Include both foreground and background in profile '+key)
            info.update(edge=r['edge'], profile_px=_line(mask,r).tolist())
        elif 'min_iou' not in r and 'max_mismatch_px' not in r:
            raise ValueError('Specify a local IoU, pixel difference or edge tolerance')
        result[key] = info
    return result


def measure(fg, model, regions):
    union = int((fg | model).sum())
    iou = float((fg & model).sum()/union) if union else 1.
    rows = []
    for r in regions:
        a, b = _crop(fg,r), _crop(model,r)
        count = int((a | b).sum())
        score = float((a & b).sum()/count) if count else 1.
        missing, extra = int((a & ~b).sum()), int((b & ~a).sum())
        failures = []
        if score < r.get('min_iou',0):
            failures.append('min_iou')
        if missing+extra > r.get('max_mismatch_px',a.size):
            failures.append('max_mismatch_px')
        row = dict(id=r['id'], iou=score, missing_px=missing, excess_px=extra, failed=failures)
        if 'edge' in r:
            ref, pred = _line(fg,r), _line(model,r)
            active = (ref >= 0) | (pred >= 0)
            absent = (ref < 0) != (pred < 0)
            vertical = r['edge'] in ('top','bottom')
            span = a.shape[0 if vertical else 1]
            error = np.where(absent, span, np.abs(pred-ref))
            worst = int(np.where(active,error,-1).argmax())
            row.update(max_error_px=int(error.max()), mean_error_px=float(error[active].mean()),
                       unmatched_lines=int(absent.sum()), scan_at_px=r['box_xyxy'][0 if vertical else 1]+worst,
                       reference_px=int(ref[worst]), projected_px=int(pred[worst]))
            if absent.any() or row['max_error_px'] > r['max_error_px']:
                failures.append('max_error_px')
        rows.append(row)
    return iou, rows
