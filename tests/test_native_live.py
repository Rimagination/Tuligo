"""Native recipe dependency and image parity regressions."""
import json
import os
from pathlib import Path
import tempfile
import unittest

from tuligo import api
from tuligo.engine.iterate import frame_art, validate

CASE = Path(__file__).resolve().parents[1]/'experiments'/'procedural-pastry.json'


class MaterialTests(unittest.TestCase):
    def test_invalid_acceleration_options_fail_before_render(self):
        for options in (dict(oidn_shared="scene/oidn.dll"), dict(adaptive_min=12),
                        dict(adaptive_min=65)):
            with self.subTest(options=options),self.assertRaises(ValueError):
                api.iterate(CASE,{},None,spp=64,**options)

    @unittest.skipUnless(os.environ.get('TULIGO_TEST_GPU')=='1' and os.environ.get('TULIGO_TEST_OIDN'),
                         'requires Vulkan and an explicitly supplied trusted OIDN DLL')
    def test_sobol_resident_cuda_and_mesh_undo(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            doc=dict(parts={'cup':dict(type='turned',material='glaze',center_m=[0,0,0],
                resolution=96,flutes=12,throw_m=.0002,
                profile_m=[[.08,0,0],[.1,.15,.001],[.092,.15,0],[.074,0,0]])},
                materials={'glaze':dict(color=[.2,.5,.5],size=[64,64])})
            api.forge(doc,root/'build',gpu_mesh=True,verify=True)
            report=json.loads((root/'build/report.json').read_bytes())
            self.assertEqual(report['frames'][0]['gpu_parts'],['cup'])
            edits={'frames':[dict(nodes={}),dict(nodes={'cup':dict(scale=[1.08,1,1])}),dict(nodes={})]}
            art=json.loads((root/'build/art.json').read_bytes())
            run=api.iterate(root/'build/model-0000.glb',edits,root/'renders',art=art,
                verify=True,width=256,spp=32,gpu_edits=True,sobol=True,adaptive_min=16,
                oidn_shared=os.environ['TULIGO_TEST_OIDN'])
            frames=json.loads(Path(run['report']).read_bytes())['frames']
            self.assertEqual(frames[0]['image_sha256'],frames[-1]['image_sha256'])
            self.assertNotEqual(frames[0]['image_sha256'],frames[1]['image_sha256'])
            for i,r in enumerate(frames):
                timing=r['timing']
                self.assertEqual(timing['camera_sampler'],'pbrt-fast-owen-sobol')
                self.assertEqual(timing['reuse']['denoise']['resident_call'],i+1)
                self.assertEqual(timing['reuse']['denoise']['input_host_upload_bytes'],0)
                self.assertEqual(timing['sampling']['pixels'],timing['width']*timing['height'])
                if i:
                    self.assertTrue(timing['edit']['device_mesh_checked'])

    def test_absolute_overrides_and_rejections(self):
        doc = dict(scenes=[dict(nodes=[])], nodes=[])
        art = dict(pbr={'slot':dict(asset='glb:uv0', gain=.7)})
        change = dict(nodes={}, pbr={'slot':dict(gain=.5, tint=[1, .7, 0])})
        validate({'frames':[change]},doc)
        self.assertEqual(frame_art(art,change)['pbr']['slot']['gain'],.5)
        self.assertEqual(frame_art(art,{'nodes':{}})['pbr']['slot']['gain'],.7)
        with self.assertRaises(ValueError):
            frame_art({},change)
        for patch in [None, {'asset':'another'}, {'gain':False}, {'tint':[1,2]},
                      {'normal_scale':float('nan')}, {'tint':[1,2,-1]}, {'roughness_mul':-1}]:
            with self.subTest(patch=patch), self.assertRaises(ValueError):
                validate(dict(frames=[dict(nodes={},pbr={'slot':patch})]),doc)

    @unittest.skipUnless(os.environ.get('TULIGO_TEST_GPU') == '1', 'requires Vulkan ray tracing')
    def test_native_to_resident_and_cold(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            case=json.loads(CASE.read_bytes())
            # Non power-of-two dispatch and smaller materials after a larger bake.
            case['materials']['Lemon']['size']=[99,79]
            built=api.forge(case,root/'batch',verify=True)
            self.assertFalse(built['delivery_allowed'])
            report=json.loads(Path(built['report']).read_bytes())['frames']
            self.assertEqual(report[1]['parts_rebuilt'],['Stick'])
            self.assertEqual(report[1]['materials_baked'],[])
            self.assertEqual(report[2]['parts_rebuilt'],[])
            self.assertEqual(report[2]['materials_baked'],['Lemon'])
            self.assertEqual(report[4]['parts_rebuilt'],['Glaze','Roll'])
            self.assertEqual(report[0]['sha256'],report[-1]['sha256'])
            self.assertEqual(len({r['sha256'] for r in report}),4)
            pbr={'Lemon':{'gain':.18,'roughness_mul':1.4}}
            frames=[{'nodes':{}},{'nodes':{},'pbr':pbr},
                    {'nodes':{},'pbr':pbr,'look':{'exposure':.7}},
                    {'nodes':{'Stick':{'offset_m':[.002,.001,0]}}},{'nodes':{}}]
            job=api.iterate(root/'batch'/'model-0000.glb',dict(frames=frames),root/'frames',
                            width=320,spp=21,verify=True,art=root/'batch'/'art.json')
            self.assertFalse(job['delivery_allowed'])
            checks=json.loads(Path(job['report']).read_bytes())['frames']
            self.assertEqual(checks[0]['image_sha256'],checks[-1]['image_sha256'])
            self.assertNotEqual(checks[0]['image_sha256'],checks[1]['image_sha256'])
            timing=[f['timing'] for f in checks]
            self.assertTrue(timing[1]['reuse']['pipeline_reused'])
            self.assertGreater(timing[1]['reuse']['reused_pixels'],0)
            self.assertEqual(timing[2]['reuse']['traced_pixels'],0)
            self.assertEqual(timing[3]['edit']['blas_rebuilt'],1)
            self.assertEqual(timing[3]['reuse']['reused_pixels'],0)
            self.assertEqual(timing[4]['reuse']['reused_pixels'],0)

