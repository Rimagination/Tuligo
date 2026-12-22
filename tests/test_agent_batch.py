"""Agent CLI tests. Only the native tracer is replaced in the recovery test."""
import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from tuligo import api, batch, brief, cli
from tuligo.engine import arch_mesh, delivery, proof
from tuligo.engine.studio import digest, read


class AgentTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.scene = self.root / "scene.glb"
        self.plan = self.root / "plan.json"
        self.out = self.root / "out"
        arch_mesh.reset()
        self.addCleanup(arch_mesh.reset)
        arch_mesh.group("wall")
        arch_mesh.box(arch_mesh.iron, 0, 0, 1, 1, .5, 2)
        arch_mesh.export(self.scene)
        self.shot = dict(eye_m=[3, 4, 2], target_m=[0, 0, 0], height_ratio=.5)
        self.data = dict(scene="scene.glb", sha256=digest(self.scene), sun=[306, 29],
                         views={s: dict(shot=self.shot) for s in ("front", "back", "detail")})
        self.plan.write_text(json.dumps(self.data))

    def invoke(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cli.main([*map(str, args), "--json"])
        return code, json.loads(out.getvalue())

    def test_preflight_no_writes_and_bad_inputs(self):
        rc, response = self.invoke("batch", self.plan, "--only", "back", "--check")
        self.assertEqual((rc, response["result"]["views"]), (0, 1))
        self.assertFalse(self.out.exists())
        for arg in (dict(width=0), dict(spp=-1), dict(only=["bad"]), dict(only=["front"]*2)):
            with self.assertRaises(ValueError):
                api.batch(self.plan, self.out, **arg)
        (self.root/"env.json").write_text('{"meshes":[{"file":"../other.bin"}]}')
        for change in [dict(sha256="bad"), dict(context="env.json"), dict(sun=[1,100]),
                       dict(views={"../x": dict(shot=self.shot)}), dict(widh=500)]:
            self.plan.write_text(json.dumps({**self.data, **change}))
            with self.assertRaises(ValueError):
                api.batch(self.plan, self.out)
        self.assertFalse(self.out.exists())

    def test_writer_rejects_duplicate_and_releases_after_interruption(self):
        with self.assertRaises(KeyboardInterrupt):
            with batch._writer(self.root):
                with self.assertRaisesRegex(RuntimeError, "Cannot lock"):
                    with batch._writer(self.root):
                        self.fail("duplicate writer")
                raise KeyboardInterrupt
        with batch._writer(self.root):
            pass

    def test_recovery_and_tamper(self):
        def native(args, runtime):
            p = args.project
            (p / "rounds").mkdir()
            (p / "cache").mkdir()
            if p.parent.name == "view-back" and p.name == "take-000001":
                (p/"cache/failed-frame1-log.log").write_text("memory allocation failed")
                raise subprocess.CalledProcessError(1, "test tracer")
            inputs = delivery.snapshot([p/f for f in ("Plant.glb", "shot.json", "art.json")])
            with tempfile.TemporaryDirectory(dir=p) as tmp:
                t = Path(tmp)
                delivery.write(t/"frame1.json",dict(width=args.width, height=args.width//2, spp=args.spp))
                delivery.write(t/"frame-summary.json",dict(lock={"Plant.glb": digest(self.scene)},
                                                         history=[dict(render_s=1)]))
                for ext in (".png","-view.jpg"):
                    (t/("frame1"+ext)).write_bytes(b"test-output")
                delivery.publish(p,t,"frame",dict(kind="render",inputs=inputs))

        with patch.object(proof, "execute", side_effect=native) as execute:
            rc, response = self.invoke("batch", self.plan, self.out)
            self.assertEqual(rc, 2)
            self.assertIn("memory allocation failed", response["result"]["first_failure"][1])
            self.assertIs(execute.call_args_list[0].kwargs["runtime"], execute.call_args_list[1].kwargs["runtime"])
            self.assertEqual(execute.call_count, 2)
            status = api.batch(self.plan, self.out, status=True)
            self.assertEqual((status["verified"], status["failures"], status["missing"]), (1, 1, 1))
            result = api.batch(self.plan, self.out, resume=True)
            self.assertEqual((result["verified"], result["reused"], result["rendered"]), (3,1,2))
            self.assertFalse(result["delivery_allowed"])
            self.assertTrue(result["visual_review_required"])
            self.assertEqual(api.batch(self.plan, self.out, resume=True)["rendered"], 0)
            with self.assertRaises(ValueError):
                api.batch(self.plan, self.out, width=640, resume=True)
            # Equal views can be renamed, but a different lens must not be inherited.
            self.data["views"]["front"]["shot"] = {**self.shot, "lens_mm": 60}
            self.data["views"]["renamed"] = self.data["views"].pop("back")
            changed = self.root / "changed.json"
            changed.write_text(json.dumps(self.data))
            delta = api.batch(changed, check=True, previous=self.out)
            self.assertEqual((delta["reusable"], delta["next_views"]), (2, ["front"]))
            out2 = self.root / "second"
            new = api.batch(changed, out2, previous=self.out)
            self.assertEqual((new["rendered"], new["reused"]), (1, 2))
            self.assertTrue(read(Path(new["report"]))["frames"]["renamed"]["inherited"])
            self.assertEqual(api.batch(changed, out2, status=True)["verified"], 3)
            self.data["sun"][0] += 1
            changed.write_text(json.dumps(self.data))
            self.assertEqual(api.batch(changed, check=True, previous=self.out)["reusable"], 0)
            Path(read(Path(result["report"]))["frames"]["front"]["image"]).write_bytes(b"changed")
            self.assertEqual(api.batch(self.plan, self.out, resume=True)["failures"], 1)
            self.assertEqual(execute.call_count, 5)

    def test_compose_and_named_focus(self):
        old = digest(self.scene)
        rc, response = self.invoke("compose", self.scene, self.out, "--focus", "target=wall")
        self.assertEqual(rc, 0)
        result = response["result"]
        self.assertFalse(result["delivery_allowed"])
        self.assertEqual(result["view_names"], ["overview", "reverse", "target"])
        self.assertEqual(api.batch(result["plan"], check=True)["scene_sha256"], old)
        self.assertEqual(digest(self.scene), old)
        with self.assertRaises(FileExistsError):
            api.compose(self.scene, self.out)
        with self.assertRaisesRegex(ValueError, "No node"):
            api.compose(self.scene, self.root/"unknown", focus=["x=Nonexistent"])

    def test_grouping_only_indexes_the_source(self):
        path = self.root/"status.json"
        items = ["Measure individual geometry for Bar_001", "Review scan-7",
                 "Measure individual geometry for Bar_021", "Resolve conflict provenance for Door_001"]
        delivery.write(path, dict(blockers=items, delivery_allowed=False, review_required=True))
        before = digest(path)
        obj = brief.read(path, section="blockers", group_by="family")
        self.assertEqual(sum(g["count"] for g in obj["groups"]), len(items))
        selected = brief.read(path, section="blockers", group_by="family",
                              group=obj["groups"][0]["key"], offset=1)
        self.assertEqual(selected["sample"], [dict(index=2, item=items[2])])
        self.assertFalse(selected["decision"]["delivery_allowed"])
        self.assertEqual(digest(path), before)

    def test_short_output_and_paging_preserve_failures(self):
        path = self.root/"full.json"
        payload = dict(review_required=True, delivery_allowed=False, blockers=list(range(5000)))
        with patch.dict(cli.JOBS, {"scan": lambda **kw: payload}):
            rc, short = self.invoke("--brief", path, "scan", "a.glb")
        self.assertEqual(rc, 2)
        self.assertFalse(short["ok"])
        self.assertFalse(short["result"]["delivery_allowed"])
        self.assertEqual(short["result"]["blockers_count"], 5000)
        self.assertEqual(read(path)["result"], payload)
        self.assertLess(len(json.dumps(short)), 1000)
        with patch.object(cli,"dispatch") as dispatch:
            self.assertEqual(self.invoke("--brief", path, "scan", "a.glb")[0], 1)
            dispatch.assert_not_called()
        rc, page = self.invoke("brief", path, "--section", "blockers", "--offset", "19", "--limit","2")
        self.assertEqual(rc, 0)
        self.assertEqual(page["result"]["sample"], ["19","20"])
        self.assertFalse(page["result"]["source_ok"])
        with self.assertRaises(ValueError):
            brief.read(path, section="blockers", limit=5000)
