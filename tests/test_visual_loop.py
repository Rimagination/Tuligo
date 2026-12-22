import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from tuligo.engine.blind_review import JUDGES, text_verdict, review
from tuligo.engine.visual_loop import evaluate, next_state, select, acceptable, agreed_priorities, should_stop
from tuligo.engine.appearance import CATEGORIES, camera, light_setup


def replies(verdict='render'):
    return [dict(requested=m,status='ok',sha256=key,
                 result=dict(verdict=verdict,priority=['plant','other'],advice='move camera'))
            for key in ('a','b') for m in JUDGES]


class Panel(unittest.TestCase):
    def test_unknown_never_counts_as_uncertain(self):
        for s in ['unavailable','{}','null','[]','{"verdict":"uncertain"}']:
            with self.assertRaises(ValueError):
                text_verdict(s)
        ok=dict(verdict='photo',seen='one camera',evidence='edges',priority=['light'])
        self.assertEqual(text_verdict(json.dumps(ok)),ok)
        with self.assertRaises(ValueError):
            text_verdict(json.dumps(dict(ok,priority=['move_camera'])))

    def test_same_image_pair_and_distinct_views(self):
        for field,value in [('sha256','wrong'),('requested',JUDGES[0]),('status','unavailable')]:
            batch=replies()
            batch[1][field]=value
            with self.assertRaises(ValueError):
                evaluate(batch)
        with self.assertRaises(ValueError):
            evaluate(replies()[:2]*2)
        with self.assertRaises(ValueError):
            evaluate(replies()[:3])

    def test_photo_not_counted_as_uncertain(self):
        b=replies('uncertain')
        self.assertTrue(evaluate(b)['strict_uncertain'])
        b[1]['result']['verdict']='photo'
        self.assertFalse(evaluate(b)['strict_uncertain'])
        self.assertTrue(evaluate(b)['no_render_votes'])
        b[0]['result']['verdict']='render'
        self.assertFalse(evaluate(b)['no_render_votes'])

    def test_only_actionable_levels_change(self):
        state=dict.fromkeys(CATEGORIES,0)
        self.assertEqual(next_state(state,evaluate(replies())),dict(state,plant=1))
        state['plant']=4
        self.assertEqual(next_state(state,evaluate(replies())),state)

    def test_safe_selection(self):
        good=dict(evaluate(replies('uncertain')),label='r1',quality_pass=True)
        latest=dict(evaluate(replies('render')),label='r2',quality_pass=True)
        self.assertEqual(select([good,latest],benchmark=True),'r1')
        self.assertEqual(select([latest,good]),'r2')
        self.assertEqual(select([dict(good,quality_pass=False),latest]),'r2')
        self.assertFalse(acceptable({'images':{'F':{'quality':{'frame':{'clipped':.06}}}}}))

    def test_source_label_never_drives_delivery(self):
        for verdict in ('photo','render','uncertain'):
            panel=replies(verdict)
            row=dict(evaluate(panel),label='r1',quality_pass=True,agreed=agreed_priorities(panel))
            self.assertTrue(should_stop(row))
            self.assertEqual(select([row]),'r1')
            self.assertFalse(should_stop(dict(row,label='baseline',quality_pass=None)))

    def test_no_consensus_across_different_views(self):
        panel=replies()
        for r,k in zip(panel,('plant','light','light','plant')):
            r['result']['priority']=[k,'other']
        self.assertEqual(agreed_priorities(panel),[])
        self.assertTrue(should_stop(dict(label='baseline',quality_pass=None,agreed=[])))
        panel[1]['result']['priority']=['plant']
        self.assertEqual(agreed_priorities(panel),['plant'])

    def test_pose_invariance(self):
        shot={'eye_m':[1,2,3],'target_m':[4,5,6],'lens_mm':51.4,'azimuth_deg':-5}
        for level in range(5):
            for i in [0,1]:
                new=light_setup(shot,{'light':level},i)
                self.assertEqual(camera(shot),camera(new))
                new['eye_m'][0]=2
                self.assertNotEqual(camera(shot),camera(new))

    def test_verification_cannot_invoke_external_services(self):
        with tempfile.TemporaryDirectory() as d,patch('tuligo.engine.blind_review.call') as call:
            with self.assertRaises(FileNotFoundError):
                review([Path(d)/'v.jpg'],Path(d))
            call.assert_not_called()

