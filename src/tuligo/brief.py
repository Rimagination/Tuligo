"""Small agent receipts and bounded reads of existing local JSON reports."""
from collections import defaultdict
import json
from pathlib import Path
import re


def _sample(value):
    if isinstance(value, dict):
        keys = ("code", "id", "state", "kind", "message", "nodes", "rule", "hint")
        value = {k: value[k] for k in keys if k in value} or value
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False)
    return text if len(text) <= 240 else text[:239] + "…"


def summarize(data):
    if not isinstance(data, dict):
        return dict(items=len(data), first=_sample(data[0]) if data else None) if isinstance(data, list) else _sample(data)
    result = {}
    flags = ("ok error status stage target passed geometry_passed complete failed "
             "review_required visual_review_required threshold_failed delivered "
             "delivery_allowed approved_level reconstruction_verified scope "
             "objects triangles scene_objects scene_sha256 renders verified reused rendered missing failures "
             "mode views pbr_slots mesh_files reusable to_render stale plan "
             "report folder image preview stop").split()
    for key in flags:
        if key in data and not isinstance(data[key], (list, dict)):
            value = data[key]
            result[key] = _sample(value) if isinstance(value, str) else value
    for key in ("quality", "summary", "inventory"):
        child = data.get(key)
        if isinstance(child, dict):
            if key == "inventory":
                result[key] = {k: child[k] for k in ("objects", "triangles", "size_xyz_m") if k in child}
            if "passed" in child:
                result[key + "_passed"] = child["passed"]
            if "counts" in child:
                result[key + "_counts"] = _sample(child["counts"])
    if "counts" in data:
        result["counts"] = _sample(data["counts"])
    for key in ("blockers", "geometry_blockers", "detail_blockers", "issues", "findings",
                "measurement_issues", "warnings", "errors", "diagnostics", "missing",
                "views", "frames", "rules", "requirements", "features"):
        items = data.get(key)
        if isinstance(items, (dict, list)):
            result[key + "_count"] = len(items)
            if items and key in ("blockers", "issues", "warnings", "errors", "diagnostics"):
                result[key + "_first"] = _sample(next(iter(items.values())) if isinstance(items, dict) else items[0])
    if "first_failure" in data:
        result["first_failure"] = _sample(data["first_failure"])
    return result or {"keys": list(data)[:20]}


def receipt(response, path):
    output = {k: response[k] for k in ("schema", "command", "version", "ok", "seconds")}
    output.update(full_report=str(path), abbreviated=True)
    if "result" in response:
        output["result"] = summarize(response["result"])
    for key in ("error", "issue"):
        if key in response:
            output[key] = _sample(response[key])
    if response.get("diagnostics"):
        output.update(diagnostics_count=len(response["diagnostics"]),
                      first_diagnostic=_sample(response["diagnostics"][0]))
    return output


def _bucket(row, by):
    """Group related evidence for navigation only; never coalesce decisions."""
    if isinstance(row, dict):
        kind = row.get("code") or row.get("state") or row.get("kind") or "other"
        nodes = row.get("nodes") or [row.get("node") or row.get("mesh") or ""]
        if isinstance(nodes, str):
            nodes = [nodes]
    elif isinstance(row, str):
        reason, sep, node = row.partition(" for ")
        if sep and (reason == "Measure individual geometry" or reason.endswith(" provenance")):
            kind, nodes = reason, [node]
        elif re.fullmatch(r"(?:Review )?scan-\d+", row):
            kind, nodes = "Review scan", []
        elif row.startswith("Review feature"):
            kind, nodes = "Review feature", []
        else:
            kind, nodes = row, []
    else:
        kind, nodes = "other", []
    family = " + ".join(sorted(re.sub(r"[_\-.]\d+$", "", str(n)) for n in nodes if n))
    return str(kind) + (" / " + family if by == "family" and family else "")


def _grouped(items, by, group, offset, limit):
    if by not in ("kind", "family") or not isinstance(items, list):
        raise ValueError("Group a list section by kind or family")
    groups = defaultdict(list)
    for index, row in enumerate(items):
        groups[_bucket(row, by)].append(index)
    ordered = sorted(groups, key=lambda k: (-len(groups[k]), k))
    data = dict(group_by=by, group_count=len(groups), total=len(items), offset=offset)
    if group is None:
        data["groups"] = [dict(key=k, count=len(groups[k]), first_index=groups[k][0])
                          for k in ordered[offset:offset+limit]]
    else:
        if group not in groups:
            raise ValueError("Unknown group. List groups without --group first")
        ids = groups[group]
        data.update(group=group, matched=len(ids),
                    sample=[dict(index=i, item=_sample(items[i])) for i in ids[offset:offset+limit]])
    return data


def read(path, *, section=None, offset=0, limit=3, group_by=None, group=None):
    """Read only. Keep the reported decision separate from the success of the read."""
    if not 1 <= limit <= 20 or offset < 0:
        raise ValueError("Use limit 1..20 and offset >= 0")
    if (group and not group_by) or (group_by and not section):
        raise ValueError("Use --section blockers or issues and --group-by kind or family")
    file = Path(path)
    item = json.loads(file.read_bytes())
    result = dict(source=str(file), abbreviated=True)
    if isinstance(item, dict) and "command" in item and "ok" in item:
        result["source_ok"] = item["ok"]
        if "error" in item:
            result["source_error"] = _sample(item["error"])
        item = item.get("result", item)
    result["decision"] = summarize(item)
    if section:
        for key in section.split("."):
            item = item[int(key)] if isinstance(item, list) else item[key]
        if group_by:
            result.update(_grouped(item, group_by, group, offset, limit))
            return result
        if isinstance(item, (list, dict)):
            result.update(total=len(item), offset=offset)
            if isinstance(item, dict):
                result["sample"] = {k: _sample(item[k]) for k in list(item)[offset:offset+limit]}
            else:
                result["sample"] = [_sample(v) for v in item[offset:offset+limit]]
        else:
            result["sample"] = _sample(item)
    return result
