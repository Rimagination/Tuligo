import unittest
import numpy as np
from tuligo.engine.gust import Gust


class GustTests(unittest.TestCase):
    def test_front_propagates(self):
        gust = Gust((0, 0), 0, 2., .25)
        water = np.array([0., .25, .5, 1.])
        power = gust.pressure(water, 0., .25)
        self.assertAlmostEqual(power[0], 1.)
        self.assertTrue(0. < power[1] < 1.)
        np.testing.assert_array_equal(power[2:], 0.)
        self.assertAlmostEqual(gust.pressure(1., 0., .75), 1.)
        z = gust.ripples(water, 0., .25, .002)
        np.testing.assert_array_equal(z[2:], 0.)
        self.assertGreater(np.max(np.abs(z)), 0.)
        self.assertLessEqual(np.max(np.abs(z)), .002)

    def test_bad_inputs(self):
        for speed in (0, -1, np.inf, np.nan):
            with self.assertRaises(ValueError):
                Gust((0, 0), 0., speed, .12)
