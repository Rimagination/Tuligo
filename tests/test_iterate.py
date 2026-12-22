"""The edit contract and independent GLB verifier do not require a GPU."""
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

from tuligo.engine.iterate import binary_digest, metadata, validate, verify_export


def scene():
    return dict(nodes=[dict(name='detail', mesh=0), dict(name='back', mesh=0)],
                scenes=[dict(nodes=[0])], extras={'id': 'untouched'})


def encode(path, doc, payload=b'1234'):
    data = json.dumps(doc).encode()
    data += b' ' * (-len(data) % 4)
    path.write_bytes(struct.pack('<4sIIII', b'glTF', 2, len(data)+28+len(payload), len(data), 0x4e4f534a)
                     + data + struct.pack('<I4s', len(payload), b'BIN\0') + payload)


class EditTests(unittest.TestCase):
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
