"""The edit contract and independent GLB verifier do not require a GPU."""
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

from tuligo.engine.iterate import (binary_digest, metadata, validate, validate_relight,
                                   validate_water, verify_export)


def scene():
    return dict(nodes=[dict(name='detail', mesh=0), dict(name='back', mesh=0)],
                scenes=[dict(nodes=[0])], extras={'id': 'untouched'})


def encode(path, doc, payload=b'1234'):
    data = json.dumps(doc).encode()
    data += b' ' * (-len(data) % 4)
    path.write_bytes(struct.pack('<4sIIII', b'glTF', 2, len(data)+28+len(payload), len(data), 0x4e4f534a)
                     + data + struct.pack('<I4s', len(payload), b'BIN\0') + payload)


class EditTests(unittest.TestCase):
    def test_rotation_is_parent_z_up_and_rejects_changed_output(self):
        doc = scene()
        doc['nodes'][0]['rotation'] = [2**-.5, 0, 0, 2**-.5]
        edits = {'detail': {'rotation_deg': [0, 0, 90]}}
        validate({'frames': [{'nodes': edits}]}, doc)
        changed = scene()
        with tempfile.TemporaryDirectory() as tmp:
            glb = Path(tmp)/'rotated.glb'
            changed['nodes'][0]['rotation'] = [.5, .5, -.5, .5]
            encode(glb, changed)
            binary = binary_digest(glb)
            verify_export(doc, binary, edits, glb)
            for invalid in [[.5, .5, .5, .5], [0, 0, 0, float('nan')], [1, 0, 0]]:
                changed['nodes'][0]['rotation'] = invalid
                encode(glb, changed)
                with self.assertRaisesRegex(ValueError, 'rotation'):
                    verify_export(doc, binary, edits, glb)

    def test_field_relight_and_lamp_parameters(self):
        frames = [dict(nodes={})]
        art = dict(field_sky=1., field_relight=dict(sun_rgb=[1., .6, .2]))
        validate_relight(frames, art)
        for bad in [dict(field_sky=0), dict(field_relight=dict(sky_rgb=[1, -1, 1])),
                    dict(softboxes=[]), dict(direct=float('nan'))]:
            with self.assertRaises(ValueError):
                validate_relight(frames, dict(art, **bad))
        with self.assertRaisesRegex(ValueError, 'sun_angle'):
            validate_relight([dict(look=dict(sun_angle=.05))], art)
        lamp = dict(position_m=[1., 2., 3.], intensity=[4., 2., .75])
        spec = dict(bounds_m=[-10, -20, 10, 0], lamps=[lamp])
        validate_water(frames, {}, dict(water_lights=spec))
        for bad in [dict(bounds_m=[1, 0, 0, 1]), dict(z_m=3), dict(roughness=0),
                    dict(lamps=[dict(lamp, intensity=[1, -1, 1])])]:
            with self.assertRaises(ValueError):
                validate_water(frames, {}, dict(water_lights=dict(spec, **bad)))
        for bad in [dict(wind_rows_m=.1), dict(wind_heading_deg=True), dict(wind_rows_m=-1)]:
            with self.assertRaises(ValueError):
                validate_water(frames, {}, bad)

    def test_water_clock_and_separate_movers(self):
        doc = scene()
        doc['nodes'][1]['mesh'] = 1
        doc['scenes'][0]['nodes'].append(1)
        doc['meshes'] = [dict(primitives=[dict(material=i)]) for i in range(2)]
        doc['materials'] = [dict(name='wood'), dict(name='estuary')]
        art = dict(aliases={'estuary': 'river'}, swell_m=.1)
        moves = dict(rotation_deg=[1, 2, 3], offset_m=[0, 0, .05])
        frame = dict(nodes={'detail': moves}, look=dict(wave_time_s=1, wave_phase=.2))
        validate_water([frame], doc, art)
        validate_water([frame], doc, dict(art, wind_heading_deg=80, wind_rows_m=.024))
        wake = dict(origin_m=[0, 0], velocity_m_s=[1.2, 0], length_m=8, beam_m=2, height_m=.1)
        validate_water([frame], doc, dict(art, boat_wakes=[wake]))
        for bad in [dict(beam_m=0), dict(origin_m=[1]), dict(velocity_m_s=[0, 0]),
                    dict(velocity_m_s=[0, float('inf')]), dict(height_m=-1)]:
            with self.assertRaises(ValueError):
                validate_water([frame], doc, dict(art, boat_wakes=[dict(wake, **bad)]))
        validate_water([dict(nodes={'detail': moves}, look=dict(wave_phase=.2))], doc, {})
        for bad in [0, -1, float('nan'), True]:
            with self.assertRaisesRegex(ValueError, 'swell_m'):
                validate_water([frame], doc, dict(art, swell_m=bad))
        with self.assertRaisesRegex(ValueError, 'every frame'):
            validate_water([frame, dict(nodes={})], doc, art)
        with self.assertRaisesRegex(ValueError, 'active river'):
            validate_water([frame], doc, dict(swell_m=.1))
        with self.assertRaisesRegex(ValueError, 'fixed'):
            validate_water([dict(frame, nodes={'back': moves})], doc, art)

    def test_frames_only_does_not_disable_independent_verification(self):
        from tuligo.engine import iterate
        with self.assertRaisesRegex(ValueError, 'GLB'):
            iterate.iterate(None, {}, None, frames_only=True, verify=True)

    def test_background_failure_never_publishes_batch(self):
        from tuligo.engine import iterate
        doc = scene()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            glb, dest = root/'input.glb', root/'run'
            encode(glb, doc)
            def prepare(*args, **kwargs):
                dest.mkdir()
                (dest/'Plant.glb').write_bytes(glb.read_bytes())
                for name in ['art.json', 'shot.json']:
                    (dest/name).write_text('{}')
                return {'scene_sha256':'fixture', 'warnings':[]}
            with (patch.object(iterate.camera, 'trace', side_effect=prepare),
                  patch.object(iterate.proof.Runtime, 'prepare', return_value=(('x', {}), [], None)),
                  patch.object(iterate.aec_release, 'executable', return_value='fixture'),
                  patch.object(iterate.proof, 'assets', return_value=(None, {}, {})),
                  patch.object(iterate.revisions.Frames, 'render')):
                with self.assertRaises(FileNotFoundError):
                    iterate.iterate(glb, {'frames':[{'nodes':{}}]}, dest)
            self.assertFalse((dest/'iterations.json').exists())

    @unittest.skipUnless(os.environ.get('TULIGO_TEST_GPU') == '1', 'requires offline Vulkan ray tracing')
    def test_moving_boat_and_water_restore_the_first_frame(self):
        from tuligo import api
        from tuligo.engine import arch_mesh as mesh
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mesh.reset()
            self.addCleanup(mesh.reset)
            mesh.group('Water')
            mesh.strip(mesh.trim, [[(x/3, y/3, 0) for x in range(-9, 10)] for y in range(-9, 10)])
            mesh.group('Launch')
            mesh.box(mesh.iron, 0, 0, .2, 1.6, .6, .45)
            path = root/'river.glb'
            mesh.export(path)
            art = dict(aliases={mesh.trim: 'river'}, swell_m=.115, boat_wakes=[
                dict(origin_m=[0, 0], velocity_m_s=[1.2, 0], length_m=1.6, beam_m=.6, height_m=.06)])
            initial = dict(nodes={}, look=dict(wave_time_s=0, wave_phase=0))
            water = dict(nodes={}, look=dict(wave_time_s=.62, wave_phase=0))
            both = dict(nodes={'Launch': dict(rotation_deg=[8, 2, 6], offset_m=[0, .1, .02])},
                        look=dict(wave_time_s=1.2, wave_phase=.09))
            job = api.iterate(path, dict(frames=[initial, water, both, initial]), root/'batch',
                              width=256, spp=5, art=art, verify=True)
            frames = json.loads(Path(job['report']).read_bytes())['frames']
            self.assertTrue(all(f['timing']['edit']['wave_vertices'] > 0 for f in frames))
            self.assertEqual(len({f['image_sha256'] for f in frames}), 3)
            self.assertEqual(frames[0]['image_sha256'], frames[-1]['image_sha256'])
            self.assertEqual(frames[0]['model_sha256'], frames[1]['model_sha256'])
            self.assertNotEqual(frames[0]['model_sha256'], frames[2]['model_sha256'])

    @unittest.skipUnless(os.environ.get('TULIGO_TEST_GPU') == '1', 'requires offline Vulkan ray tracing')
    def test_nested_instances_shared_material_and_undo(self):
        from tuligo import api
        from tuligo.engine import arch_mesh as mesh
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root/'sample.glb'
            mesh.reset()
            self.addCleanup(mesh.reset)
            mesh.group('Parent', 'Machine')
            mesh.box(mesh.iron, 0, 0, .4, .5, .4, .8)
            mesh.box(mesh.trim, 0, 0, .85, .65, .5, .1)
            mesh.export(path)
            data = path.read_bytes()
            doc = metadata(path)
            off = 28 + struct.unpack_from('<I', data, 12)[0]
            a,b = doc['meshes'][0]['primitives']
            b['material'] = a['material']
            doc['nodes'][0]['children'] = [1]
            doc['nodes'].extend([dict(mesh=0, name='Child', translation=[.9,0,0]),
                                 dict(mesh=0, name='Other', translation=[-.9,0,0])])
            doc['scenes'][0]['nodes'] = [0,2]
            encode(path, doc, data[off:])
            edit = {'Parent':{'scale':[1.18, 1, 1]}}
            revisions = {'frames':[{'nodes':{}}, {'nodes':edit},
                                   {'nodes':edit, 'look':{'exposure':.52}}, {'nodes':{}}]}
            result=api.iterate(path,revisions,root/'batch',width=256,spp=5,verify=True)
            frames=json.loads(Path(result['report']).read_bytes())['frames']
            self.assertEqual([f['timing']['edit']['changed_nodes'] for f in frames], [0,2,0,2])
            self.assertEqual([f['timing']['retone'] for f in frames], [False,False,True,False])
            self.assertEqual(frames[0]['model_sha256'], frames[-1]['model_sha256'])
            self.assertEqual(frames[0]['image_sha256'], frames[-1]['image_sha256'])
            self.assertEqual(len({f['image_sha256'] for f in frames}),3)

    def test_reject_unavailable_ambiguous_or_matrix(self):
        plan = {'frames':[{'nodes':{'detail':{'scale':[1,2,3]}}}]}
        doc = scene()
        validate(plan, doc)
        doc['scenes'][0]['nodes'] = [1]
        with self.assertRaises(ValueError):
            validate(plan, doc)
        doc = scene()
        doc['nodes'][1]['name'] = 'detail'
        with self.assertRaises(ValueError):
            validate(plan, doc)
        doc = scene()
        doc['nodes'][0]['matrix'] = [0]*16
        with self.assertRaises(ValueError):
            validate(plan, doc)

    def test_invalid_values_and_unknown_fields_fail_closed(self):
        for bad in [None, {}, {'scale':[1,1,0]}, {'scale':[1,-1,1]}, {'scale':[True,1,1]},
                    {'offset_m':[0,0]}, {'offset_m':[0,float('nan'),1]}, {'scle':[1,1,1]}]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                validate({'frames':[{'nodes':{'detail':bad}}]}, scene())
        for bad in [[], [{'nods':{}}], [{'nodes':{}, 'look':{'invalid':1}}]]:
            with self.assertRaises(ValueError):
                validate({'frames':bad}, scene())

    def test_glb_verification_tracks_only_requested_properties(self):
        doc = scene()
        edits = {'detail':{'scale':[2,3,4], 'offset_m':[2,4,6]}}
        with tempfile.TemporaryDirectory() as tmp:
            glb = Path(tmp)/'changed.glb'
            changed = scene()
            changed['nodes'][0].update(scale=[2,4,3], translation=[2,6,-4])
            encode(glb, changed)
            binary = binary_digest(glb)
            verify_export(doc, binary, edits, glb)
            self.assertEqual(metadata(glb), changed)
            encode(glb, changed, b'1243')
            with self.assertRaises(ValueError):
                verify_export(doc, binary, edits, glb)
            changed['extras']['id'] = 'stale'
            encode(glb, changed)
            with self.assertRaises(ValueError):
                verify_export(doc, binary, edits, glb)
