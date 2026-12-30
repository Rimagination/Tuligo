"""Portable host, style and revision checks. Synthetic images only check the protocol."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from PIL import Image
from tuligo import api, cli
from tuligo.engine import cinematography, production
from tuligo.engine.camera import read,save
from tuligo.engine.intent import load


class DirectionTests(TestCase):
    def setUp(self):
        temp=TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root=Path(temp.name)
        self.intent=self.root/'intent.json'

    def brief(self,style=None,**kw):
        return api.intent('同一座山',goal='visual',level='L3',view='macro',
                          style=style,product=['model'],output=self.intent,**kw)

    def call(self,*argv,code=0):
        stream=StringIO()
        with redirect_stdout(stream):
            self.assertEqual(cli.main([*argv,'--json']),code)
        return json.loads(stream.getvalue())['result']

    def test_cli_cold_start_resume_and_plan(self):
        self.assertEqual(self.call('direct')['stage'],'choose')
        first=self.brief()
        self.assertEqual(first['next_question']['field'],'style')
        self.assertNotIn('style',first['selected'])
        ask=self.call('direct','--intent',str(self.intent),code=2)
        self.assertFalse(ask['delivery_allowed'])
        path=str(self.root/'next.json')
        self.call('intent','--from-file',str(self.intent),'--style','painted','--output',path)
        draft=self.root/'shots.json'
        plan=self.call('direct','--intent',path,'--span-m','8','--target-m','0','0','1',
                       '--detail-m','0','0','2','--output',str(draft))
        self.assertEqual(plan['stage'],'shot_plan')
        self.assertEqual(plan['target']['style'],'painted')
        self.assertEqual(api.pipeline(draft)['visual'],plan['visual'])
        self.assertFalse(plan['delivery_allowed'])
        self.assertEqual(plan['plan'],read(draft))
        self.assertFalse(plan['blockers'])

    def test_style_and_authority_are_independent(self):
        for style,term in [('cartoon','夸张'),('painted','留白'),('photo','倒影')]:
            b=api.intent('同一座山',goal='visual',style=style,level='FILM',
                         product=['model'],view='orbit')
            self.assertEqual(load(b),b)
            target=api.direct(intent=save_brief(self.root,style,b),span_m=8,
                              target_m=[0,0,1],detail_m=[0,0,1])
            self.assertIn(term,' '.join(target['target']['checks']))
            self.assertIn('reverse',target['visual'])
            self.assertFalse(target['blockers'])
        for options in [dict(level='L5'),dict(level='L4'),dict(route='precision'),dict(branch='engineering')]:
            with self.assertRaises(ValueError):
                api.intent('test',goal='visual',**options)
        self.assertEqual(self.brief('custom')['next_question']['field'],'direction')

    def test_closeup_grade_alone_does_not_lock_photography(self):
        b=api.intent('山水画',production=True,level='FILM',view='macro',product=['model'])
        self.assertEqual(b['production']['goal'],'visual')
        self.assertEqual(b['next_question']['field'],'style')
        self.assertNotIn('style',b['selected'])
        self.assertEqual(load(b),b)
        b=api.intent('电影化重建',style='cartoon',view='near',product=['model'])
        self.assertEqual(b['production']['goal'],'visual')
        self.assertEqual(b['selected']['style'],'cartoon')

    def test_reject_invalid_drafts(self):
        self.brief('photo')
        for span in [0,-1,float('nan')]:
            with self.assertRaises(ValueError):
                api.direct(intent=self.intent,span_m=span,target_m=[0,0,1],detail_m=[0,0,1])
        with self.assertRaises(FileExistsError):
            api.direct(intent=self.intent,span_m=8,target_m=[0,0,1],detail_m=[0,0,1],output=self.intent)
        self.assertEqual(load(self.intent)['selected']['style'],'photo')

    def test_revision_reuses_unchanged_views_but_no_approvals(self):
        self.brief('cartoon')
        root=self.root
        doc=api.direct(intent=self.intent,span_m=5,target_m=[0,0,1],detail_m=[0,0,1])['plan']
        doc.update(assembly='shape.json',sources={'form':dict(origin='design',note='shape study')})
        save(root/'shape.json',dict(metres_per_unit=1,parts=[
            dict(name='shape',kind='box',params=dict(size=[1,1,1]),material='Marble')]))
        def render(scene,folder,*,shot,**options):
            path=folder.with_suffix('.png')
            im=Image.new('RGB',(128,128),'gray')
            im.paste((int(-shot['eye_m'][1]*20),0,0),(1,1,40,40))
            im.save(path)
            return dict(image=path)
        for v in doc['visual'].values():
            v['render'].update(width=128,height=128,crop=[0,0,96,96])
        def run(name,previous=None,verify=False):
            save(root/(name+'.json'),doc)
            return api.pipeline(root/(name+'.json'),root/name,previous=previous,verify=verify)
        with patch.object(production,'_shot_dependencies',return_value='deps') as env, \
             patch.object(cinematography,'trace',side_effect=render) as trace:
            run('a')
            self.assertEqual(trace.call_count,2)
            doc['changes']='入口曝光'
            doc['visual']['detail']['lighting']={'exposure':.75}
            run('b',root/'a')
            self.assertEqual(trace.call_count,3)
            stats=read(root/'b/pipeline.json')['outcome']
            self.assertEqual(stats['film-context']['state'],'reused')
            self.assertEqual(stats['film-detail']['state'],'built')
            notes=read(root/'b/review.json')['items']
            self.assertTrue(all(v['status']=='pending' for v in notes.values()))
            self.assertIn('夸张',' '.join(notes))
            self.assertNotIn('真实参考',' '.join(notes))
            self.assertFalse(api.deliver(root/'b',root/'b/review.json',intent=self.intent,
                                         check=True)['delivery_allowed'])
            doc['visual']['detail']['render']['crop']=[0,0,77,83]
            run('c',root/'b')
            self.assertEqual(trace.call_count,4)
            env.return_value='different'
            run('d',root/'c')
            self.assertEqual(trace.call_count,6)
            run('e',root/'d',True)
            self.assertEqual(trace.call_count,8)
            (root/'e/film-context/000000.png').write_bytes(b'changed')
            with self.assertRaisesRegex(ValueError,'Changed production file'):
                run('f',root/'e')


def save_brief(root,name,brief):
    path=root/(name+'.json')
    save(path,brief)
    return path
