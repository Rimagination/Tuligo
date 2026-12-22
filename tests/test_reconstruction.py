"""Independent fixtures for geometry, reconstruction and offline review."""
import io
import json
import math
from pathlib import Path
from contextlib import redirect_stdout
from tempfile import TemporaryDirectory
import unittest

import numpy as np
from PIL import Image, ImageDraw

from tuligo import api, cli, modeling
from tuligo.engine import arch_mesh as g
from tuligo.engine.camera import camera, read, save
from tuligo.engine.glb import read_glb


class ReconstructionTests(unittest.TestCase):
    def setUp(self):
        temp=TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root=Path(temp.name)
        self.scene=self.root/'part.glb'
        g.reset()
        self.addCleanup(g.reset)

    def invoke(self, *args):
        with redirect_stdout(io.StringIO()) as output:
            status=cli.main([*map(str,args),'--json'])
        data=json.loads(output.getvalue())
        self.assertEqual(data['ok'], status==0)
        return status,data

    def box(self,name,x=0,y=0,z=.5,width=1):
        g.group(name,'test')
        g.box(g.iron,x,y,z,width,1,1)

    def test_measured_vs_counted_and_required(self):
        self.box('A')
        self.box('Pin1',2)
        self.box('Pin2',4)
        self.box('Spacer',6)
        g.export(self.scene)
        rules=dict(metres_per_unit=1,rules=[
            dict(id='w',source='spec',kind='size',mesh='A',xyz_m=[1,None,None]),
            dict(id='n',source='spec',kind='count',pattern='Pin.*',expected=2)],
            coverage=[dict(pattern='Pin.*',require=['position']),dict(pattern='Nut',require=['size'])])
        spec=self.root/'rules.json'
        save(spec,rules)
        report=self.root/'report.json'
        code,res=self.invoke('inspect',self.scene,spec,report,'--limit','1')
        self.assertEqual(code,2)
        cov=res['result']['summary']['coverage']
        self.assertEqual([cov[k] for k in ['geometry','identity_only','untested','required_gaps']],[1,2,1,3])
        self.assertEqual(res['result']['omitted'],2)
        self.assertEqual(read(report)['coverage']['nodes']['Spacer']['scope'],'untested')
        self.assertEqual(len(api.report(report)['issues']),3)
        self.assertEqual(self.invoke('inspect',self.scene,spec,report)[0],1)

    def test_array_and_sampled_outer_radius(self):
        p=self.root/'assembly.json'
        code,data=self.invoke('model','--example')
        self.assertEqual(code,0)
        save(p,data['result'])
        self.box('Caller')
        self.assertEqual(self.invoke('model',p,self.scene)[0],0)
        self.assertEqual(set(g.parts),{'Caller'})
        self.assertRaises(FileExistsError,api.model,p,self.scene)
        rules=dict(metres_per_unit=1,rules=[
            dict(id='circle',source='design',kind='ring',pattern='Pin_.*',expected=12,
                 center_xy_m=[0,0],radius_m=1.34,tol_m=.001),
            dict(id='profile',source='design',kind='radial',mesh='Plinth',
                 center_m=[0,0,.1],angles_deg=[0,45,90,180],radius_m=2,tol_m=.001)],
            coverage=[dict(pattern='Pin_.*',require=['ring'])])
        save(self.root/'r.json',rules)
        self.assertTrue(api.inspect(self.scene,self.root/'r.json',self.root/'ok.json')['passed'])
        rules['rules'][1]['radius_m']=1.97
        save(self.root/'bad.json',rules)
        self.assertFalse(api.inspect(self.scene,self.root/'bad.json',self.root/'failed.json')['passed'])

    def test_metres_not_radians_and_curves(self):
        xy=modeling.arc_points(17,1.2,20,139)
        self.assertEqual(len(xy)-1,math.ceil(17*math.radians(119)/1.2))
        self.assertLessEqual(np.linalg.norm(np.diff(xy,axis=0),axis=1).max(),1.2)
        self.assertRaises(ValueError,modeling.arc_points,1,0)
        self.assertRaises(ValueError,modeling.sweep,'Marble',[[0,0,0],[0,0,0]],1.)
        g.group('Panel')
        modeling.relief(g.brick,[[0,0,0],[0,1,0],[0,0,0]],[2,1],.08,'xz')
        g.group('Shell')
        modeling.surface(g.iron,[[[0,0,0],[1,0,0]],[[0,1,1],[1,1,0]]],3)
        g.export(self.scene)
        meshes,_=read_glb(self.scene)
        self.assertAlmostEqual(meshes['Panel'][0][:,:,1].min(),-.08)
        self.assertEqual(len(meshes['Shell'][0]),18)

    def test_scan_signals_not_design_failures(self):
        self.box('Block')
        self.box('Duplicate')
        self.box('Offset',.35)
        self.box('Air',4,z=2.5)
        self.box('Long',15,width=7)
        g.export(self.scene)
        code,data=self.invoke('scan',self.scene,'--max-edge','5','--report',self.root/'scan.json')
        self.assertEqual(code,2)
        counts=data['result']['counts']
        for k in ('FLOATING','DUPLICATE','POSSIBLE_OVERLAP','LONG_EDGE'):
            self.assertGreater(counts[k],0)
        self.assertFalse(api.scan(self.scene,budget=1)['complete'])
        self.assertEqual(self.invoke('scan',self.scene,'--max-edge','nan')[0],1)

    def test_ring_gap_and_touch(self):
        for i in range(7):
            a=i*math.tau/8
            self.box(f'Peg_{i}',4*math.cos(a),4*math.sin(a))
        self.box('Lower')
        self.box('Upper',z=1.5)
        g.export(self.scene)
        self.assertEqual(api.scan(self.scene)['counts'],{'RING_SPACING':1})

    def test_camera_isolated_and_prepared(self):
        self.box('Small')
        g.export(self.scene)
        data=api.trace(self.scene,self.root/'project',prepare=True,shot=dict(
            eye_m=[0,-4,.5],target_m=[0,0,.5],sculta='untrusted.sculta',engineering={},context='../data'))
        view=read(data['shot'])
        self.assertEqual(view['context'],'context.json')
        self.assertNotIn('sculta',view)
        self.assertNotIn('engineering',view)
        self.assertEqual(self.scene.read_bytes(),(self.root/'project/Plant.glb').read_bytes())
        self.assertRaises(FileExistsError,api.trace,self.scene,self.root/'project',prepare=True)
        self.assertRaises(ValueError,camera,None,shot=dict(eye_m=[0,0,5],target_m=[0,0,0]))

    def test_projection_against_independent_square_and_rework(self):
        # Front at y=-.5. 4 m to lens, focal=400 px. A metre spans 100 px.
        shot=dict(eye_m=[0,-4.5,.5],target_m=[0,0,.5],sensor_mm=36,lens_mm=72,height_ratio=1.)
        image=Image.new('RGB',(200,200),'white')
        ImageDraw.Draw(image).rectangle((50,50,150,150),fill='black')
        image.save(self.root/'front.png')
        ref=self.root/'ref'
        api.reference(self.root/'front.png',ref,shot=shot)
        self.assertEqual(read(ref/'profile.json')['box_xyxy'],[50,50,151,151])
        self.box('Part',width=.5)
        g.export(self.scene)
        a,b=self.root/'v1',self.root/'v2'
        self.assertEqual(self.invoke('compare',self.scene,ref,a,'--min-iou','.9')[0],2)
        g.reset()
        self.box('Part')
        g.export(self.root/'v2.glb')
        res=api.compare(self.root/'v2.glb',ref,b,previous=a)
        self.assertEqual(res['iou'],1.)
        self.assertGreater(res['iou_delta'],.45)
        self.assertRaises(ValueError,api.compare,self.scene,ref,self.root/'v3',previous=b,min_iou=.4)
        self.assertEqual(self.invoke('critique',b,b/'notes.json',self.root/'result.json')[0],2)
        self.assertRaises(ValueError,api.critique,b,a/'notes.json',self.root/'stale.json')
        (ref/'mask.png').write_bytes(b'changed')
        self.assertRaises(ValueError,api.compare,self.scene,ref,self.root/'v4')

    def test_explicit_mask_and_mask_failure(self):
        image=Image.new('RGB',(160,90),'gray')
        path=self.root/'source.png'
        image.save(path)
        self.assertRaises(ValueError,api.reference,path,self.root/'bad')
        poly=self.root/'outline.json'
        save(poly,[[40,10],[120,10],[120,80],[40,80]])
        r=api.reference(path,self.root/'ref',polygon=poly)
        self.assertEqual(r['box_xyxy'],[40,10,121,81])
        self.assertEqual(api.reference(path,self.root/'copy',mask=r['mask'])['box_xyxy'],r['box_xyxy'])

    def test_fit_off_center_and_lock(self):
        image=Image.new('RGB',(300,200),'white')
        ImageDraw.Draw(image).rectangle((150,60,249,159),fill='black')
        image.save(self.root/'drawing.png')
        self.box('Test')
        g.export(self.scene)
        api.reference(self.root/'drawing.png',self.root/'ref')
        result=api.compare(self.scene,self.root/'ref',self.root/'fit',fit=True,azimuth=-90,elevation=0)
        self.assertGreater(result['iou'],.94)
        self.assertRaises(ValueError,api.compare,self.scene,self.root/'ref',self.root/'next',
                          fit=True,previous=self.root/'fit')
