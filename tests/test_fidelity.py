"""Independent drawing coordinates. No GPU or external reviewer required."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image, ImageDraw

from tuligo import api, cli
from tuligo.engine.camera import read, save
from tuligo.engine.plan import example
from tuligo.engine.quality import fingerprint


class FidelityTests(unittest.TestCase):
    def setUp(self):
        tmp=TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.plan=self.root/'plan.json'
        self.config=example()
        self.recipe=dict(metres_per_unit=1,parts=[
            dict(name='Panel',kind='box',material='Marble',state='derived',source='sheet A',
                 params=dict(size=[.6,1,1]))])

    def invoke(self,*args):
        with redirect_stdout(StringIO()) as stdout:
            code=cli.main([*map(str,args),'--json'])
        reply=json.loads(stdout.getvalue())
        self.assertEqual(reply['ok'],code==0)
        return code,reply

    def reference(self,points=None,depth=4.5,side=False,origin=None):
        # 400 px focal length. At 4 m, a 1 m edge spans 100 px.
        name='side' if side else 'front'
        shot=dict(eye_m=[depth,0,.5] if side else [0,-depth,.5],target_m=[0,0,.5],
                  sensor_mm=36,lens_mm=72,height_ratio=1.)
        img=Image.new('RGB',(200,200),'white')
        draw=ImageDraw.Draw(img)
        if points:
            draw.polygon(points,fill='black')
        else:
            draw.rectangle((50,50,150,150),fill='gray' if side else 'black')
        photo=self.root/(name+'.png')
        img.save(photo)
        api.reference(photo,self.root/(name+'-ref'),shot=shot,source='sheet A '+name,origin=origin)

    def test_static_glb_repair_preserves_evidence_and_never_self_approves(self):
        self.reference(origin='documented')
        self.reference(side=True,origin='documented')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        self.config['features']={'edge':dict(source='drawing',rules=['dimensions'],regions=[['front','top']])}
        api.intent('test panel',use='display',view='orbit',level='L4',style='realistic',
                   priority='balanced',focus=['edge'],output=self.root/'intent.json')
        self.config['intent']='intent.json'
        save(self.plan,self.config)
        scene=self.root/'panel.glb'
        api.model(self.recipe,scene)
        hashes=[fingerprint(p) for p in (scene,self.plan,self.root/'front-ref/mask.png')]
        control=dict(id='width',pattern='Panel',axis='x',op='scale',pivot=0,view='front',
                     min=.8,max=1/.6,step=1/.6-1,source='sheet A, 1 m width')
        folder=self.root/'revised'
        with patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
            status=api.improve(self.plan,scene,folder,controls=dict(geometry=[control],
                detail=[dict(pattern='Panel',min_triangles=18)]))
        self.assertEqual(status['requested_level'],'L4')
        self.assertEqual(status['moves'],1)
        self.assertFalse(status['geometry_blockers'])
        self.assertIn('LOW_DETAIL/Panel',status['detail_blockers'])
        self.assertFalse(read(folder/'initial-check.json')['delivery_allowed'])
        self.assertFalse(list(folder.glob('*.zip')))
        self.assertEqual(hashes,[fingerprint(p) for p in (scene,self.plan,self.root/'front-ref/mask.png')])
        self.assertGreater(status['views'][0]['iou'],status['views'][0]['initial_iou'])
        history=read(folder/'history.json')
        self.assertEqual(history['scene_sha256'],fingerprint(folder/'model.glb'))
        self.assertEqual(history['stop'],'within_tolerances')
        (folder/'diagnosis.json').write_text('{}')
        with self.assertRaisesRegex(ValueError,'evidence changed'):
            api.deliver(folder,folder/'observations.json',intent=self.root/'intent.json',check=True)
        for invalid in (dict(control,view='rear'),dict(control,source=''),dict(control,min=-1)):
            with self.assertRaises(ValueError):
                api.improve(self.plan,scene,self.root/('invalid'+str(len(list(self.root.iterdir())))),
                            controls=dict(geometry=[invalid]))

    def test_film_design_views_do_not_substitute_for_historical_evidence(self):
        self.reference(origin='documented')
        self.reference(side=True,origin='generated')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        self.config['features']={'外廓':dict(source='sheet A',regions=[['front','top']])}
        for level in ('L4','L5','FILM'):
            plan=self.root/(level+'.json')
            self.config['intent']=api.intent('建筑展示',level=level)
            save(plan,self.config)
            result=api.reconstruct(plan,check=True)
            if level=='FILM':
                self.assertEqual((result['stage'],result['target']),('planned','final'))
                self.assertEqual(result['intent']['film']['origins']['side'],'generated')
                self.assertRaises(ValueError,api.reconstruct,plan,check=True,target='detailed')
            else:
                self.assertEqual(result['stage'],'blocked')
                self.assertIn('Design references cannot verify '+level,str(result['blockers']))
        self.assertRaises(ValueError,api.reference,self.root/'side.png',self.root/'bad',origin='invalid')
        code,_=self.invoke('reference',self.root/'front.png',self.root/'design','--origin','concept')
        self.assertEqual(code,0)
        self.assertEqual(read(self.root/'design/reference.json')['origin'],'concept')

    def test_film_acceptance_requires_design_review(self):
        self.reference(origin='concept')
        self.reference(side=True,origin='generated')
        self.config['intent']=api.intent('电影级建模，自由旋转')
        self.config['features']={'外廓':dict(source='design',regions=[['front','top']])}
        one=self.root/'one.json'
        save(one,self.config)
        self.assertEqual(api.reconstruct(one,check=True)['stage'],'blocked')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        save(self.plan,self.config)
        out=self.root/'film'
        with patch('tuligo.engine.reconstruction.trace',self.fake_trace), \
             patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
            result=api.reconstruct(self.plan,out,recipe=self.recipe)
        self.assertTrue(result['rendered'])
        notes=read(out/'observations.json')
        for view in notes['views'].values():
            for item in view['facets'].values():
                item.update(status='pass',note='Verified test drawing')
        notes['features']['外廓'].update(status='pass',note='Silhouette checked')
        self.assertNotEqual(api.accept(out,notes,out/'pending.json')['stage'],'final')
        for item in notes['film'].values():
            item.update(status='pass',note='Checked synthetic fixture against the design')
        approved=api.accept(out,notes,out/'approved.json')
        self.assertEqual(approved['stage'],'final')
        self.assertIn('不认证历史',approved['scope'])
        notes['film']['侧背面与完整环绕']['status']='revise'
        self.assertEqual(api.accept(out,notes,out/'revise.json')['stage'],'draft')

    def test_evidence_before_model_and_no_empty_contract(self):
        save(self.plan,self.config)
        out=self.root/'blocked'
        code,reply=self.invoke('reconstruct',self.plan,out,'--recipe','missing.json','--target','final')
        self.assertEqual(code,2)
        self.assertEqual(reply['result']['stage'],'blocked')
        self.assertFalse(out.exists())
        self.reference()
        result=api.reconstruct(self.plan,check=True)
        self.assertEqual(result['views'][0]['regions']['top']['profile_px'],[50]*80)
        self.config['contract']['rules'].pop()
        self.config['analysis']['assembly']=''
        save(self.root/'incomplete.json',self.config)
        self.assertEqual(len(api.reconstruct(self.root/'incomplete.json',check=True)['blockers']),2)
        (self.root/'front-ref/mask.png').write_bytes(b'changed')
        self.assertEqual(self.invoke('reconstruct',self.plan,'--check')[0],2)

    def test_structural_union_and_void(self):
        scene=self.root/'assembly.glb'
        parts=[dict(name=name,kind='box',material='Marble',origin=[x,0,0],params=dict(size=[.4,.2,1]))
               for name,x in [('A',-.3),('B',.3)]]
        api.model(dict(metres_per_unit=1,parts=parts),scene)
        surface=dict(self.config['contract']['rules'][1],pattern='A|B',cells=[10,6])
        opening=dict(surface,id='clear',origin_m=[-.09,-1,.02],u_m=[.18,0,0],expected=False)
        gap=dict(opening,id='unknown',pattern='NoSuchPart')
        rules=dict(metres_per_unit=1,rules=[surface,opening,gap])
        save(self.root/'rules.json',rules)
        code,_=self.invoke('inspect',scene,self.root/'rules.json',self.root/'audit.json')
        self.assertEqual(code,2)
        audit=read(self.root/'audit.json')
        self.assertEqual(audit['summary']['coverage']['group_only'],2)
        self.assertEqual(audit['summary']['coverage']['geometry'],0)
        items=audit['rules']
        self.assertEqual([r['state'] for r in items],['mismatch','match','unmeasured'])
        self.assertEqual(items[0]['mismatches'],12)
        self.assertEqual(items[0]['failed_cells'][0],[4,0])

    def test_nested_curve_despite_high_iou(self):
        # An independent profile through seven stations. Only the centre height is off.
        self.reference([(50,150),(50,75),(70,64),(90,61),(100,60),(110,61),(130,64),(150,75),(150,150)],4)
        xs=[-.5,-.3,-.1,0,.1,.3,.5]
        upper=[[x,0,z] for x,z in zip(xs,[.75,.86,.89,.82,.89,.86,.75])]
        self.recipe['parts'][0].update(kind='surface',params=dict(grid=[[[x,0,0] for x in xs],upper]))
        self.config['contract']['rules'][0]['xyz_m']=[1,None,None]
        self.config['contract']['rules'][1].update(v_m=[0,0,.6])
        self.config['adjust'][0].update(path=['params','grid',1,3,2],step=.04)
        view=self.config['views'][0]
        view.update(min_iou=.96,regions=[dict(id='crown',edge='top',box_xyxy=[65,40,135,85],max_error_px=1)])
        save(self.plan,self.config)
        a,b=self.root/'v1',self.root/'v2'
        draft=api.reconstruct(self.plan,a,recipe=self.recipe,rounds=0)
        self.assertEqual(draft['geometry_blockers'],['region/front/crown'])
        self.assertGreater(draft['views'][0]['iou'],.96)
        result=api.reconstruct(self.plan,b,recipe=self.recipe,previous=a)
        self.assertEqual(result['stage'],'calibrated')
        self.assertEqual(result['moves'],2)
        history=read(b/'history.json')
        self.assertLessEqual(history['selected']['views']['front']['regions'][0]['max_error_px'],1)
        self.assertGreater(result['views'][0]['iou_delta'],0)
        self.assertEqual(upper[3][2],.82)
        self.assertRaises(ValueError,api.compare,b/'model.glb',self.root/'front-ref',self.root/'change',
                          previous=b/'view-1',regions=[])

    def test_no_approval_with_missing_part_or_single_view(self):
        self.reference()
        self.config['contract']['coverage'].append(dict(pattern='Clip',require=['size']))
        save(self.plan,self.config)
        scene=self.root/'model.glb'
        self.recipe['parts'][0]['params']['size'][0]=1
        api.model(self.recipe,scene)
        code,reply=self.invoke('reconstruct',self.plan,self.root/'v1','--scene',scene)
        self.assertEqual(code,2)
        self.assertIn('coverage/Clip',reply['result']['blockers'])
        self.config['contract']['coverage'].pop()
        file=self.root/'single.json'
        save(file,self.config)
        single=api.reconstruct(file,self.root/'one',scene=scene,target='final')
        self.assertEqual(single['stage'],'calibrated')
        self.assertTrue(single['review_required'])
        self.assertFalse(single['rendered'])
        self.assertRaises(ValueError,api.reconstruct,file,self.root/'next',scene=scene,previous=self.root/'v1')

    def test_separate_detail_projections_need_an_overall_reference(self):
        from types import SimpleNamespace
        from tuligo.engine.release import _connected_views
        nodes={'A':{},'B':{},'C':{}}
        def scoped(pattern):
            return SimpleNamespace(projection=dict(include=pattern))
        separate=[scoped('A'),scoped('B|C')]
        self.assertFalse(_connected_views(separate,nodes))
        self.assertTrue(_connected_views([*separate,scoped('A|B')],nodes))
        self.assertTrue(_connected_views([*separate,SimpleNamespace(projection=None)],nodes))

    def test_intent_binds_checks_and_observations(self):
        self.reference()
        self.reference(side=True)
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        brief=self.root/'intent.json'
        api.intent('高精度还原，白模',focus=['边缘弧度'],output=brief)
        self.config['intent']='intent.json'
        save(self.plan,self.config)
        self.assertEqual(api.reconstruct(self.plan,check=True)['stage'],'blocked')
        self.config['features']={'边缘弧度':dict(source='sheet A',regions=[['front','face']])}
        save(self.root/'missing.json',self.config)
        self.assertIn('edge profile',str(api.reconstruct(self.root/'missing.json',check=True)['blockers']))
        self.config['features']['边缘弧度']['regions']=[['front','top']]
        plan=self.root/'bound.json'
        save(plan,self.config)
        self.assertRaises(ValueError,api.reconstruct,plan,check=True,target='calibrated')
        out=self.root/'bound'
        with patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
            result=api.reconstruct(plan,out,recipe=self.recipe)
        self.assertEqual(result['target'],'detailed')
        self.assertEqual(result['stage'],'calibrated')
        self.assertFalse(result['rendered'])
        notes=read(out/'observations.json')
        for view in notes['views'].values():
            for key in ('shape','structure','detail'):
                view['facets'][key].update(status='pass',note=key+' verified against sheet A')
        self.assertTrue(api.accept(out,notes,out/'pending.json')['review_required'])
        notes['features']['边缘弧度'].update(status='pass',note='Top edge lies within one pixel')
        accepted=api.accept(out,notes,out/'accepted.json')
        self.assertEqual(accepted['stage'],'detailed')
        self.assertFalse(accepted['review_required'])
        brief.write_text(json.dumps(api.intent('L4 白模，质量优先',focus=['边缘弧度'])),encoding='utf8')
        self.assertRaises(ValueError,api.accept,out,notes,out/'changed.json')

    def test_survey_and_minimum_target(self):
        self.reference()
        self.reference(side=True)
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        self.config.update(intent=api.intent('L5 写实'),features={'外廓':dict(
            source='sheet',rules=['dimensions'],regions=[['front','top']])})
        save(self.plan,self.config)
        self.assertEqual(api.reconstruct(self.plan,check=True)['stage'],'blocked')
        self.config['survey']=dict(document='sheet.txt',datum='corner A',rules=['dimensions'])
        file=self.root/'survey.json'
        save(file,self.config)
        self.assertEqual(api.reconstruct(file,check=True)['stage'],'blocked')
        doc=self.root/'sheet.txt'
        doc.write_text('test dimensions 1 m')
        check=api.reconstruct(file,check=True)
        self.assertEqual((check['stage'],check['target']),('planned','final'))
        self.assertRaises(ValueError,api.reconstruct,file,check=True,target='detailed')
        doc.write_text('modified')
        self.assertNotEqual(api.reconstruct(file,check=True)['plan_id'],check['plan_id'])

    @staticmethod
    def fake_trace(path,folder,**kwargs):
        # Exercise the review protocol without Node or Vulkan.
        image=folder/'rounds/frame1.png'
        image.parent.mkdir(parents=True)
        Image.new('RGB',(200,200),'gray').save(image)
        save(folder/'art.json',{})
        return dict(image=image,image_sha256=fingerprint(image),scene_sha256=fingerprint(path),warnings=[])

    def test_closeup_does_not_replace_a_view_and_requires_its_own_review(self):
        from zipfile import ZipFile
        self.reference(origin='generated')
        brief=self.root/'brief.json'
        api.intent('test product',use='product',view='macro',level='FILM',style='photo',
                   priority='quality',focus=['edge'],output=brief)
        save(self.root/'close.json',dict(eye_m=[0,-2,.5],target_m=[0,0,.5],height_ratio=1))
        self.config.update(intent=brief.name,features={'edge':dict(source='sheet',rules=['dimensions'],
                           regions=[['front','top']])},photographs=[dict(id='macro',shot='close.json',width=200,
                           purpose='surface inspection',design='front.png',source='fixture')])
        save(self.root/'single.json',self.config)
        self.assertFalse(api.reconstruct(self.root/'single.json',check=True)['multiple_directions'])
        self.reference(side=True,origin='generated')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        save(self.plan,self.config)
        save(self.root/'recipe.json',self.recipe)
        out=self.root/'revision'
        def photo(path,folder,**kw):
            result=self.fake_trace(path,folder)
            save(folder/'shot.json',kw['shot'])
            return result
        with patch('tuligo.engine.reconstruction.trace',self.fake_trace), \
             patch('tuligo.engine.camera.trace',photo), \
             patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
            api.reconstruct(self.plan,out,recipe=self.root/'recipe.json',render=True)
        notes=read(out/'observations.json')
        for group in [notes['features'],notes['findings'],notes['requirements'],notes['film'],
                      *(v['facets'] for v in notes['views'].values())]:
            for name,item in group.items():
                item.update(status='pass',note='Fixture '+name)
        check=api.deliver(out,notes,intent=brief,check=True)
        self.assertFalse(check['delivery_allowed'])
        self.assertTrue(any(b.startswith('Review photograph macro') for b in check['blockers']))
        notes['photographs']['macro'].update(status='pass',note='Uniform grey fixture')
        package=self.root/'photo.zip'
        self.assertTrue(api.deliver(out,notes,intent=brief,output=package)['delivered'])
        with ZipFile(package) as z:
            self.assertIn('photos/macro/rounds/frame1.png',z.namelist())
            self.assertEqual(z.read('photos/macro/design.png'),(self.root/'front.png').read_bytes())
        (out/'photos/macro/rounds/frame1.png').write_bytes(b'changed')
        self.assertRaises(ValueError,api.deliver,out,notes,intent=brief,check=True)

    def test_production_binds_real_models_media_and_reviews(self):
        """Synthetic observations exercise release policy only, never approve real work."""
        from zipfile import ZipFile
        from shutil import which
        if not (which('ffmpeg') and which('ffprobe') and which('cargo')):
            self.skipTest('needs local encoder and Rust preview')
        self.reference(origin='documented')
        self.reference(side=True,origin='documented')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        self.config['features']={'edge':dict(source='sheet',rules=['dimensions'],regions=[['front','top']])}
        self.config['adjust']=[]
        self.recipe['parts'][0]['params']['size']=[1,1,1]
        save(self.root/'assembly.json',self.recipe)
        for branch,level in [('engineering','L3'),('text','L3'),('replica','L4'),('history','L4'),
                             ('survey','L5'),('concept','FILM'),('sketch','L3')]:
            products=['still','video'] if branch=='text' else ['model']
            root=self.root/branch
            root.mkdir()
            brief=root/'intent.json'
            api.intent('unit panel',use='display',view='normal',level=level,style='clay',branch=branch,
                       priority='fast',product=products,quality='Q1' if 'still' in products else None,
                       focus=['edge'],output=brief)
            task=dict(intent='intent.json',assembly='../assembly.json',datum='corner',
                      sources={'sheet':dict(origin='design',note='1 m panel')},
                      checks={'x':dict(span=['Panel'],axis='x',source='sheet',expected=1,tolerance=.001)})
            self.config.pop('survey',None)
            if branch in ('replica','history','concept','sketch'):
                task['sources']['sheet'].update(origin='sketch' if branch=='sketch' else 'documented',
                                                file='../front.png')
                task['sources']['second']=dict(origin='documented',file='../side.png',note='Lateral view')
            if branch=='history':
                task['period']='synthetic period'
            if branch=='survey':
                (self.root/'survey.txt').write_text('Synthetic metre panel')
                task['sources']['sheet'].update(origin='survey',file='../survey.txt')
                self.config['survey']=dict(document='survey.txt',datum='corner',rules=['dimensions'])
            if 'still' in products:
                task.update(still=dict(width=128,height=96),
                            video=dict(width=128,height=96,fps=6,keyframes=[
                                dict(frame=0,azimuth=-90),dict(frame=2,azimuth=-45)]))
            self.config['intent']=branch+'/intent.json'
            plan=self.root/(branch+'.json')
            save(plan,self.config)
            task['reconstruction']='../'+plan.name
            save(root/'task.json',task)
            run=root/'build'
            with patch('tuligo.engine.reconstruction.trace',self.fake_trace):
                result=api.produce(root/'task.json',run)
            self.assertFalse(result['blockers'])
            rev=run/'revision'
            notes=read(rev/'observations.json')
            for group in (notes['features'],notes['findings'],notes['requirements'],notes.get('film',{}),
                          *(v['facets'] for v in notes['views'].values())):
                for name,item in group.items():
                    item.update(status='pass',note='Synthetic assertion '+name)
            self.assertFalse(api.deliver(rev,notes,intent=brief,check=True)['delivery_allowed'])
            review=read(run/'review.json')
            kwargs=dict(intent=brief,production=run,review=review)
            self.assertFalse(api.deliver(rev,notes,check=True,**kwargs)['delivery_allowed'])
            for name,item in review['items'].items():
                item.update(status='pass',note='Fixture only '+name)
            verdict=api.deliver(rev,notes,check=True,**kwargs)
            self.assertTrue(verdict['delivery_allowed'],verdict)
            package=root/'output.zip'
            self.assertTrue(api.deliver(rev,notes,output=package,**kwargs)['delivered'])
            with ZipFile(package) as z:
                self.assertEqual('model.glb' in z.namelist(),'model' in products)
                self.assertEqual('video/clip.mp4' in z.namelist(),'video' in products)
                self.assertEqual('still/000000.png' in z.namelist(),'still' in products)
            if 'video' in products:
                task['changes']='Retain camera path. Enable temporal filtering.'
                task['video']['temporal']=True
                save(root/'edited.json',task)
                api.produce(root/'edited.json',root/'edit',previous=run)
                record=read(root/'edit/production.json')['record']
                self.assertEqual(record['media']['video']['reused_frames'],[0,1,2])
                self.assertTrue(record['media']['video']['temporal'])
                self.assertNotEqual(read(root/'edit/review.json')['id'],review['id'])
                (run/'video/clip.mp4').write_bytes(b'replaced')
                with self.assertRaisesRegex(ValueError,'Changed production file'):
                    api.deliver(rev,notes,check=True,**kwargs)

    def test_release_binds_all_six_levels_and_never_publishes_drafts(self):
        from zipfile import ZipFile
        from copy import deepcopy
        self.reference(origin='documented')
        self.reference(side=True,origin='documented')
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        self.config['features']={'edge':dict(source='sheet',rules=['dimensions'],regions=[['front','top']])}
        save(self.root/'recipe.json',self.recipe)
        for level in ('L1','L2','L3','L4','L5','FILM'):
            with self.subTest(level=level):
                brief=self.root/(level+'-intent.json')
                api.intent('display a test panel',use='display',view='normal',level=level,style='clay',
                           priority='fast',focus=['edge'],output=brief)
                self.config['intent']=brief.name
                if level=='L5':
                    (self.root/'survey.txt').write_text('fixture, unit panel')
                    self.config['survey']=dict(document='survey.txt',datum='corner',rules=['dimensions'])
                else:
                    self.config.pop('survey',None)
                plan=self.root/(level+'.json')
                save(plan,self.config)
                out=self.root/level
                with patch('tuligo.engine.reconstruction.trace',self.fake_trace), \
                     patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
                    api.reconstruct(plan,out,recipe=self.root/'recipe.json',
                                    target='final' if level in ('L4','L5','FILM') else None)
                notes=read(out/'observations.json')
                package=self.root/(level+'.zip')
                code,reply=self.invoke('deliver',out,out/'observations.json','--intent',brief,'--output',package)
                self.assertEqual(code,2,reply)
                self.assertFalse(package.exists())
                self.assertIsNone(reply['result']['approved_level'])
                for group in [notes['features'],notes['findings'],notes['requirements'],
                              notes.get('film',{}),*(v['facets'] for v in notes['views'].values())]:
                    for name,item in group.items():
                        item.update(status='pass',note='Fixture drawing, reviewed '+name)
                wrong=api.intent('different request',level='L1')
                self.assertFalse(api.deliver(out,notes,intent=wrong,check=True)['delivery_allowed'])
                self.assertFalse(api.deliver(out,notes,intent=brief,model=plan,check=True)['delivery_allowed'])
                rejected=deepcopy(notes)
                rejected['features']['edge'].update(status='revise',note='edge missing')
                self.assertFalse(api.deliver(out,rejected,intent=brief,output=package)['delivered'])
                self.assertFalse(package.exists())
                missing=deepcopy(notes)
                missing['requirements'].popitem()
                self.assertFalse(api.deliver(out,missing,intent=brief,output=package)['delivery_allowed'])
                unchecked=deepcopy(notes)
                unchecked['views']['front']['facets']['shape']['status']='pending'
                self.assertFalse(api.deliver(out,unchecked,intent=brief,check=True)['delivery_allowed'])
                if level=='L4':
                    with patch('tuligo.engine.release.basis', return_value=(None,np.eye(3))):
                        narrow=api.deliver(out,notes,intent=brief,check=True)
                    self.assertFalse(narrow['delivery_allowed'])
                    self.assertIn('transverse',str(narrow['blockers']))
                check=api.deliver(out,notes,intent=brief,check=True)
                self.assertTrue(check['delivery_allowed'],check)
                self.assertFalse(check['delivered'])
                self.assertIsNone(check['approved_level'])
                self.assertFalse(package.exists())
                result=api.deliver(out,notes,intent=brief,output=package)
                self.assertTrue(result['delivered'],result)
                with ZipFile(package) as z:
                    self.assertEqual(z.read('model.glb'),(out/'model.glb').read_bytes())
                    self.assertIn('view-1/region-1.png',z.namelist())
                    self.assertEqual(json.loads(z.read('decision.json'))['approved_level'],level)
                (out/'model.glb').write_bytes(b'changed after review')
                self.assertRaises(ValueError,api.deliver,out,notes,intent=brief,check=True)

    def test_accept_binds_both_rendered_views_and_sources(self):
        self.reference()
        self.reference(side=True)
        self.config['views'].append(dict(self.config['views'][0],id='side',reference='side-ref'))
        save(self.plan,self.config)
        save(self.root/'recipe.json',self.recipe)
        out=self.root/'revision'
        with patch('tuligo.engine.reconstruction.trace',self.fake_trace), \
             patch('tuligo.engine.quality.standard',return_value=dict(status='pass',messages=[])):
            code,reply=self.invoke('reconstruct',self.plan,out,'--recipe',self.root/'recipe.json','--target','final')
        self.assertEqual(code,2,reply)
        self.assertEqual(reply['result']['stage'],'detailed')
        self.assertEqual(self.invoke('accept',out,out/'observations.json',out/'pending.json')[0],2)
        data=read(out/'observations.json')
        for name,v in data['views'].items():
            for key,item in v['facets'].items():
                item.update(status='pass',note=f'{key} checked on test drawing {name}')
        self.assertEqual(api.accept(out,data,out/'approved.json')['stage'],'final')
        self.assertRaises(FileExistsError,api.accept,out,data,out/'approved.json')
        data['views']['side']['facets']['structure']['status']='revise'
        revised=api.accept(out,data,out/'revise.json')
        self.assertTrue(revised['review_required'])
        self.assertEqual(revised['stage'],'draft')
        (out/'view-2/trace/rounds/frame1.png').write_bytes(b'overwritten')
        self.assertRaises(ValueError,api.accept,out,data,out/'stale.json')
