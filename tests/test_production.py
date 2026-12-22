"""Dual-route contracts. Synthetic decisions in these fixtures are not real model reviews."""
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase, skipUnless
import os

from tuligo import api
from tuligo.engine.camera import save,read
from tuligo.engine import authoring, cinematography, production, production_checks
from tuligo.engine.intent import load
from tuligo.engine.routing import BRANCHES


class ProductionTests(TestCase):
    def setUp(self):
        d=TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.root=Path(d.name)
        self.choices=dict(use='display',view='normal',level='L3',style='clay',priority='fast',product=['model'])

    def intent(self, branch, **kw):
        return api.intent('test',branch=branch,**{**self.choices,**kw})

    def test_socratic_roundtrip(self):
        start=self.root/'one.json'
        answer=api.intent('按图纸做工程设计',branch='engineering',output=start)
        self.assertEqual(answer['next_question']['field'],'view')
        self.assertNotIn('level',answer['selected'])
        answer=api.intent(from_file=start,view='normal',style='clay',priority='fast',product=['model'])
        self.assertEqual(answer['next_question']['field'],'level')
        self.assertEqual(len(answer['questions']),1)
        self.assertFalse(self.intent('text',style='anime')['review_required'])
        self.assertEqual(self.intent('text',style='anime',product=['still'])['next_question']['field'],'quality')
        self.assertEqual(self.intent('text',style='custom')['next_question']['field'],'direction')
        for name,(route,_) in BRANCHES.items():
            v=self.intent(name)
            self.assertEqual(load(v)['production']['route'],route)
            v['production']['route']='other'
            self.assertRaises(ValueError,load,v)

    def test_conflicting_choices(self):
        for kwargs in (dict(branch='history',route='creative'),dict(branch='sketch',level='L4'),
                       dict(branch='engineering',level='L5'),dict(branch='text',quality='Q4'),
                       dict(branch='text',lock=['seat'],freedom=['seat'])):
            self.assertRaises(ValueError,self.intent,**kwargs)

    def test_branch_specific_evidence(self):
        doc=api.produce(example='tank')
        for branch in ['survey','history','replica','sketch','concept']:
            self.assertTrue(production_checks.inputs(doc,self.root,self.intent(branch))['blockers'])
        doc['sources']['image']=dict(origin='generated',note='concept',file='image.bin')
        (self.root/'image.bin').write_bytes(b'fixture')
        for brief in [self.intent('history',level='L4'),self.intent('text',reference_policy='no_images')]:
            self.assertRaises(ValueError,production_checks.inputs,doc,self.root,brief)
        doc['sources']['image']['origin']='survey'
        self.assertTrue(production_checks.inputs(doc,self.root,self.intent('survey',level='L5'))['blockers'])
        for s in [*doc['parameters'].values(),*doc['checks'].values()]:
            s['source']='image'
        doc['parameters']['length'].update(value=10000,unit='mm')
        source=production_checks.inputs(doc,self.root,self.intent('survey',level='L5'))
        self.assertEqual(source['values_m']['length'],10)
        self.assertFalse(source['blockers'])

    def test_film_products_keep_geometry_and_finish_separate(self):
        from tuligo.engine import atelier
        brief=self.intent('concept',level='FILM',style='photo')
        for kind in ('sofa','planter'):
            doc=api.produce(example='film-'+kind)
            dims={k:d['value'] for k,d in doc['parameters'].items()}
            recipe=authoring.recipe(kind,dims,brief)
            parts=recipe['parts']
            for check in doc['checks'].values():
                self.assertTrue(set(check['span'])<=set(parts))
            light=atelier.lighting(kind,recipe['materials'])
            self.assertEqual(set(light['pbr']),set(recipe['materials']))
            self.assertEqual(len(light['softboxes']),4)
            if kind=='planter':
                self.assertEqual(parts['Porcelain']['flutes'],48)
                changed=atelier.collection(kind,dict(dims,drain=.030))
                for name in ('Porcelain','Footring'):
                    self.assertAlmostEqual(min(r[0] for r in changed['parts'][name]['profile_m']),.015)
                self.assertRaises(ValueError,atelier.collection,kind,dict(dims,drain=.20))
            else:
                self.assertEqual(parts['LeftArmWelt']['type'],'welt')
                self.assertEqual(parts['RightSeatThread']['type'],'stitch')
                self.assertGreater(parts['RightSeat']['press_m'][2],0)
                self.assertEqual(recipe['materials']['Legwood']['finish'],'walnut_axial')
            basic=authoring.recipe(kind,dims,self.intent('text',level='L3',style='photo'))
            self.assertFalse(set(parts)&set(basic['parts']))

    def test_photographic_quality_and_camera_lock(self):
        photo=self.intent('text',product=['still'],quality='Q4',style='photo')
        shot=dict(eye_m=[1,-2,1],target_m=[0,0,.35],sensor_mm=36.,lens_mm=65,height_ratio=.75)
        cfg=dict(width=2560,height=1920,shot=shot,crop=[900,460,1400,1000])
        actual=cinematography.settings('still',cfg,photo)
        self.assertEqual(actual['shot']['lens_mm'],65)
        for invalid in (dict(cfg,azimuth=80),dict(cfg,height=1400),dict(cfg,renderer='preview')):
            self.assertRaises(ValueError,cinematography.settings,'still',invalid,photo)
        good=dict(residual_p95=1.,bright_fraction=.0001,clipped=.002)
        self.assertFalse(cinematography.photographic_issues(photo,'still',good))
        for key,v in [('residual_p95',4.),('bright_fraction',.002),('clipped',.1)]:
            self.assertTrue(cinematography.photographic_issues(photo,'still',dict(good,**{key:v})))

    def test_measure_exported_net_dimensions_and_propagation(self):
        self.assertEqual(api.produce(example='tank'),authoring.example('tank'))
        dimensions={'length':10,'width':5,'depth':3,'wall':.25}
        native=authoring.recipe('tank',dict(dimensions,width=4.98),self.intent('engineering'))
        parts=[]
        for name,part in native['parts'].items():
            x,y,z=part['center_m']
            size=part['size_m']
            parts.append(dict(name=name,kind='box',params=dict(size=size),material='Marble',
                              origin=[x,y,z-size[2]/2]))
        glb=self.root/'test.glb'
        api.model(dict(parts=parts,metres_per_unit=1),glb)
        audit=production_checks.measure(glb,authoring.example('tank')['checks'],dimensions)
        self.assertEqual(set(audit['failed']),{'clear_width','volume'})
        self.assertAlmostEqual(audit['results']['volume']['deviation'],-.6,places=4)
        self.assertAlmostEqual(audit['results']['clear_width']['actual'],4.98,places=5)

    def test_timeline_and_permissions(self):
        cfg=dict(fps=24,keyframes=[dict(frame=0,azimuth=0,curve='smooth'),dict(frame=4,azimuth=100)])
        poses=cinematography.timeline(cfg)
        self.assertEqual([v['azimuth'] for v in poses],[0,15.625,50,84.375,100])
        for key in cfg['keyframes']:
            key['nodes']={'A':dict(offset_m=[0,0,0])}
        for branch in ['engineering','text']:
            self.assertRaises(ValueError,cinematography.settings,'video',cfg,
                              self.intent(branch,product=['video'],quality='Q2'))
        allowed=self.intent('text',product=['video'],quality='Q2',freedom=['A'])
        self.assertEqual(cinematography.settings('video',cfg,allowed)['backend'],'trace')
        cfg['keyframes'][1]['nodes']={}
        self.assertRaises(ValueError,cinematography.timeline,cfg)
        self.assertRaises(ValueError,cinematography.settings,'still',{},
                          self.intent('text',product=['still'],quality='Q4'))

    def test_build_lineage_and_stale_review(self):
        root=self.root
        save(root/'intent.json',self.intent('engineering',lock=['Panel']))
        recipe=dict(metres_per_unit=1,parts=[dict(name='Panel',kind='box',material='Marble',
                    params=dict(size=['@length',1,1]))])
        save(root/'assembly.json',recipe)
        doc=dict(intent='intent.json',assembly='assembly.json',datum='local Z',
                 sources={'D':dict(origin='design',note='Drawing 3')},
                 parameters={'length':dict(value=1000,unit='mm',source='D')},
                 checks={'width':dict(span=['Panel'],axis='x',target='length',tolerance=.001,source='D')})
        save(root/'p.json',doc)
        result=api.produce(root/'p.json',root/'v1')
        self.assertEqual(result['stage'],'awaiting_review')
        self.assertFalse(result['delivery_allowed'])
        self.assertTrue(result['measurements']['width']['passed'])
        doc['parameters']['length']['value']=900
        doc['changes']='edit'
        save(root/'edit.json',doc)
        changed=api.produce(root/'edit.json',root/'v2',previous=root/'v1')
        self.assertIn('Locked geometry changed: Panel',changed['blockers'])
        self.assertRaises(ValueError,production.approval,root/'v2',root/'v1/review.json',
                          read(root/'intent.json'),dict(scene_sha256=changed['scene_sha256']),{})
        save(root/'art-intent.json',self.intent('text'))
        save(root/'art.json',dict(intent='art-intent.json',master='v1',changes='lighting only'))
        mixed=api.produce(root/'art.json',root/'v3')
        self.assertEqual(mixed['scene_sha256'],result['scene_sha256'])
        self.assertNotEqual(mixed['id'],result['id'])
        (root/'assembly.json').write_text('{}')
        self.assertRaises(ValueError,production._link,root/'v1')

    @skipUnless(os.environ.get('TULIGO_TEST_GPU')=='1','native Vulkan integration')
    def test_film_families_produce_closed_measured_models(self):
        from tuligo.engine import atelier
        for kind in ('planter','sofa'):
            d=self.root/kind
            doc=authoring.example('film-'+kind)
            values={k:v['value'] for k,v in doc['parameters'].items()}
            recipe=atelier.collection(kind,values)
            api.forge(recipe,d,verify=True)
            scene=d/'model-0000.glb'
            qa=api.validate(scene)
            self.assertTrue(qa['passed'])
            self.assertEqual(qa['geometry']['stats']['open_or_nonmanifold'],0)
            measured=production_checks.measure(scene,doc['checks'],values)
            self.assertFalse(measured['failed'])
            self.assertEqual(set(measured['geometry']),set(recipe['parts']))
            if kind=='sofa':
                from tuligo.engine.glb import read_glb
                nodes,_=read_glb(scene)
                for name,(triangles,_) in nodes.items():
                    if name.endswith('Leg'):
                        footprint={tuple(p) for p in triangles.reshape(-1,3) if abs(p[2])<1e-6}
                        self.assertGreaterEqual(len(footprint),64)
                scan=api.scan(scene,report=d/'assembly.json',budget=20000000)
                self.assertTrue(scan['complete'])
                findings=read(d/'assembly.json')['issues']
                crossings=[set(f['nodes']) for f in findings if f['code']=='CROSSING']
                for side in ('Left','Right'):
                    self.assertNotIn({side+'SeatThread',side+'BackWelt'},crossings)
                    self.assertIn({side+'Seat',side+'SeatWelt'},crossings)

    @skipUnless(os.environ.get('TULIGO_TEST_GPU')=='1','native Vulkan integration')
    def test_native_production(self):
        for key,branch in [('tank','engineering'),('sofa','text'),('planter','text')]:
            d=self.root/key
            d.mkdir()
            save(d/'intent.json',self.intent(branch))
            save(d/'model.json',authoring.example(key))
            result=api.produce(d/'model.json',d/'run',verify=True)
            self.assertFalse(result['blockers'])
            self.assertTrue(result['build']['verified'])
            self.assertTrue(result['review_required'])

    @skipUnless(os.environ.get('TULIGO_TEST_GPU')=='1','native Vulkan integration')
    def test_filter_evidence_and_incremental_undo(self):
        d=self.root
        save(d/'intent.json',self.intent('text',product=['still'],quality='Q4',style='photo'))
        doc=authoring.example('planter')
        doc['still']=dict(width=192,height=128,spp=8,crop=[60,25,125,98])
        save(d/'p.json',doc)
        api.produce(d/'p.json',d/'a')
        record=read(d/'a/production.json')['record']
        measures=record['media']['still']['checkpoints']['0']
        self.assertIn('filter_change',measures)
        self.assertNotEqual(measures['before']['image_sha256'],measures['after']['image_sha256'])
        self.assertIn('still/before-000000.png',record['files'])
        self.assertIn('still/after-000000.png',record['files'])
        doc['changes']='Taller pot'
        doc['parameters']['height']['value']=.228
        save(d/'p2.json',doc)
        edited=api.produce(d/'p2.json',d/'b',previous=d/'a',verify=True)
        self.assertEqual(edited['build']['materials_baked'],[])
        self.assertEqual(edited['build']['parts_rebuilt'],['Pot'])
        doc['changes']='Restore design'
        doc['parameters']['height']['value']=.205
        save(d/'p3.json',doc)
        restored=api.produce(d/'p3.json',d/'c',previous=d/'b')
        self.assertEqual(restored['scene_sha256'],record['files']['model.glb'])
        self.assertNotEqual(restored['id'],read(d/'a/production.json')['id'])
