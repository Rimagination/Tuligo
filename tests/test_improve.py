"""Small contract fixtures. GPU equivalence is exercised separately on the real project."""
import tempfile
import unittest
from types import SimpleNamespace
from pathlib import Path
from unittest.mock import patch

import numpy as np
from PIL import Image

from tuligo import api
from tuligo.engine.camera import read,save
from tuligo.engine.diagnose import frame_change,frame_issues,frame_metrics,material_plan
from tuligo.engine.guided import forbidden_crossings, support_gaps
from tuligo.engine.improve import feedback,validate
from tuligo.engine.quality import fingerprint


class RepairTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.src = self.root/'scene.glb'
        self.src.write_bytes(b'static fixture')

    def test_noisy_flat_and_unmeasurable(self):
        noisy = np.full((64,64),110,np.uint8)
        noisy[1::4,1::4]=156
        Image.fromarray(noisy).save(self.root/'in.png')
        metrics = frame_metrics(self.root/'in.png')
        self.assertGreater(metrics['bright_fraction'],.05)
        self.assertIn('BRIGHT_FRACTION',[x['code'] for x in frame_issues(metrics,{})])
        Image.new('L',(60,60),0).save(self.root/'black.png')
        self.assertEqual(frame_issues(frame_metrics(self.root/'black.png'),{})[0]['code'],
                         'INSUFFICIENT_FLAT_PIXELS')
        self.assertRaises(ValueError,frame_change,self.root/'in.png',self.root/'black.png')
        moved=noisy.copy()
        moved[1,1]=110
        moved[2,2]=156
        Image.fromarray(moved).save(self.root/'moved.png')
        diff=frame_change(self.root/'in.png',self.root/'moved.png')
        self.assertEqual(diff['repeated_bright'],255)
        self.assertEqual(diff['previous_bright'],256)
        self.assertEqual(diff['difference_p95'],0)

    def test_color_requires_intact_masked_reference(self):
        image=self.root/'sample.png'
        Image.new('RGB',(64,64),(128,0,255)).save(image)
        mask=self.root/'mask.png'
        fg=np.zeros((64,64),np.uint8)
        fg[16:48,16:48]=255
        Image.fromarray(fg).save(mask)
        save(self.root/'reference.json',dict(image=str(image),size=[64,64],
             image_sha256=fingerprint(image),mask_sha256=fingerprint(mask)))
        view=SimpleNamespace(name='front',folder=self.root)
        controls=dict(stone=dict(source='calibrated sample',swatch=dict(view='front',box_xyxy=[16,16,19,19])))
        doc=dict(materials=[dict(name='stone')])
        look,changes=material_plan(doc,{},controls,[view])
        np.testing.assert_allclose(look['materials']['stone']['color'],[.2158605,0,1],atol=1e-6)
        self.assertEqual(changes[0]['image_sha256'],fingerprint(image))
        controls['stone']['swatch']['box_xyxy']=[15,15,19,19]
        self.assertRaises(ValueError,material_plan,doc,{},controls,[view])
        Image.new('L',(64,64),255).save(mask)
        self.assertRaisesRegex(ValueError,'mask changed',material_plan,doc,{},controls,[view])

    def fake_trace(self,scene,folder,*,art,spp,**kwargs):
        folder.mkdir(parents=True)
        path = folder/'fixture.png'
        frame = np.full((64,64),110,np.uint8)
        if spp<64:
            frame[1::4,1::4]=156
        Image.fromarray(frame).save(path)
        save(folder/'art.json',art)
        save(folder/'shot.json',{'lens_mm':56})
        save(path.with_suffix('.json'),{'to_png_s':1})
        return dict(project=str(folder),image=str(path),image_sha256=fingerprint(path),
                    scene_sha256=fingerprint(scene),delivery_allowed=False,
                    sampling=dict(mean_spp=spp,samples=spp*4096))

    def test_feedback_rerenders_and_keeps_best(self):
        for limit,expected,stop in [(64,2,'within_image_limits'),(32,1,'sample_limit')]:
            out = self.root/str(limit)
            with patch('tuligo.engine.improve.trace',self.fake_trace):
                result = feedback(self.src,out,policy=dict(start_spp=32,min_spp=16),width=64,spp=limit)
            data=read(out/'selection.json')
            self.assertEqual(data['selected'],expected)
            self.assertEqual(data['stop'],stop)
            self.assertIn('change',data['trials'][1])
            self.assertEqual(data['total_samples'],sum(t['samples'] for t in data['trials']))
            self.assertEqual(fingerprint(Path(result['image'])),data['trials'][expected-1]['frame']['image_sha256'])
            self.assertFalse(result['delivery_allowed'])
            self.assertEqual(result['review_required'],limit==32)
            self.assertEqual(read(out/'art.json')['adaptive']['min_spp'],expected*16)

    def test_support_is_measured_at_the_requested_station(self):
        floor=np.array([[[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]]])
        nodes=dict(wall=(floor+[0.,0.,.55],{}),paving=(floor,{}))
        pairs=[dict(part='wall',base='paving',max_gap_m=.01,points_xy=[[.2,.2],[2,2]])]
        rows=support_gaps(nodes,pairs)
        self.assertAlmostEqual(rows[0]['gap_m'],.55)
        self.assertTrue(rows[0]['failed'])
        self.assertTrue(rows[1]['failed'])
        self.assertIsNone(rows[1]['gap_m'])

    def test_solid_crossing_does_not_confuse_water_and_stone(self):
        floor=np.array([[[0.,0.,0.],[2.,0.,0.],[0.,2.,0.]]])
        doc=dict(nodes=[dict(name='Pool',mesh=0)],
                 meshes=[dict(primitives=[dict(indices=0,material=0),
                                          dict(attributes=dict(POSITION=1),material=1)])],
                 accessors=[dict(count=3),dict(count=3)],
                 materials=[dict(name='water'),dict(name='rim')])
        jet=np.array([[[.4,.4,-.6],[.4,.4,.6],[.8,.8,.6]]])
        nodes=dict(Pool=(np.concatenate([floor,floor+[3.,0.,0.]]),{}),Pipe=(jet,{}))
        rule=dict(source='joint detail',part_pattern='Pipe',obstacle='Pool',materials=['rim'])
        self.assertFalse(forbidden_crossings(doc,nodes,[rule]))
        nodes['Pipe']=(jet+[3.,0.,0.],{})
        self.assertEqual(forbidden_crossings(doc,nodes,[rule])[0]['part'],'Pipe')
        self.assertRaises(ValueError,forbidden_crossings,doc,nodes,[dict(rule,materials=['absent'])])
        self.assertRaises(ValueError,forbidden_crossings,doc,nodes,[dict(rule,source='')])

    def test_material_controls_and_sampling_fail_closed(self):
        doc=dict(materials=[dict(name='spray')])
        original=dict(aliases={'spray':'water'})
        rule=dict(source='test sheet',target=dict(transmission=.96,ior=1.333))
        look,changes=material_plan(doc,original,dict(spray=rule))
        self.assertEqual(len(changes),1)
        self.assertNotIn('materials',original)
        self.assertEqual(look['materials']['water']['ior'],1.333)
        self.assertFalse(material_plan(doc,look,dict(spray=rule))[1])
        for bad in [dict(source='',target=rule['target']),dict(source='x',target={'metallic':1.1})]:
            self.assertRaises(ValueError,material_plan,doc,original,dict(spray=bad))
        for policy in [dict(min_spp=120),dict(relative_error=0),dict(attempts=0),dict(unknown=True)]:
            self.assertRaises(ValueError,validate,dict(render=policy),64)
        self.assertRaises(ValueError,api.trace,self.src,self.root/'never',spp=8,adaptive=True)
        self.assertFalse((self.root/'never').exists())

