import unittest

import numpy as np

from tuligo.engine.gait import walking_pose, knee_position


class GaitTests(unittest.TestCase):
    strikes = [(-27, -1.2), (-14, -.59), (0, 0), (13, .625), (27, 1.238),
               (39, 1.83), (52, 2.43)]

    def test_reach_and_contact(self):
        dual = 0
        for t in np.arange(0, 27, .1):
            _, legs = walking_pose(t, self.strikes)
            dual += int(all(leg.planted for leg in legs.values()))
            self.assertTrue(any(leg.planted for leg in legs.values()))
            for leg in legs.values():
                self.assertAlmostEqual(np.linalg.norm(leg.ankle-leg.knee), .441)
                self.assertAlmostEqual(np.linalg.norm(leg.hip-leg.knee), .458)
                z = leg.foot[2]-np.sin(np.radians(leg.pitch))*np.array([-.082,.213])
                self.assertGreaterEqual(z.min(), -1e-9)
                if leg.planted:
                    self.assertAlmostEqual(z.min(), 0.)
        self.assertGreater(dual, 0)

    def test_no_shoe_slide_or_pelvis_pop(self):
        feet = [walking_pose(t, self.strikes)[1]['L'].foot for t in range(3,10)]
        np.testing.assert_allclose(feet, np.zeros_like(feet), atol=1e-9)
        for t in (0, 13, 27):
            before, a = walking_pose(t-1e-6, self.strikes)
            after, b = walking_pose(t+1e-6, self.strikes)
            np.testing.assert_allclose(before, after, atol=1e-6)
            for key in a:
                np.testing.assert_allclose(a[key].knee, b[key].knee, atol=1e-6)

    def test_unreachable(self):
        with self.assertRaises(ValueError):
            knee_position(np.zeros(3), [0., 0., 1.8])
        with self.assertRaises(ValueError):
            walking_pose(53, self.strikes)

    def test_loading_and_recovery(self):
        def pose(t):
            return walking_pose(t, self.strikes, weight_transfer=True)
        self.assertGreater(pose(7)[0][2]-pose(1)[0][2], .026)
        for t in (0, 13, 27):
            p, a = pose(t-1e-6)
            q, b = pose(t+1e-6)
            np.testing.assert_allclose(p, q, atol=1e-6)
            for side in a:
                np.testing.assert_allclose(a[side].knee, b[side].knee, atol=1e-6)
        for t in np.arange(0, 27, .25):
            _, feet = pose(t)
            for leg in feet.values():
                self.assertAlmostEqual(np.linalg.norm(leg.ankle-leg.knee), .441)
                self.assertAlmostEqual(np.linalg.norm(leg.knee-leg.hip), .458)
                if leg.planted:
                    edge = np.array([-.082,.213])*np.sin(np.radians(leg.pitch))
                    self.assertAlmostEqual(leg.foot[2], edge.max())
