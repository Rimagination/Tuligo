import unittest
import numpy as np

from tuligo.engine.sheet import simulate_sheet


class SheetTests(unittest.TestCase):
    def setUp(self):
        y, x = np.mgrid[:5, :7]
        self.grid = np.stack([x*.04, y*.04, x*0.+.15], axis=2)

    def test_landing_and_friction(self):
        seq = simulate_sheet(self.grid, 26, velocity=[.7, 0, 0], floor=.002)
        self.assertGreaterEqual(seq[..., 2].min(), .002-1e-10)
        self.assertAlmostEqual(seq[-1, ..., 2].max(), .002, places=4)
        self.assertLess(np.max(np.abs(seq[-1]-seq[-2])), 1e-6)
        self.assertGreater(seq[-1, 0, 0, 0], .04)

    def test_world_space_wind_and_initial_pose(self):
        # Shift the same deformed sheet half a gust wavelength.
        modes = [[0., 0., np.pi, 0., 0., 0., 0., 1.]]
        z = []
        for shift in (.35, 1.35):
            pose = self.grid + [0., 0., shift]
            q = simulate_sheet(self.grid, 3, initial_pose=pose, gravity=0.,
                               wind_modes=modes, floor=-5.)
            np.testing.assert_array_equal(q[0], pose)
            z.append((q[-1] - pose)[..., 2].mean())
        self.assertGreater(z[0], .002)
        self.assertAlmostEqual(z[1], -z[0], places=7)
        for bad in (dict(initial_pose=self.grid[1:]), dict(wind_modes=[[0]*7]),
                    dict(wind_modes=[[np.nan]*8]), dict(stall_angle_deg=90)):
            with self.assertRaises(ValueError):
                simulate_sheet(self.grid, 3, **bad)

    def test_attachment_depends_on_incidence(self):
        def rise(air, stall):
            q = simulate_sheet(self.grid, 4, gravity=0., wind=air,
                               tangential_drag=0., stall_angle_deg=stall)
            return (q[-1] - q[0])[..., 2].mean()
        # A 19-degree flow stays attached at a 30-degree threshold.
        self.assertGreater(rise([2., 0., .7], 30.), rise([2., 0., .7], 8.))
        self.assertAlmostEqual(rise([0., 0., 2.], 30.), rise([0., 0., 2.], None))
        self.assertAlmostEqual(rise([3., 0., 0.], 30.), 0.)

    def test_soft_crease_and_uniform_limit(self):
        args = dict(pins=[7*y+x for y in range(5) for x in range(4)],
                    gravity=2., bend=400., floor=-1.)
        full = simulate_sheet(self.grid, 9, **args)
        same = simulate_sheet(self.grid, 9, column_bend=np.ones(7),
                              row_bend=np.ones(5), **args)
        np.testing.assert_allclose(full, same)
        soft = simulate_sheet(self.grid, 9, column_bend=[1,1,1,.01,1,1,1], **args)
        self.assertLess(soft[-1, 2, -1, 2], full[-1, 2, -1, 2])
        for values in ([-1]*5, [float('nan')]*5, [1]*4):
            with self.assertRaises(ValueError):
                simulate_sheet(self.grid, 9, row_bend=values)

    def test_wind_and_moving_frame(self):
        from tuligo.engine.airflow import travelling_gusts, carry_sheet

        t = np.arange(32)/24
        wind = travelling_gusts(self.grid, t, seed=41)
        np.testing.assert_array_equal(wind, travelling_gusts(self.grid, t, seed=41))
        self.assertGreater(np.std(wind[:, 0, 0]-wind[:, -1, -1]), .01)
        route = np.column_stack((t, 3*t, 1+t))
        q = self.grid + route[:, None, None]
        placed = carry_sheet(q, route)
        np.testing.assert_allclose(placed.mean((1,2)), route, atol=1e-12)
        moved = carry_sheet(q+wind, route, excursion=.09)
        self.assertLess(np.linalg.norm(moved.mean((1,2))-route, axis=1).max(), .09)
        np.testing.assert_allclose(np.diff(moved, axis=2), np.diff(q+wind, axis=2))

    def test_moving_pins_and_pressure(self):
        pins = np.arange(7)
        targets = self.grid[0] + np.linspace(0, .04, 18)[:, None, None]*[1., 0., 0.]
        seq = simulate_sheet(self.grid, 18, pins=pins, targets=targets, wind=[0, 0, 3])
        np.testing.assert_allclose(seq[:, 0], targets, atol=1e-9)
        self.assertGreater(seq[-1, -1, 3, 2], .16)
        self.assertLess(np.linalg.norm(np.diff(seq, axis=2), axis=-1).max(), .043)

    def test_capsule_and_bad_inputs(self):
        a = np.array([.12, .055, .02])
        seq = simulate_sheet(self.grid, 15, capsules=[(a, a, .067)])
        self.assertGreaterEqual(np.linalg.norm(seq-a, axis=-1).min(), .067-1e-8)
        for bad in [dict(pins=[35]), dict(pins=[1, 1]), dict(wind=[1, np.nan, 0]),
                    dict(substeps=0), dict(bend=-1)]:
            with self.assertRaises(ValueError):
                simulate_sheet(self.grid, 3, **bad)

    def test_crossing_edges_on_folded_strip(self):
        from tuligo.engine.sheet import sheet_crossings

        flat = np.array([[[x, y, 0.] for x in range(4)] for y in (0, 1)])
        fold = flat.copy()
        fold[:, :, 0] = [0, 1, 0, 1]
        fold[:, :, 2] = [0, 1, 1, 0]
        fold[:, 2:, 1] += .13
        hits = sheet_crossings(np.stack([flat, fold, flat]))
        self.assertEqual(list(hits), [1])
        self.assertGreater(hits[1], 0)
        self.assertEqual(sheet_crossings(self.grid[None]), {})
        self.assertEqual(sheet_crossings(1.e-5*fold[None]), {0: hits[1]})
        for bad in (flat, flat[None, :1], flat[None]*np.nan):
            with self.assertRaises(ValueError):
                sheet_crossings(bad)

    def test_thin_print_matching_diagonals(self):
        from tuligo.engine.sheet import sheet_triangles

        curved = self.grid.copy()
        curved[::2, ::2, 2] += .006
        offset = np.array([0., 0., .00007])
        front = sheet_triangles(curved)
        back = sheet_triangles(curved - offset, back=True)
        self.assertEqual(front.shape, (48, 3, 3))
        np.testing.assert_allclose(back[:, [0, 2, 1]] + offset, front)
        uv = sheet_triangles(curved[..., :2], back=True)
        np.testing.assert_array_equal(uv, back[..., :2])
        with self.assertRaises(ValueError):
            sheet_triangles(curved[:1])
