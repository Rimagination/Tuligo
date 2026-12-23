"""Single-view character studies do not grant release or relax precision fits."""
import json
import shutil
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest import TestCase, skipUnless

from PIL import Image, ImageDraw

from tuligo import api, cli
from tuligo.engine.camera import read, save
from tuligo.engine.organic_fit import Evaluator, View, _character_improves, optimize


class CharacterStudyTests(TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        image = Image.new('RGB', (200,200), 'white')
        ImageDraw.Draw(image).ellipse((70,70,130,130), fill='black')
        image.save(self.root/'photo.png')
        shot = dict(eye_m=[0,-4,0], target_m=[0,0,0], lens_mm=36)
        api.reference(self.root/'photo.png', self.root/'ref', shot=shot, origin='concept')
        self.view = dict(reference='ref', min_iou=.90)
        self.recipe = dict(metres_per_unit=1, parts=[
            dict(name='body', kind='oval', material='Marble', origin=[0.,0.,0.],
                 params=dict(radii=[.45,.6,.6], steps=4, segments=32))])
        self.knob = dict(part='body', path=['params','radii',0], min=.3, max=.8, step=.15)

    def study(self, knobs, rounds=16):
        ev = Evaluator([View(self.root, self.view)], self.recipe)
        return optimize(self.recipe, knobs, rounds, ev, character=True)

    def test_stop_when_satisfied_or_stalled(self):
        self.view['min_iou'] = .6
        result = self.study([self.knob])
        self.assertEqual(result['trials'], [])
        self.assertEqual(result['character']['stop'], 'checks_met')
        self.view['min_iou'] = .99
        result = self.study([dict(self.knob, step=1e-8)])
        self.assertEqual(result['character']['stop'], 'no_progress')
        self.assertEqual(len(result['trials']), 2)
        self.assertEqual(result['selected'][0]['failures'], ['silhouette'])

    def test_keep_constraints_inside_a_region(self):
        rule = dict(id='feet', box_xyxy=[0,0,100,100], min_iou=.85, max_mismatch_px=300)
        view = SimpleNamespace(minimum=.7, regions=[rule], size=(200,200))
        row = dict(id='feet', failed=['min_iou'], iou=.8, missing_px=250, excess_px=0)
        current = dict(iou=.91, failures=['region/feet'], regions=[row], landmarks=[])
        improved = dict(row, iou=.82)
        self.assertTrue(_character_improves(view, dict(current, regions=[improved]), current))
        traded = dict(row, iou=.88, missing_px=310, failed=['max_mismatch_px'])
        self.assertFalse(_character_improves(view, dict(current, regions=[traded]), current))
        # Perfect global overlap cannot excuse an eye outside its landmark tolerance.
        moved = dict(current, iou=1., regions=[improved], landmarks=[dict(tol_px=2, error_px=3)])
        self.assertFalse(_character_improves(view, moved, current))

    def test_round_and_trial_caps(self):
        self.view['min_iou'] = 1
        small = dict(self.knob, step=.03)
        result = self.study([small])
        self.assertEqual(result['character']['stop'], 'round_limit')
        self.assertEqual(result['character']['sweeps'], 2)
        knobs = [dict(small, path=['params','radii',k]) for k in range(3)]
        knobs += [dict(small, path=['origin',k], min=-.1, max=.1) for k in range(3)]
        result = self.study(knobs)
        self.assertEqual(len(result['trials']), 12)
        self.assertEqual(result['character']['stop'], 'trial_limit')
        self.assertIn('silhouette', result['selected'][0]['failures'])

    def test_visibility_beats_extra_overlap_without_losing_required_checks(self):
        view = SimpleNamespace(minimum=.85, regions=[])
        hidden = dict(iou=.98, failures=['visibility/0/eye'], landmarks=[], regions=[])
        shown = dict(hidden, iou=.89, failures=[])
        self.assertTrue(_character_improves(view, shown, hidden))
        self.assertFalse(_character_improves(view, hidden, shown))
        self.assertFalse(_character_improves(view, dict(shown, iou=.99), shown))
        self.assertFalse(_character_improves(view, dict(shown, iou=.8), hidden))
        self.assertFalse(_character_improves(view, dict(shown, failures=['mask/30,50']), hidden))

    def test_multiview_is_not_silently_reduced(self):
        save(self.root/'plan.json', dict(views=[self.view,self.view], recipe='shape.json'))
        with self.assertRaisesRegex(ValueError, 'one reference'):
            api.organic(self.root/'plan.json', self.root/'out', character=True)
        self.assertFalse((self.root/'out').exists())

    @skipUnless(shutil.which('cargo'), 'Rust preview needs cargo')
    def test_cli_rechecks_glb_and_exposes_unresolved_items(self):
        save(self.root/'shape.json', self.recipe)
        for name,minimum,expected in [('met',.90,'checks_met'), ('unmet',1,'baseline_only')]:
            plan = self.root/(name+'.json')
            out = self.root/name
            save(plan, dict(recipe='shape.json', views=[dict(self.view,min_iou=minimum)],
                            adjust=[self.knob]))
            with redirect_stdout(StringIO()) as buf:
                status = cli.main(['organic', str(plan), str(out), '--character',
                                   '--rounds', '16' if name=='met' else '0', '--json'])
            doc = json.loads(buf.getvalue())
            self.assertIn('result',doc,doc)
            r = doc['result']
            self.assertEqual(r['character']['stop'], expected)
            self.assertEqual(status, 2 if r['review_required'] else 0)
            if name == 'unmet':
                self.assertEqual(status, 2)
            self.assertEqual(r['failures'], [] if name=='met' else ['view-1/silhouette'])
            self.assertFalse(r['delivery_allowed'])
            self.assertTrue(r['visual_review_required'])
            self.assertEqual(read(out/'history.json')['character']['stop'], expected)
            with Image.open(r['boards'][0]) as board:
                self.assertGreater(board.width, 3*board.height)
        self.assertEqual(read(self.root/'shape.json'), self.recipe)
