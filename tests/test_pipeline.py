"""Provider and release contracts. Fixtures do not authorize a user delivery."""
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless

from tuligo import api
from tuligo.engine import cinematography, production, pipeline
from tuligo.engine.camera import read,save
from tuligo.engine.forge import compile_native
from tuligo.engine.production_checks import measure

GPU=os.environ.get('TULIGO_TEST_GPU')=='1'


class PipelineTests(TestCase):
    def setUp(self):
        temp=TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root=Path(temp.name)
        self.plan=self.root/'plan.json'

    def brief(self,branch='text',products=('model',),**kw):
        cfg=dict(branch=branch,level='L3',view='normal',style='photo',priority='quality',use='display',
                 product=list(products),quality='Q1' if set(products)-{'model'} else None)
        return api.intent('test',output=self.root/'intent.json',**{**cfg,**kw})

    def test_discovery_and_provenance(self):
        data=api.pipeline()
        self.assertFalse(data['delivery_allowed'])
        self.assertIn('sculta',data['builders'])
        self.assertIn('mat.mc.cast@1',data['providers']['materialcraft']['assets'])
        for name in ('grid4d','clide3d','vork','vork_oidn'):
            provider=data['providers'][name]
            self.assertEqual(len(provider['commit']),40)
            self.assertEqual(len(provider['sha256']),64)
            self.assertIn('Permission is hereby granted',
                          (pipeline.INTEGRATIONS/provider['notice']).read_text('utf8'))
        for name in ('pbrt_sobol','pbrt_filter'):
            provider=data['providers'][name]
            self.assertEqual(provider['license'],'Apache-2.0')
            self.assertEqual(len(provider['sha256']),64)

    def test_intake_stops_before_all_work(self):
        brief=self.brief(level=None)
        save(self.plan,dict(intent='intent.json',sculta='nonexistent.sculta'))
        dst=self.root/'never'
        result=api.pipeline(self.plan,dst)
        self.assertEqual(result,api.pipeline(intent=brief))
        self.assertEqual(result['stage'],'question')
        self.assertEqual(result['next_question']['field'],'level')
        self.assertFalse(dst.exists())
        self.assertFalse(result['delivery_allowed'])

    def test_common_preflight_and_asset_lock(self):
        self.brief('engineering',('model','still'))
        doc=api.produce(example='tank')
        doc.update(still=dict(renderer='trace',spp=32),surfaces={'Concrete':dict(asset='mat.mc.cast@1')})
        save(self.plan,doc)
        plan=api.pipeline(self.plan)
        self.assertEqual(plan,api.produce(self.plan,check=True))
        accelerated=api.pipeline(self.plan,sobol=True,adaptive_min=16)
        self.assertIn('pbrt_sobol',accelerated['pipeline']['providers'])
        self.assertNotIn('vork_oidn',accelerated['pipeline']['providers'])
        self.assertNotIn('pbrt_sobol',plan['pipeline']['providers'])
        with self.assertRaisesRegex(ValueError,'sample ceiling'):
            api.pipeline(self.plan,sobol=True,adaptive_min=33)
        self.assertFalse(plan['delivery_allowed'])
        graph=plan['pipeline']
        self.assertEqual(graph['stages'][0]['route'],'precision')
        self.assertEqual(len(graph['assets']),4)
        self.assertEqual([s['id'] for s in graph['stages']],
                         ['intent','model','inspect','surfaces','still','review'])
        self.assertFalse(graph['stages'][-1]['automatic_approval'])
        done=set()
        for node in graph['stages']:
            self.assertTrue(set(node['requires'])<=done)
            done.add(node['id'])

    def test_material_and_modifier_fail_closed(self):
        self.brief(products=('model','still'))
        doc=api.produce(example='planter')
        doc['still']=dict(renderer='trace')
        for i,overrides in enumerate([
             dict(modifiers={'Unknown':[]}),dict(surfaces={'Stoneware':{'asset':'mat.mc.fake@1'}}),
             dict(surfaces={'Pot':{'asset':'mat.mc.cast@1'}}),
             dict(surfaces={'Stoneware':{'asset':'mat.mc.cast@1','tile_m':0}}),
             dict(surfaces={'Stoneware':{'asset':'mat.mc.cast@1'}},still=dict(renderer='preview')),
             dict(modifiers=None),dict(sculta='also.sculta')]):
            path=self.root/f'{i}.json'
            save(path,{**doc,**overrides})
            with self.subTest(case=i), self.assertRaises(ValueError):
                api.pipeline(path)

    def test_film_is_not_downgraded(self):
        self.brief('text',('model','still'),level='FILM',quality='Q4')
        doc=api.produce(example='film-planter')
        doc.update(still={'crop':[0,0,64,64]})
        save(self.plan,doc)
        result=api.pipeline(self.plan)
        self.assertEqual((result['level'],result['quality']),('FILM','Q4'))
        self.assertTrue(result['blockers'])
        self.assertFalse(result['delivery_allowed'])

    @skipUnless(shutil.which('sculta'),'optional Sculta CLI')
    def test_sculta_measurement_and_mutation(self):
        self.brief('engineering')
        src=self.root/'test.sculta'
        src.write_text('Panel = box(@{width},0.4,0.05,z0=0)\n',encoding='utf8')
        doc=dict(intent='intent.json',sculta=src.name,datum='Z up, metres',
                 sources={'d':dict(origin='design',note='test dimension')},
                 parameters={'width':dict(value=820,unit='mm',source='d')},
                 checks={'width':dict(span=['Panel'],axis='x',target='width',source='d',tolerance=.0001)})
        save(self.plan,doc)
        dst=self.root/'revision'
        result=api.pipeline(self.plan,dst,verify=True)
        self.assertFalse(result['blockers'])
        self.assertTrue(result['build']['verified'])
        self.assertAlmostEqual(result['measurements']['width']['actual'],.82,places=6)
        self.assertEqual(read(dst/'pipeline.json')['outcome']['review']['state'],'pending')
        with self.assertRaisesRegex(ValueError,'Unbound'):
            measure(dst/'model.glb',{},{},surfaces={'Unknown':{}})
        production._link(dst)
        src.write_text('Panel = box(2,2,2)',encoding='utf8')
        with self.assertRaisesRegex(ValueError,'Changed source'):
            production._link(dst)
        (dst/'pipeline.json').write_text('{}',encoding='utf8')
        with self.assertRaisesRegex(ValueError,'pipeline.json'):
            production._link(dst)

    @skipUnless(GPU,'native Rust integration')
    def test_native_preflight_and_motion(self):
        layers=[dict(op='bend',center_m=[0,0,.2],span_m=.4,degrees=20,origin='center_c'),
                dict(op='twist',center_m=[0,0,.2],span_m=.4,degrees=5),
                dict(op='taper',center_m=[0,0,.2],span_m=.4,strength=.03),
                dict(op='bulge',center_m=[0,0,.2],span_m=.4,strength=.1),
                dict(op='dab',center_m=[.1,0,.2],radius_m=.2,offset_m=[0,0,-.01])]
        data=compile_native(stacks={'piece':layers})
        self.assertEqual(data['stacks']['piece'],[layer['op'] for layer in layers])
        with self.assertRaises(ValueError):
            compile_native(stacks={'piece':[{**layers[-1],'falloff':[[0,1],[1,0],[.2,.5]]}]})
        keys=[dict(frame=0,azimuth=0,curve={'ease':[.9,.1]}),
              dict(frame=4,azimuth=80,curve='cut'),dict(frame=6,azimuth=120)]
        poses=cinematography.timeline(dict(fps=24,keyframes=keys))
        self.assertLess(poses[2]['azimuth'],40)
        self.assertEqual([poses[i]['azimuth'] for i in [0,4,5,6]],[0,80,80,120])
        keys[0]['curve']['ease'][1]=1.2
        with self.assertRaises(ValueError):
            cinematography.timeline(dict(fps=24,keyframes=keys))

    @skipUnless(GPU,'native Vulkan integration')
    def test_moving_camera_regenerates_pixels(self):
        self.brief(products=('model','video'))
        doc=api.produce(example='sofa')
        doc['modifiers']={'Seat_1':[dict(op='dab',center_m=[.372,-.101,.433],radius_m=.2,
                                              offset_m=[0,0,-.01])]}
        doc['video']=dict(renderer='trace',width=160,height=100,spp=1,fps=8,
                          keyframes=[dict(frame=0,azimuth=-70,curve={'ease':[.35,.8]}),
                                     dict(frame=2,azimuth=30)])
        save(self.plan,doc)
        dst=self.root/'moving'
        result=api.pipeline(self.plan,dst,verify=True)
        self.assertFalse(result['blockers'])
        record=production._link(dst)['record']
        video=record['media']['video']
        self.assertEqual(video['resident_frames'],2)
        self.assertEqual(len(set(video['frame_sha256'])),3)
        cold=cinematography.render('video',doc['video'],dst/'model.glb',self.root/'cold',
                                   record['intent'],read(dst/'art.json'),resident=False)
        self.assertEqual(video['frame_sha256'],cold['frame_sha256'])
        self.assertEqual(video['sha256'],cold['sha256'])
