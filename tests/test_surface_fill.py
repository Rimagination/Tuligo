import unittest

import numpy as np

from tuligo.engine.surface_fill import surface_fill


class SurfaceFillTests(unittest.TestCase):
    def test_fill_stays_inside_silhouette(self):
        image = np.full((48, 64, 3), 74, np.uint8)
        grid = np.array([[[9., 8.], [43., 8.]], [[9., 37.], [43., 37.]]])
        result = surface_fill(image, grid, np.ones((1, 1)))
        inside = np.zeros(image.shape[:2], bool)
        inside[9:37, 10:43] = True
        np.testing.assert_array_equal(result[~inside], image[~inside])
        self.assertGreater(result[21, 27, 2], image[21, 27, 2])
        self.assertTrue((image == 74).all())

    def test_offscreen_and_edge_on(self):
        image = np.full((31, 42, 3), 77, np.uint8)
        for x in (-40., 13., 64.):
            line = np.array([[[x, 0.], [x, 23.]], [[x, 1.], [x, 24.]]])
            result = surface_fill(image, line, np.ones((1, 1)))
            np.testing.assert_array_equal(result, image)
