"""Real GLB, independent synthetic targets, no GPU needed."""
from copy import deepcopy
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image, ImageDraw

from tuligo import api
from tuligo.engine.camera import read, save
from tuligo.engine.glb import read_glb
from tuligo.engine.organic import build, touches
from tuligo.engine.organic_fit import _prefer, Evaluator, View, lighting_trials
from tuligo.engine.quality import check_geometry


def oval(name, radii, **kw):
    return dict(name=name, kind='oval', material='Marble',
                params=dict(radii=radii, steps=4, segments=32), **kw)


class OrganicTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.body = oval('body', [.6,.55,.8])
        self.eye = oval('eye', [.075,.07,.05], attach=dict(parent='body',uv=[0,.5]))
        self.recipe = dict(metres_per_unit=1, parts=[self.body,self.eye])

    @unittest.skipUnless(shutil.which('cargo'), 'requires the native Rust toolchain')
    def test_fusion_builds_one_welded_exterior_and_keeps_regions(self):
        from tuligo.engine.fusion import regions
        self.eye['params']['radii']=[.28,.29,.3]
        self.recipe['fusion']=dict(parts=['body','eye'],cell_m=.045,radius_m=.14,
            joints={'eye':dict(radius_m=.2,center_m=[0,-.55,0],reach_m=.6)},
            tint=dict(color=[.05,.02,.01],weights={'eye':1.}))
        original = self.root/'fused.glb'
        result = api.model(self.recipe,original)
        self.assertEqual(result['nodes'],1)
        self.assertEqual(result['contacts'],[['eye','body']])
        report = result['fusion']
        self.assertEqual(report['closed'],1)
        self.assertEqual(report['vertices']-report['edges']+report['triangles'],2)
        self.assertEqual(report['nonmanifold_vertices'],0)
        self.assertGreater(report['shared_edges'][0][2],8)
        by_region,_ = regions(original,self.recipe['fusion'])
        self.assertEqual(set(by_region),{'body','eye'})
        self.assertEqual(sum(len(t) for t,_ in by_region.values()),report['triangles'])
        # Unlike two intersecting shells, the inner eye surface is gone.
        self.assertLess(by_region['eye'][0][:,:,1].max(),-.42)
        self.eye.pop('attach')
        self.eye['origin']=[0,-1.45,0]
        with self.assertRaisesRegex(ValueError,'one closed'):
            api.model(self.recipe,self.root/'disjoint.glb')
        self.assertFalse((self.root/'disjoint.glb').exists())

    def test_fusion_rejects_a_vertex_shared_by_two_disjoint_fans(self):
        from tuligo.engine.fusion import _topology
        tet=np.array([[0,2,1],[0,1,3],[1,2,3],[2,0,3]])
        faces=np.vstack([tet,np.where(tet==0,0,tet+3)])
        with self.assertRaisesRegex(ValueError,'fans'):
            _topology(faces,7,np.zeros(len(faces),int),['body'])

    def test_subsurface_prepare_rejects_bad_slots_and_conflicting_transmission(self):
        scene = self.root/'skin.glb'
        api.model(self.recipe, scene)
        spec = dict(weight=.4, mean_free_path_m=.015, albedo=[.99,.94,.8])
        slot = dict(subsurface={'Marble':spec})
        for art in [dict(subsurface={'Marble':dict(spec, albedo=[1.,-1.,.8])}),
                    dict(subsurface={'Marble':dict(spec, mean_free_path_m=0)}),
                    dict(subsurface={'missing':spec}),
                    dict(slot, materials={'Marble':{'transmission':.5}})]:
            with self.assertRaisesRegex(ValueError, 'subsurface|albedo|mean_free_path'):
                api.trace(scene, self.root/'trace', art=art, prepare=True)
        api.trace(scene, self.root/'trace', art=slot, prepare=True)
        self.assertEqual(read(self.root/'trace/art.json')['subsurface'], slot['subsurface'])

    @unittest.skipUnless(shutil.which('cargo'), 'requires the native Rust toolchain')
    def test_softbody_press_recovers_and_distant_fold_does_not_move_pole(self):
        scene = self.root/'skin.glb'
        part = oval('skin', [.15]*3)
        part['params'].update(segments=64, steps=12)
        api.model(dict(metres_per_unit=1, parts=[part]), scene)
        original = scene.read_bytes()
        fold = dict(type='fold', from_m=[-.04,-.15,0], to_m=[.04,-.15,0],
                    inward=[0,1,0], width_m=.015, depth_m=.006, influence_m=.06, keys=[[0,0],[8,1]])
        press = dict(type='press', point_m=[0,0,.15], direction=[0,0,-1], radius_m=.05,
                     depth_m=.012, influence_m=.09, keys=[[0,0],[12,0],[24,1],[28,1],[36,0]])
        plan = dict(scene=str(scene), part='skin', steps=102, frames=[12,28,102], loads=[fold,press])
        result = api.softbody(plan, self.root/'motion')
        start, loaded, end = read(result['report'])['frames']
        self.assertGreater(start['inward_m'][0], .002)
        self.assertAlmostEqual(start['inward_m'][1], 0, places=7)
        self.assertGreaterEqual(loaded['inward_m'][1], .01199)
        self.assertLess(abs(end['inward_m'][1]), .0001)
        self.assertLess(abs(loaded['volume_change']), .0001)
        self.assertEqual(scene.read_bytes(), original)
        for frame in (start, loaded, end):
            self.assertGreater(frame['min_normal_dot'], 0)
            self.assertIn('skin', read_glb(Path(frame['scene']))[0])

    def test_bspline_round_caps_and_stable_parameters(self):
        part = dict(name='round',kind='organic',material='Marble',
                    params=dict(profile='bspline',sections=[[0,0,0,0,0],[0,0,.1,.4,.5],
                          [0,0,.5,.6,.7],[0,0,.9,.4,.5],[0,0,1,0,0]],steps=12))
        low = build(part,{})
        part['params']['steps'] *= 2
        high = build(part,{})
        np.testing.assert_allclose(high.grid[::2],low.grid,atol=1e-12)
        np.testing.assert_array_equal(high.grid[[0,-1],0],[[0,0,0],[0,0,1]])
        # Axial progress is quadratic, not linear, near the rounded poles.
        self.assertLess(high.grid[1,0,2],.3*low.grid[1,0,2])
        self.assertLess(1-high.grid[-2,0,2],.3*(1-low.grid[-2,0,2]))
        np.testing.assert_allclose(high.grid[48,0],[0,-(.5+4*.7+.5)/6,.5])
        self.recipe['parts'] = [part]
        path = self.root/'round.glb'
        api.model(self.recipe,path)
        self.assertEqual(check_geometry(path,0,1e-6)['stats']['closed'],1)
        part['params']['profile'] = 'unknown'
        with self.assertRaisesRegex(ValueError,'profile'):
            build(part,{})

    def test_soft_contacts_and_ramp_preserve_geometry(self):
        plain, soft = self.root/'plain.glb', self.root/'soft.glb'
        api.model(self.recipe,plain)
        self.recipe.update(soft_joins=[dict(parts=['eye','body'],radius_m=.16)],
            materials={'Tint':dict(color=[.9,.4,.1],gradient=dict(
                from_m=[0,0,-.4],to_m=[0,0,.4],color=[.1,.04,.01]))})
        self.body['material'] = 'Tint'
        self.assertEqual(api.model(self.recipe,soft)['contacts'],[['eye','body']])
        normals = []
        def collect(buf,i,pi,prim,m,f,tri):
            a = prim['attributes']
            self.assertTrue(prim['extras']['tuligo_smooth'])
            n = buf.array(a['NORMAL'])
            normals.append(n.copy())
            np.testing.assert_allclose(np.linalg.norm(n,axis=1),1,atol=1e-6)
            np.testing.assert_array_equal(n.min(0),buf.doc['accessors'][a['NORMAL']]['min'])
            if 'TEXCOORD_0' in a:
                uv = buf.array(a['TEXCOORD_0'])
                self.assertEqual(len(buf.doc['images']),3)
                self.assertTrue((uv>0).all() and (uv<1).all())
                self.assertGreater(np.ptp(uv[:,0]),.99)
                tangent = buf.array(a['TANGENT'])[:,:3]
                np.testing.assert_allclose((tangent*n).sum(1),0,atol=1e-6)
            elif len(normals) == 3:
                self.fail('Missing gradient UVs')
        before,_ = read_glb(plain,primitive=collect)
        after,_ = read_glb(soft,primitive=collect)
        for k in before:
            np.testing.assert_array_equal(before[k][0],after[k][0])
        self.assertGreater(np.max(abs(normals[1]-normals[3])),.05)
        self.recipe['soft_joins'][0]['radius_m']=0
        with self.assertRaisesRegex(ValueError,'soft join'):
            api.model(self.recipe,self.root/'bad.glb')

    def test_follows_surface_and_rejects_miss(self):
        f = self.root/'model.glb'
        for i,depth in enumerate((.55,.42)):
            self.body['params']['radii'][1] = depth
            dest = f.with_stem(str(i))
            result = api.model(self.recipe, dest)
            self.assertEqual(result['contacts'], [['eye','body']])
            nodes,_ = read_glb(dest)
            eye = nodes['eye'][0]
            self.assertAlmostEqual((eye[:,:,1].min()+eye[:,:,1].max())/2, -depth)
            self.assertTrue(touches(eye,nodes['body'][0]))
        self.eye['attach']['offset_m'] = .18
        with self.assertRaisesRegex(ValueError,'Detached'):
            api.model(self.recipe,f)
        self.assertFalse(f.exists())
        self.eye['attach']['uv'][1] = 1.3
        with self.assertRaisesRegex(ValueError,'poles'):
            api.model(self.recipe,f)
        self.recipe['parts'].reverse()
        with self.assertRaisesRegex(ValueError,'earlier'):
            api.model(self.recipe,f)

    def test_patch_seam_and_curved_sweep(self):
        sweep = dict(name='limb',kind='organic',material='Marble',origin=[1,0,0],
                     params=dict(axis='path',sections=[[0,0,0,0,0],[0,0,.3,.15,.12],
                                 [.1,.1,.6,.13,.10],[.25,.4,.8,0,0]]))
        patch = dict(name='mark',kind='patch',material='Marble',
                     params=dict(span_uv=[.34,.30],thickness_m=.025),
                     attach=dict(parent='body',uv=[0,.5]))
        self.recipe['parts'].extend([sweep,patch])
        path = self.root/'skin.glb'
        api.model(self.recipe,path)
        stats = check_geometry(path,None,1e-5)['stats']
        self.assertEqual(stats['closed'],4)
        self.assertEqual(stats['inward']+stats['inconsistent'],0)
        skin = build(self.body,{})
        np.testing.assert_allclose(skin.sample([0,.5])[0],skin.sample([1,.5])[0])
        self.recipe['contacts'] = [['eye','limb']]
        with self.assertRaisesRegex(ValueError,'Detached'):
            api.model(self.recipe,self.root/'broken.glb')

    def test_mirror_follows_parent_and_stays_grounded(self):
        self.eye['attach']['uv'] = [.12,.5]
        self.body['params']['ground_m'] = 0
        self.recipe['parts'].append(dict(name='other',kind='mirror',material='Marble',
                                         params={'of':'eye'}))
        self.recipe['contacts'] = [['other','body']]
        evaluator = Evaluator([],self.recipe)
        for i,r in enumerate((.6,.72)):
            self.body['params']['radii'][0] = r
            path = self.root/f'mirror{i}.glb'
            api.model(self.recipe,path)
            _,nodes,skins = evaluator.trial(self.recipe)
            evaluator.check(nodes)
            actual,_ = read_glb(path)
            self.assertEqual(actual['body'][0][:,:,2].min(),0)
            self.assertEqual(check_geometry(path,0,1e-6)['stats']['inward'],0)
            np.testing.assert_allclose(actual['other'][0].min((0,1)),nodes['other'][0].min((0,1)))
            right = skins['eye'].grid[:,:,0].max()
            self.assertAlmostEqual(-skins['other'].grid[:,:,0].min(),right)

    def test_visibility_is_not_silhouette(self):
        shot = dict(eye_m=[0,-4,0],target_m=[0,0,0],lens_mm=36,sensor_mm=36)
        image = Image.new('RGB',(140,140),'white')
        ImageDraw.Draw(image).ellipse((52,44,88,96),fill='black')
        image.save(self.root/'ref.png')
        api.reference(self.root/'ref.png',self.root/'ref',shot=shot)
        view = View(self.root,dict(reference='ref',visible=[dict(xy=[70,70],part='eye')]))
        ev = Evaluator([view],self.recipe)
        first = ev.trial(self.recipe)[0][0]
        self.assertEqual(first['visible'][0]['actual'],'eye')
        self.eye['attach']['uv'][0] = .5
        hidden = ev.trial(self.recipe)[0][0]
        self.assertEqual(first['iou'],hidden['iou'])
        self.assertEqual(hidden['visible'][0]['actual'],'body')
        self.assertIn('visibility/0/eye',hidden['failures'])

    def test_locked_multiview_fit(self):
        # Independent target circles: 200px focal, distance 4m, target radius .6m.
        views = []
        for i,eye in enumerate(([0,-4,0],[4,0,0])):
            shot = dict(eye_m=eye, target_m=[0,0,0], lens_mm=36, sensor_mm=36, height_ratio=1)
            photo = Image.new('RGB',(200,200),'white')
            ImageDraw.Draw(photo).ellipse((70,70,130,130),fill='black')
            name = f'ref{i}'
            photo.save(self.root/(name+'.png'))
            api.reference(self.root/(name+'.png'), self.root/name, shot=shot)
            views.append(dict(reference=name, min_iou=.91, foreground=[[100,100]],
                              background=[[0,0]], landmarks=[dict(part='body',xy=[100,100],tol_px=1)]))
        self.body['params']['radii'] = [.45,.45,.6]
        save(self.root/'r.json',dict(metres_per_unit=1,parts=[self.body]))
        plan = dict(recipe='r.json',views=views,adjust=[
            dict(part='body',path=['params','radii',k],min=.3,max=.8,step=.15) for k in [0,1]])
        save(self.root/'plan.json',plan)
        out = self.root/'run'
        result = api.organic(self.root/'plan.json',out,rounds=1)
        self.assertTrue(all(x['after']>x['before'] for x in result['views']))
        self.assertTrue(all(x['after']>.91 for x in result['views']))
        self.assertEqual(result['moves'],2)
        self.assertFalse(result['delivery_allowed'])
        self.assertEqual(read(out/'history.json')['rounds'],1)
        self.assertEqual(read(self.root/'r.json')['parts'][0]['params']['radii'][0],.45)
        with self.assertRaises(FileExistsError):
            api.organic(self.root/'plan.json',out)
        plan['views'][0]['background'] = [[100,100]]
        save(self.root/'wrong.json',plan)
        with self.assertRaisesRegex(ValueError,'Reference mask conflicts'):
            api.organic(self.root/'wrong.json',self.root/'second')

    def test_local_regression_veto(self):
        a = [dict(loss=.3,failures=[]), dict(loss=.4,failures=['shape'])]
        b = deepcopy(a)
        b[1].update(loss=.05, failures=[])
        self.assertTrue(_prefer(b,a))
        b[1].update(failures=['shape'])
        b[0]['loss'] = .31
        self.assertFalse(_prefer(b,a))
        b[0].update(loss=.25,failures=['eye'])
        self.assertFalse(_prefer(b,a))

    def test_production_and_documented_example(self):
        import json
        example = json.loads(api.guide('organic')['text'].split('```json')[1].split('```')[0])
        save(self.root/'assembly.json',example)
        intent = api.intent('character study',branch='text',level='L2',style='clay',
                            view='orbit',product=['model'],use='display',priority='balanced')
        save(self.root/'intent.json',intent)
        save(self.root/'task.json',dict(intent='intent.json',assembly='assembly.json'))
        result = api.pipeline(self.root/'task.json',self.root/'revision')
        self.assertEqual(len(result['build']['contacts']),3)
        self.assertFalse(result['delivery_allowed'])
        receipt = read(self.root/'revision/pipeline.json')
        self.assertEqual(receipt['pipeline']['stages'][1]['contacts'],result['build']['contacts'])

    def test_lighting_must_help_both_views(self):
        from types import SimpleNamespace
        views = [SimpleNamespace(size=(64,64),mask=np.ones((64,64),bool),
                  photo=Image.new('RGB',(64,64),'black'),shot={'id':i}) for i in (0,1)]
        def trace_mock(path, folder, *, shot, art, **kw):
            value = {1:(90,100), .7:(10,110), .6:(60,80)}[art['exposure']][shot['id']]
            Image.new('RGB',(64,64),(value,)*3).save(folder.with_suffix('.png'))
            return {'image':folder.with_suffix('.png')}
        with patch('tuligo.engine.organic_fit.trace',side_effect=trace_mock):
            art,trials = lighting_trials('model',self.root,views,
                                         dict(art={'exposure':1},exposures=[.7,.6]),4)
        self.assertEqual(art['exposure'],.6)
        self.assertEqual(len(trials),3)
