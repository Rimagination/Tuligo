"""Native CPU end-to-end studies use the existing offline runtime. No GPU required."""
import json
import shutil
import tempfile
import unittest
from pathlib import Path

from tuligo import api, batch
from tuligo.engine import arch_mesh as mesh
from tuligo.engine.glb import read_glb
from tuligo.engine.studio import digest, read


class DesignTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.path = self.root/'source.glb'
        self.plan = self.root/'study.json'
        self.out = self.root/'run'
        mesh.reset()
        self.addCleanup(mesh.reset)
        for name, x, h in [('wall', 0, 1), ('datum', 3, 2), ('sign', 6, 1)]:
            mesh.group(name)
            mesh.box(mesh.iron, x, 2, h/2, 1, .4, h)
        mesh.export(self.path)
        self.edit = dict(nodes=['wall'], axis='z', edge='max', extend_m=1, align_to='datum')
        self.data = dict(scene=self.path.name, locked=['datum'],
                         variants=[dict(id='up', edits=[self.edit])],
                         views={'front': dict(shot=dict(eye_m=[0, 0, 1.5], target_m=[0, 4, 1.5]))},
                         sights={'center': dict(view='front', target_m=[0, 4, 1.5])})

    def run_plan(self):
        self.plan.write_text(json.dumps(self.data), encoding='utf8')
        return api.design(self.plan, self.out)

    @unittest.skipUnless(shutil.which('cargo'), 'requires Rust toolchain')
    def test_changed_sight_and_selective_rollback(self):
        source = digest(self.path)
        self.data['variants'][0]['edits'].append(dict(nodes=['sign'], move_m=[0,0,1]))
        self.data['variants'].extend([
            {'id':'restore', 'from':'up', 'edits':[dict(nodes=['wall'], restore='base')]},
            {'id':'all', 'from':'restore', 'edits':[dict(nodes=['sign'], restore='base')]},
            {'id':'shrink', 'from':'up', 'edits':[dict(nodes=['wall'], axis='z', edge='min',size_m=.75)]}])
        self.data['sights'].update(
            outside=dict(view='front', target_m=[10,4,1.5]),
            grid=dict(eye_m=[0,0,1.5], target_m=[0,4,1.5], cols=3, u_m=[6,0,0]),
            ignored=dict(eye_m=[0,0,1.5], target_m=[0,4,1.5], ignore=['wall']))
        receipt = self.run_plan()
        self.assertFalse(receipt['delivery_allowed'])
        self.assertTrue(Path(receipt['review']).exists())
        rows = read(Path(receipt['report']))['variants']
        base, up, restore, all_back, shrink = rows
        self.assertEqual([r['sights']['center']['visible'] for r in rows], [1,0,1,1,0])
        hit = up['sights']['center']['samples'][0]['blocker']
        self.assertEqual(hit['node'], 'wall')
        self.assertAlmostEqual(hit['distance_m'], 1.8, places=5)
        self.assertEqual(up['sights']['grid']['visible'], 2)
        self.assertEqual(up['sights']['ignored']['visible'], 1)
        self.assertEqual(base['sights']['outside']['out_of_frame'], 1)
        self.assertEqual(restore['changed'], ['wall'])
        self.assertEqual(list(restore['nodes']), ['sign'])
        self.assertEqual(all_back['sha256'], source)
        self.assertEqual(digest(self.path), source)
        parts, _ = read_glb(self.out/shrink['model'])
        self.assertAlmostEqual(parts['wall'][0][..., 2].min(), 1.25, places=6)
        self.assertAlmostEqual(parts['wall'][0][..., 2].max(), 2., places=6)
        with self.assertRaises(FileExistsError):
            self.run_plan()

    @unittest.skipUnless(shutil.which('cargo'), 'requires Rust toolchain')
    def test_conflict_before_export(self):
        self.edit['extend_m'] = .5
        with self.assertRaisesRegex(ValueError, 'conflicts.*datum'):
            self.run_plan()
        self.assertFalse(self.out.exists())

    def test_reject_invalid_inputs(self):
        for key, value in [('locked', ['wall']), ('sights', {'a':dict(view='missing',target_m=[0,1,1])}),
                           ('sights', {'a':dict(eye_m=[0,1,1],target_m=[0,1,2],rows=10000)}),
                           ('sha256','wrong'), ('variants',[dict(id='../bad',edits=[self.edit])])]:
            with self.subTest(key=key):
                original = self.data
                self.data = {**original, key:value}
                with self.assertRaises(ValueError):
                    self.run_plan()
                self.assertFalse(self.out.exists())
                self.data = original

    def test_lighting_is_per_camera(self):
        job = self.data['views']['front']
        cfg = dict(scene=self.path.name, views={'day':job,'night':dict(job,lighting='night')})
        _, _, request = batch.resolve_request(cfg,self.root,None,None,None)
        day, night = request['views'].values()
        self.assertEqual(day['shot'], night['shot'])
        self.assertNotIn('softboxes',batch._art(request, day))
        self.assertIn('softboxes',batch._art(request, night))

