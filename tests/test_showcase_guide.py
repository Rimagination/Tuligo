"""The creative showcase recipe is runnable without changing the model or delivery."""
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from tuligo import api
from tuligo.engine import arch_mesh as mesh


class ShowcaseGuideTests(TestCase):
    def test_showcase_recipe_is_an_unapproved_render(self):
        guide = api.guide('render')['text'].split('## 创意模型的摄影光影预览', 1)[1].split('\n## ', 1)[0]
        art = json.loads(re.search(r'```json\s*(.*?)\s*```', guide, re.S).group(1))
        self.assertIn('tuligo preview model.glb', guide)
        self.assertIn('tuligo trace model.glb', guide)
        brief = api.intent('原创玩具', production=True, branch='text', use='display',
                           view='normal', level='L2', style='realistic', priority='balanced',
                           product=['model'])
        self.assertEqual(brief['production']['products'], ['model'])
        self.assertIsNone(brief['production']['quality'])
        with TemporaryDirectory() as folder:
            root = Path(folder)
            model = root/'model.glb'
            mesh.reset()
            self.addCleanup(mesh.reset)
            mesh.group('toy')
            mesh.box(mesh.iron, 0, 0, .05, .1, .1, .1)
            mesh.export(model)
            original = model.read_bytes()
            result = api.trace(model, root/'showcase', preset='daylight', art=art,
                               ratio=.75, width=960, spp=64, azimuth=-47,
                               elevation=27, prepare=True)
            self.assertEqual(model.read_bytes(), original)
            self.assertEqual(json.loads((root/'showcase/art.json').read_text())['direct'], art['direct'])
            self.assertEqual(json.loads((root/'showcase/shot.json').read_text())['height_ratio'], .75)
            self.assertTrue(result['visual_review_required'])
            self.assertFalse(result['delivery_allowed'])
