import sys,json,unittest,tempfile
from pathlib import Path
import numpy as np
from tuligo.engine import arch_mesh as mesh
from tuligo.engine import arch_intake as dims
from tuligo.engine import arch_parts as components
from tuligo.engine.arch_build import solve
from tuligo.engine.arch_review import aim,project,visibility,clearances
from tuligo.engine.glb import read_glb

class Survey(unittest.TestCase):
    def setUp(self):
        td=tempfile.TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.r=Path(td.name)
    def test_units_and_conflict(self):
        f=self.r/'a.txt'
        f.write_text('1200 mm\n1.2 m\n8 feet 6 inches\n26.01 m\n9000','utf8')
        rows=dims.scan(f)['rows']
        self.assertAlmostEqual(rows[2]['m'],2.5908)
        self.assertTrue(rows[-1]['review'])
        with self.assertRaises(ValueError):dims.scan(f,'km')
        b=dict(sources={'a':dict(file='a.txt',ref='survey')},bind={'w':['a:0','a:1']})
        self.assertEqual(dims.resolve(self.r,b)[0]['w'],1.2)
        b['bind']['w'].append('a:3')
        with self.assertRaises(ValueError):dims.resolve(self.r,b)
    def test_label_binding(self):
        f=self.r/'dims.txt'
        f.write_text('Door width 3 feet 6 inches, column diameter 1020 mm\n建筑总高 16.8 m','utf8')
        data=dims.scan(f)
        self.assertEqual(len(data['rows']),3)
        b=dict(sources={'a':dict(file=f.name,ref='test schedule')},auto_fields=['door_width','diameter','height'])
        v,_,_=dims.resolve(self.r,b)
        self.assertEqual(v,dict(door_width=1.0668,diameter=1.02,height=16.8))
        f.write_text('Door width 1 m. Door width 2 m','utf8')
        with self.assertRaisesRegex(ValueError,'Conflicting'):dims.resolve(self.r,b | dict(auto_fields=['door_width']))
    def test_envelope_includes_trim(self):
        from tuligo.engine.arch_review import inspect
        mesh.reset()
        mesh.group('Base');mesh.box(mesh.cap,0,0,1,6,9,2)
        mesh.group('Moulding');mesh.box(mesh.cap,0,0,1.5,6.08,9,.12)
        mesh.export(self.r/'Building.glb')
        with self.assertRaisesRegex(ValueError,'External envelope'):
            inspect(self.r,{},dict(envelope_m=[6,9,2]))
        report=dims.read(self.r/'envelope-failure.json')
        self.assertEqual(report['extremes']['x'],['Moulding']*2)
    def test_pdf(self):
        import pymupdf as fitz
        f=self.r/'drawing.pdf'
        with fitz.open() as doc:
            page=doc.new_page()
            page.insert_text((20,30),'L 13000 mm')
            page.insert_text((80,75),'7600')
            doc.save(f)
        r=dims.scan(f,'mm')['rows']
        self.assertEqual([z['m'] for z in r],[13.,7.6])
        self.assertIn('p1',r[0]['where'])
    def test_drawing(self):
        import ezdxf
        d=ezdxf.new('R2010',setup=True);d.units=4
        s=d.modelspace()
        t=s.add_linear_dim(base=(0,2),p1=(0,0),p2=(3700,0))
        t.render()
        f=self.r/'plan.dxf';d.saveas(f)
        self.assertAlmostEqual(dims.scan(f)['rows'][0]['m'],3.7)
        t.dimension.dxf.text='3000'
        d.saveas(f)
        with self.assertRaises(ValueError):
            dims.resolve(self.r,dict(sources={'d':dict(file='plan.dxf',ref='DXF')},bind={'w':'d:0'}))
    def test_calibration(self):
        a=dict(a=[10,10],b=[110,10],m=10);b=dict(a=[10,10],b=[10,90],m=8)
        self.assertEqual(dims.calibrate([a,b],{'sample':b})['sample']['m'],8)
        for second in [a,dict(b,m=7.72)]:
            with self.assertRaises(ValueError):dims.calibrate([a,second],{})
    def test_clash_and_sightline(self):
        mesh.reset()
        for name,y in [('opening',0),('beam',-2),('clash',-.22)]:
            mesh.group(name);mesh.box(mesh.cap,0,y,1,2,1,2)
        f=self.r/'m.glb';mesh.export(f);g,_=read_glb(f)
        b={k:(t.reshape(-1,3).min(0),t.reshape(-1,3).max(0)) for k,(t,_) in g.items()}
        self.assertEqual(len(clearances(g,b,[('opening','clash'),('opening','beam')])),1)
        self.assertEqual(visibility(dict(eye_m=[0,-5,1]),g,b,['opening'])['opening'],['beam']*3)
        corners=np.vstack(list(b.values()))
        shot,history=aim(corners,24,.2)
        uv=project(corners,shot)
        self.assertTrue((uv>.02).all() and (uv<.98).all() and len(history)>1)
    def test_components(self):
        mesh.reset()
        components.column('I',0,0,.5,7,1,'ionic',24)
        components.dome('D',0,0,9,5,3,32)
        components.portal('W',1,-2,1,2,3)
        components.stairs('S',8,4,0,2,0)
        path=self.r/'set.glb';mesh.export(path)
        objects,_=read_glb(path)
        self.assertAlmostEqual(objects['D'][0][:,:,2].max(),12)
        self.assertAlmostEqual(objects['I'][0][:,:,2].max(),7.5)
        self.assertEqual(set(objects),{'I','D','W','S'})
    def test_bad_scale(self):
        with self.assertRaises(ValueError):
            solve(dict(width=10,length=12,height=17,deck=.6,column_h=9,diameter=2,nx=10,ny=6))
if __name__=='__main__':unittest.main()

