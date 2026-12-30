"""Synthetic shots test routing and revision checks only, never visual quality."""
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch
from zipfile import ZipFile

from PIL import Image

from tuligo import api
from tuligo.engine import cinematography, production_checks
from tuligo.engine.camera import read, save
from tuligo.engine.intent import load


def fixture_trace(scene,root,*,width,shot,**kwargs):
    pixels=Image.new('RGB',(width,width),'gray')
    pixels.putpixel((1,1),(int(shot['eye_m'][0]),12,34))
    path=root.with_suffix('.png')
    pixels.save(path)
    return dict(image=path)


def view(distance):
    return dict(focus='石材',details_mm={'接缝':5},render=dict(
        width=128,height=128,crop=[8,8,80,80],
        shot=dict(eye_m=[distance,0,1],target_m=[0,0,1],sensor_mm=36,lens_mm=36)))


class CinematicTests(TestCase):
    def setUp(self):
        work=TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root=r=Path(work.name)
        self.brief=api.intent('从史料电影化重建外滩，特写',production=True,product=['model'],
                              output=r/'intent.json')
        self.doc=dict(intent='intent.json',assembly='assembly.json',period='1930年代',
                      sources=dict(pier=dict(origin='inferred',note='依照同期照片的门高推定柱础比例')),
                      visual=dict(context=view(16),detail=view(2)))
        save(r/'assembly.json',dict(metres_per_unit=1,parts=[
            dict(name='Pier',kind='box',params=dict(size=[1,1,1]),material='Marble')]))

    def test_goal_before_metadata(self):
        first=api.intent('复原一座老车站',production=True,output=self.root/'ask.json')
        self.assertEqual(first['next_question']['field'],'goal')
        second=api.intent(from_file=self.root/'ask.json',goal='cinematic')
        self.assertEqual(second['next_question']['field'],'view')
        self.assertEqual(second['selected']['style'],'photo')
        explicit=api.intent('电影化的重建，远景推到玻璃特写',production=True,
                            branch='history',product=['model'])
        self.assertEqual(explicit['selected']['view'],'macro')
        self.assertEqual(explicit['selected']['style'],'photo')
        self.assertEqual(api.intent('电影化重建但按图纸',branch='history',level='FILM')
                         ['next_question']['field'],'goal')
        self.assertEqual(self.brief['production']['branch'],'history')
        self.assertEqual(self.brief['selected']['level'],'FILM')
        self.assertFalse(self.brief['review_required'])
        self.assertEqual(load(self.brief),self.brief)
        with self.assertRaises(ValueError):
            api.intent('test',goal='cinematic',level='L5')
        with self.assertRaises(ValueError):
            api.intent('test',goal='cinematic',route='precision')
        legacy=api.intent('test',branch='history',level='L4',view='macro',use='display',priority='fast',
                          style='photo',product=['model'])
        self.assertEqual(legacy['production']['route'],'precision')
        self.assertIn('Declare independently sourced measurements',
                      production_checks.inputs(self.doc,self.root,legacy)['blockers'])

    def test_pre_model_plan_and_locks(self):
        r=self.root
        plan=dict(intent='intent.json',visual=self.doc['visual'])
        save(r/'shots.json',plan)
        budget=api.pipeline(r/'shots.json')
        self.assertEqual(budget['stage'],'shot_plan')
        self.assertAlmostEqual(budget['visual']['detail']['details_px']['接缝'],.32)
        self.assertFalse(budget['blockers'])
        plan['visual']['detail']=view(16)
        save(r/'duplicate.json',plan)
        self.assertTrue(api.pipeline(r/'duplicate.json')['blockers'])
        self.doc['sources']['pier']['critical']=True
        self.assertIn('Unresolved critical inference: pier',
                      production_checks.inputs(self.doc,r,self.brief)['blockers'])
        self.doc.update(sources={'lock':dict(origin='design',note='locked width')},
                        checks={'width':dict(span=['Pier'],axis='x',expected=2,source='lock',tolerance=.001)})
        save(r/'plan.json',self.doc)
        result=api.pipeline(r/'plan.json',r/'failed')
        self.assertIn('Measurement outside tolerance: width',result['blockers'])
        self.assertFalse(result['media'])

    def test_reuse_shot_and_preserve_requested_product(self):
        self._deliver_views(False)

    def test_independent_exposure_keeps_other_views_and_original_art(self):
        r=self.root
        self.doc['art']='art.json'
        save(r/'art.json',dict(exposure=.65,contrast=1.1))
        self.doc['visual']['detail']['lighting']=dict(exposure=1.2)
        save(r/'looks.json',self.doc)
        with patch.object(cinematography,'trace',side_effect=fixture_trace) as trace:
            api.pipeline(r/'looks.json',r/'with-looks')
        looks={call.kwargs['shot']['eye_m'][0]:read(call.kwargs['art']) for call in trace.call_args_list}
        self.assertEqual(looks[16],dict(exposure=.65,contrast=1.1))
        self.assertEqual(looks[2],dict(exposure=1.2,contrast=1.1))
        self.doc['visual']['detail']['lighting']=dict(exposure=-1)
        save(r/'invalid-look.json',self.doc)
        with self.assertRaisesRegex(ValueError,'positive exposure'):
            api.pipeline(r/'invalid-look.json')

    def test_additional_still_needs_explicit_request(self):
        self.doc['visual']['detail']['deliver']=True
        save(self.root/'no-still.json',self.doc)
        with self.assertRaisesRegex(ValueError,'Additional stills'):
            api.pipeline(self.root/'no-still.json',self.root/'blocked')
        self._deliver_views(True)

    def _deliver_views(self,additional):
        r=self.root
        brief=r/'still.json'
        api.intent('外滩',goal='cinematic',level='FILM',branch='history',view='near',
                   style='realistic',product=['still'],quality='Q3',output=brief)
        self.doc['intent']=brief.name
        context=self.doc['visual']['context']
        self.doc['still']=context.pop('render')
        context['use_still']=True
        save(r/'plan.json',self.doc)
        with patch.object(cinematography,'trace',side_effect=fixture_trace) as trace:
            result=api.pipeline(r/'plan.json',r/'rev')
            self.assertEqual(trace.call_count,2)
        self.assertEqual(set(result['media']),{'still','film-detail'})
        notes=read(r/'rev/review.json')
        for key,item in notes['items'].items():
            item.update(status='pass',note='fixture '+key)
        save(r/'ok.json',notes)
        decision=api.deliver(r/'rev',r/'ok.json',intent=brief,output=r/'sample.zip')
        self.assertEqual(decision['approved_products'],['still'])
        with ZipFile(r/'sample.zip') as z:
            self.assertNotIn('model.glb',z.namelist())
            self.assertIn('still/000000.png',z.namelist())
            self.assertEqual('film-detail/000000.png' in z.namelist(),additional)

    def test_film_approval_does_not_invent_measured_values(self):
        brief=api.intent('test',goal='cinematic',branch='history',view='macro',
                         product=['model'],lock=['width'])
        self.doc['parameters']=dict(width=dict(value=1,unit='m',source='pier'))
        checks=production_checks.inputs(self.doc,self.root,brief)
        self.assertTrue(any('locked dimension' in x for x in checks['blockers']))
        self.doc['checks']=dict(width=dict(span=['Pier'],axis='x',target='width',
                                           source='pier',tolerance=.001))
        checks=production_checks.inputs(self.doc,self.root,brief)
        self.assertIn('Unconfirmed measurement source: width',checks['blockers'])

    def test_unreviewed_and_revised_shots_cannot_ship(self):
        r=self.root
        save(r/'plan.json',self.doc)
        with patch.object(cinematography,'trace',side_effect=fixture_trace) as trace:
            built=api.pipeline(r/'plan.json',r/'rev')
            self.assertEqual(trace.call_count,2)
        self.assertFalse(built['blockers'])
        self.assertEqual(built['measurements'],{})
        def deliver(note,**options):
            return api.deliver(r/'rev',r/note,intent=r/'intent.json',**options)
        self.assertFalse(deliver('rev/review.json',check=True)['delivery_allowed'])
        notes=read(r/'rev/review.json')
        for key,item in notes['items'].items():
            item.update(status='pass',note='fixture '+key)
        save(r/'synthetic.json',notes)
        key=next(k for k in notes['items'] if k.startswith('detail ·'))
        notes['items'][key].update(status='revise',note='塑料感')
        save(r/'revise.json',notes)
        result=deliver('revise.json',output=r/'not-allowed.zip')
        self.assertFalse(result['delivered'])
        self.assertFalse((r/'not-allowed.zip').exists())
        self.assertIn('塑料感',result['blockers'][0])
        published=deliver('synthetic.json',output=r/'test.zip')
        self.assertEqual(published['approved_level'],'FILM')
        with ZipFile(r/'test.zip') as z:
            self.assertIn('model.glb',z.namelist())
            self.assertNotIn('film-context/000000.png',z.namelist())
        (r/'rev/film-detail/000000.png').write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError,'Changed production file'):
            deliver('synthetic.json',check=True)
