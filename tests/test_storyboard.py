from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from tuligo import api, cli
from tuligo.engine.camera import save, read
from tuligo.engine.cinematography import timeline


class StoryboardTests(TestCase):
    def setUp(self):
        self.beats = dict(fps=24, beats=[dict(end_s=1.25, visual='折起', hit_s=.5),
                                       dict(end_frame=48, visual='停住', read_s=.75)])

    def test_single_silent_take_and_readability(self):
        doc = dict(fps=25, silent=True, beats=[dict(end_s=1.5, visual='墨线游动')])
        self.assertEqual(api.direct(timeline=doc)['preview'], [0, 19, 37])
        doc['beats'][0]['sound'] = '风'
        with self.assertRaises(ValueError):
            api.direct(timeline=doc)
        with TemporaryDirectory() as tmp:
            path, out = Path(tmp)/'beat.json', Path(tmp)/'check.json'
            self.beats['beats'][1]['hit_s'] = 1.5
            save(path, self.beats)
            stream = StringIO()
            with redirect_stdout(stream):
                self.assertEqual(cli.main(['direct', '--timeline', str(path), '--output', str(out),
                                           '--json']), 2)
            r = read(out)
            self.assertEqual(json.loads(stream.getvalue())['result'], r)
            self.assertEqual(r['blockers'][0]['missing_frames'], 6)
            self.assertFalse(r['delivery_allowed'])
            with self.assertRaises(FileExistsError):
                api.direct(timeline=self.beats, output=out)

    def test_changes_do_not_authorize_reuse(self):
        for change, scope in [({'sound': '轻响'}, 'sound'), ({'camera': '后退'}, 'picture'),
                              ({'end_frame': 50}, 'retime'), ({'check': '接触'}, 'review')]:
            new = dict(self.beats, beats=[self.beats['beats'][0], dict(self.beats['beats'][1], **change)])
            result = api.direct(timeline=new, previous=self.beats)
            self.assertEqual(result['changes']['scope'], scope)
            self.assertIn(29, result['changes']['preview'])
            self.assertFalse(result['delivery_allowed'])

    def test_sparse_studies_match_production_and_include_cuts(self):
        cfg = dict(fps=24, keyframes=[dict(frame=0, azimuth=10, curve='smooth'),
                                      dict(frame=19, azimuth=50, curve='cut'),
                                      dict(frame=25, azimuth=0), dict(frame=47, azimuth=-60)])
        r = api.direct(timeline=self.beats, video_plan=dict(video=cfg))
        self.assertTrue({11,12,13,24,25,29,30,47}.issubset(r['preview']))
        full = timeline(cfg)
        self.assertLess(len(r['studies']), len(full))
        self.assertEqual([s['pose'] for s in r['studies']], [full[j] for j in r['preview']])
        self.assertEqual(timeline(cfg, sample_frames=[12]), [full[12]])
        cfg['fps'] = 25
        r = api.direct(timeline=self.beats, video_plan=dict(video=cfg))
        self.assertTrue(r['review_required'])
        self.assertNotIn('studies', r)

    def test_invalid_drafts(self):
        for patch in [dict(end_s=0), dict(hit_s=1.25), dict(read_s=-1), dict(hit_s=float('nan')),
                      dict(end_s=.001), dict(end_frame=3), dict(visual=''), dict(typo=2)]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                api.direct(timeline=dict(fps=24, beats=[dict(self.beats['beats'][0], **patch)]))
        with self.assertRaises(ValueError):
            api.direct(previous=self.beats)
        with self.assertRaises(ValueError):
            api.direct(timeline=self.beats, intent='intent.json')
