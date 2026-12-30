import unittest
from unittest.mock import patch
from tuligo.engine.camera import camera
from tuligo.engine import cinematography as cinema


class WorldCameraTests(unittest.TestCase):
    def setUp(self):
        self.view=dict(eye_m=[0,-4,1],target_m=[0,0,1],lens_mm=45,focus_m=4,f_stop=2.8)
        self.cfg=dict(fps=24,shutter_deg=165,keyframes=[
            dict(frame=0,shot=self.view),
            dict(frame=4,shot=dict(self.view,eye_m=[1,-2,1],focus_m=2))])

    def frames(self):
        with patch.object(cinema.shutil,'which',return_value='tool'):
            out=cinema.settings('video',self.cfg,dict(production=dict(quality='Q1')))
        self.assertEqual(out['backend'],'trace')
        return [f['shot'] for f in out['frames']]

    def test_roll_preserves_forward_and_previous_orientation(self):
        from tuligo.engine.camera import basis
        import numpy as np
        for key, angle in zip(self.cfg['keyframes'], [0, 180]):
            key['shot']['roll_deg'] = angle
        seq = self.frames()
        self.assertEqual(seq[2]['roll_deg'], 90.)
        self.assertEqual(seq[2]['motion_from']['roll_deg'], 45.)
        _, b = basis(dict(self.view, roll_deg=90.))
        np.testing.assert_allclose(b[:, 0], [0, 0, 1], atol=1e-12)
        np.testing.assert_allclose(b[:, 1], [-1, 0, 0], atol=1e-12)
        np.testing.assert_allclose(b[:, 2], [0, 1, 0], atol=1e-12)
        for bad in [float('inf'), float('nan'), True, '0']:
            with self.assertRaises(ValueError):
                camera(None, shot=dict(self.view, roll_deg=bad))

    def test_dolly_and_focus(self):
        seq=self.frames()
        self.assertEqual(seq[2]['eye_m'],[.5,-3,1])
        self.assertEqual(seq[2]['focus_m'],3.)
        self.assertEqual(seq[2]['motion_from']['eye_m'],seq[1]['eye_m'])
        for pose in seq:
            self.assertEqual(camera(None,shot=pose),pose)
            self.assertNotIn('motion_from',pose.get('motion_from',{}))
        self.assertNotIn('motion_from',self.view)

    def test_shutter_stops_at_cut(self):
        self.cfg['keyframes'][0]['curve']='cut'
        seq=self.frames()
        self.assertNotIn('motion_from',seq[0])
        self.assertNotIn('motion_from',seq[-1])
        self.assertEqual(seq[2]['motion_from']['eye_m'],seq[2]['eye_m'])
        self.assertNotIn('motion_from',seq[2]['motion_from'])

    def test_reject_ambiguous_or_invalid_views(self):
        for v in [dict(f_stop=0),dict(focus_m=.01),dict(target_m=[0,-4,2]),
                  dict(azimuth_deg=43),dict(eye_m=[2,4])]:
            self.cfg['keyframes'][0]['shot']={**self.view,**v}
            with self.assertRaises(ValueError):
                self.frames()
        self.cfg['keyframes'][0]=dict(frame=0,azimuth=20)
        with self.assertRaises(ValueError):
            self.frames()
        with self.assertRaises(ValueError):
            camera(None,shot=dict(self.view,shutter_deg=400,motion_from=self.view))
