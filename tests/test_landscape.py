"""Use synthetic redline fixtures. No network, survey data, display or GPU."""
from importlib.util import find_spec
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from xml.etree import ElementTree

from PIL import Image, ImageDraw

from tuligo import api, cli


@unittest.skipUnless(find_spec("cv2") and find_spec("shapely"), "requires tuligo[landscape]")
class LandscapeTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "redline.png"
        self.img = Image.new("RGB", (420, 540), (58, 94, 45))
        self.pen = ImageDraw.Draw(self.img)
        self.pen.rectangle((40, 38, 371, 233), outline="red", width=4)
        self.pen.rectangle((40, 286, 371, 500), outline="red", width=4)
        self.img.save(self.path)

    def test_panel_clip_and_replay(self):
        out = self.root/"first"
        args = ["landscape", str(self.path), str(out), "--crop", "10", "20", "390", "240",
                "--width", "448", "--height", "300", "--seed", "7"]
        report = cli.dispatch(args)
        self.assertEqual(report["mode"], "automatic")
        self.assertEqual(report["boundary_pixels"], 324*188)
        self.assertTrue(report["connected_paving"])
        self.assertGreater(report["clipped_paving_px2"], 0)
        self.assertEqual(report["outside_paving_px2"], 0)
        self.assertGreater(report["trees"], 0)
        self.assertGreater(report["lawn_area_px2"], 0)
        with Image.open(out/"plan.png") as img:
            self.assertEqual(img.size, (448, 300))
        svg = ElementTree.parse(out/"layout.svg").getroot()
        self.assertEqual(svg.get("viewBox"), "10 20 390 240")
        self.assertEqual(len(svg.findall(".//{*}circle")), report["trees"])
        second = self.root/"replay"
        api.landscape(self.path, second, plan=out/"plan.json", width=448, height=300)
        for name in ("plan.png", "layout.svg"):
            self.assertEqual((out/name).read_bytes(), (second/name).read_bytes())
        with self.assertRaises(FileExistsError):
            cli.dispatch(args)

    def test_open_or_ambiguous_redlines(self):
        out = self.root/"bad"
        with self.assertRaisesRegex(ValueError, "Found 2"):
            api.landscape(self.path, out)
        self.pen.rectangle((85, 28, 98, 46), fill="black")
        self.img.save(self.path)
        with self.assertRaisesRegex(ValueError, "Found 0"):
            api.landscape(self.path, out, crop=[0, 0, 420, 265])
        self.assertFalse(out.exists())

    def test_model_readback_and_route(self):
        import numpy as np
        from tuligo.engine.glb import read_glb
        from tuligo.engine.quality import check_geometry
        out = self.root/"study"
        recipe = self.root/"study.json"
        doc = dict(crop=[0,0,420,265], clear_width_px=6, checkpoints={"a":[104,128],"b":[258,124]},
                   clearings=[[200,130,430,370,0]], trees=[[70,80,12],[318,90,12]],
                   paths=[dict(points=[[104,128],[185,75],[258,124],[185,179]], closed=True, width=9)])
        recipe.write_text(json.dumps(doc), encoding="utf8")
        result = api.landscape(self.path,out,plan=recipe,width=448,height=300,concept_scale=.35)
        self.assertTrue(result["circulation"]["connected"])
        self.assertFalse(result["model"]["surveyed"])
        check = result["model"]["readback"]
        self.assertEqual(check["trunks_checked"],result["trees"])
        self.assertLess(check["max_trunk_error_m"],.001)
        groups = {}
        def collect(buf,i,pi,part,m,faces,tri):
            name = buf.doc['nodes'][i]['name']
            if name.startswith("Tree_"):
                material = buf.doc["materials"][part["material"]]["name"]
                groups.setdefault(name,{})[material] = tri
        nodes,_ = read_glb(out/"study.glb",primitive=collect)
        self.assertIn("Walk",nodes)
        self.assertIn("Lawn",nodes)
        self.assertEqual(len(groups),2)
        for parts in groups.values():
            branches = parts["Trunk"].reshape(-1,3)
            foot = branches[branches[:,2]==0]
            self.assertGreater(np.ptp(branches[:,0]),np.ptp(foot[:,0])*5)
            shades = [v for k,v in parts.items() if k.startswith("Foliage_")]
            self.assertEqual(len(shades),3)
            # Hundreds of separate small, folded sprays, rather than a single shell.
            self.assertTrue(all(t[:,:,2].min() > 0 for t in shades))
            self.assertGreater(sum(len(t) for t in shades),1000)
        self.assertEqual(check_geometry(out/"study.glb",-1,1e-5)["status"],"pass")
        doc["clear_width_px"] = 20
        recipe.write_text(json.dumps(doc), encoding="utf8")
        with self.assertRaisesRegex(ValueError,"clear route"):
            api.landscape(self.path,self.root/"blocked",plan=recipe)

    def test_bank_and_active_visitors_are_meshes(self):
        from tuligo.engine.glb import read_glb
        out = self.root/"river"
        recipe = self.root/"river.json"
        doc = dict(crop=[0,0,420,265], unit=1, concept_scale=.35,
                   clearings=[[200,130,430,370,0]], benches=[[185,179,0,10]],
                   paths=[dict(points=[[104,128],[185,75],[258,124],[185,179]], closed=True, width=14)],
                   # The sight line drops below bank elevation near y=241.
                   context=dict(water=[[145,236],[225,236],[225,263],[145,263]]),
                   bank_shrubs=True, water_views=[[0,185,259]],
                   visitors=dict(walk=[[104,128,90]], jog=[[185,75,0]], sit=[[0,-1,1]],
                                 stretch=[[202,131,45]], talk=[[153,120,120]]))
        recipe.write_text(json.dumps(doc),encoding="utf8")
        model = api.landscape(self.path,out,plan=recipe,width=448,height=300)["model"]
        self.assertTrue(model["readback"]["water_views"][0]["sees_water"])
        nodes,_ = read_glb(out/"study.glb")
        shrubs = [t for name,(t,_) in nodes.items() if name.startswith("Shrub_")]
        people = {name.split("_")[-1]:t for name,(t,_) in nodes.items() if name.startswith("Visitor_")}
        self.assertEqual(set(people),set(doc["visitors"]))
        self.assertEqual(model["visitors"],5)
        self.assertGreater(len(shrubs),0)
        self.assertEqual(len(shrubs),model["shrubs"])
        for t in people.values():
            self.assertAlmostEqual(t[:,:,2].min(),0.)
        self.assertLess(people["sit"][:,:,2].max(),people["walk"][:,:,2].max())
        self.assertTrue(all(t[:,:,2].min()<=0 and t[:,:,2].max()>.3 for t in shrubs))
        doc["visitors"]["walk"] = [[185,249,0]]
        recipe.write_text(json.dumps(doc),encoding="utf8")
        with self.assertRaisesRegex(ValueError,"shoe off"):
            api.landscape(self.path,self.root/"bad-visitor",plan=recipe,width=448,height=300)

    def test_guided_validation(self):
        out = self.root/"bad"
        recipe = self.root/"plan.json"
        loop = dict(points=[[104,128],[185,75],[258,124],[185,179]], closed=True, width=7)
        for extra, error in [
            (dict(plazas=[[320,180,12,8,0]]), "disconnected"),
            (dict(trees=[[104,128,5]]), "Tree center"),
            (dict(trees=[[2,2,5]]), "Tree center"),
        ]:
            recipe.write_text(json.dumps(dict(crop=[0,0,420,265],paths=[loop],**extra)), encoding="utf8")
            with self.assertRaisesRegex(ValueError,error):
                api.landscape(self.path,out,plan=recipe)
        self.assertFalse(out.exists())
