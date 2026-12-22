"""Generator-neutral constraints and regression tests for the minimal path."""
from contextlib import redirect_stdout
from io import StringIO
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

from tuligo import cli, api
from tuligo.engine import arch_mesh as mesh
from tuligo.engine.arch_constraints import DesignError


class GenericTests(TestCase):
    def setUp(self):
        td=TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.root=Path(td.name)
        self.path=self.root/'rules.json'
        self.scene=self.root/'part.glb'
        self.out=self.root/'audit.json'
        self.stated=self.root/'sheet.txt'
        self.stated.write_text('Outside 0.12 m\n','utf8')
        self.design=dict(sources={'D':dict(file='sheet.txt',ref='line 1')},parameters={
            'outside':dict(ref='D:0',unit='m'),
            'wall':dict(value=12,unit='mm',source='prototype',assumed=True)},
            constraints=[dict(id='bore',terms=dict(outside=1,wall=-2),min=100,max=110,
                              unit='mm',source='interface drawing')])
        mesh.reset()
        mesh.group('Hub','Mechanical','sample')
        mesh.cylinder(mesh.trim,0,0,0,.02,.06,64)
        mesh.export(self.scene)
        self.addCleanup(mesh.reset)

    def run_cli(self, *args):
        with redirect_stdout(StringIO()) as out:
            code=cli.main([*map(str,args),'--json'])
        r=json.loads(out.getvalue())
        self.assertEqual(code==0,r['ok'])
        return code,r

    def save(self,doc):
        self.path.write_text(json.dumps(doc),'utf8')

    def contract(self):
        return dict(metres_per_unit=1,rules=[
            dict(id='Height',kind='level',mesh='Hub',source='sample',z_m=.02,tol_m=1e-6)])

    def test_unclassified_evidence(self):
        result=api.evidence([self.stated])
        self.assertEqual(result['profile'],'generic')
        self.assertEqual(result['candidates'][0]['value_m'],.12)
        self.assertNotIn('instructions',result)
        self.stated.write_text('Four short-side columns, five long-side columns including corners.','utf8')
        self.assertEqual(api.evidence([self.stated],profile='generic')['profile'],'generic')

    def test_general_path_is_independent(self):
        with patch('tuligo.engine.arch_preflight.prepare',side_effect=AssertionError), \
             patch('tuligo.engine.arch_evidence.collect',side_effect=AssertionError):
            record=api.inspect(self.scene)
            self.assertIsNone(record['passed'])
            self.assertEqual(record['size_xyz_m'],[.12,.12,.02])
            self.assertEqual(record['status'],'inventory')
            self.assertFalse(self.out.exists())
            self.save(self.contract())
            original=self.scene.read_bytes()
            result=api.inspect(self.scene,self.path,self.out)
            self.assertTrue(result['passed'])
            self.assertNotIn('issues',result)
            self.assertEqual(self.scene.read_bytes(),original)

    def test_assistance_is_lazy_and_non_mutating(self):
        self.save(self.design)
        original=self.path.read_bytes()
        with patch('tuligo.engine.constraints.options',side_effect=AssertionError):
            code,r=self.run_cli('check',self.path)
        self.assertEqual(code,2)
        self.assertNotIn('conditional_ranges',r['result'])
        assisted=api.check(self.path,assist=True)
        self.assertEqual(assisted['issues'],r['result']['issues'])
        ranges=assisted['conditional_ranges']
        self.assertEqual(len(ranges),1)
        self.assertEqual(ranges[0]['parameter'],'wall')
        self.assertEqual(ranges[0]['min'],5)
        self.assertEqual(ranges[0]['max'],10)
        self.assertEqual(self.path.read_bytes(),original)

    def test_good_design_skips_assistance(self):
        self.design['parameters']['wall']['value']=9
        self.save(self.design)
        with patch('tuligo.engine.constraints.options',side_effect=AssertionError):
            self.assertEqual(api.check(self.path),api.check(self.path,assist=True))

    def test_advice_never_forces_design_choice(self):
        self.design['constraints'][0]['advisory']=True
        self.save(self.design)
        code,r=self.run_cli('check',self.path,'--assist')
        self.assertEqual(code,0)
        self.assertEqual(r['result']['review'],1)
        self.assertNotIn('conditional_ranges',r['result'])

    def test_mixed_dimensions_and_fake_locks_rejected(self):
        self.design['parameters']['wall']['unit']='deg'
        self.save(self.design)
        with self.assertRaises(DesignError):api.check(self.path)
        self.design['parameters']['outside']['assumed']=True
        self.design['parameters']['wall']['unit']='mm'
        self.save(self.design)
        with self.assertRaises(DesignError):api.check(self.path)
        self.design['parameters']['outside'].pop('assumed')
        self.design['constraints'][0]['advisory']='false'
        self.save(self.design)
        with self.assertRaises(DesignError):api.check(self.path)

    def test_conflicting_ranges_and_limited_output(self):
        self.design['constraints'].append(dict(id='minwall',unit='mm',terms=dict(wall=1),
             min=13,source='alternate requirement'))
        self.save(self.design)
        r=api.check(self.path,assist=True,limit=1)
        self.assertEqual(r['failed'],2)
        self.assertEqual(len(r['issues']),1)
        self.assertTrue(r['conditional_ranges'][0]['no_interval'])

    def test_angles_and_integer_parameters(self):
        self.save(dict(parameters=dict(yaw=dict(value=90,unit='deg',source='rig'),
                   count=dict(value=2,unit='count',source='draft',assumed=True)),
                   constraints=[dict(id='rotation',unit='rad',terms=dict(yaw=1),max=1.58,source='joint'),
                                dict(id='spacing',unit='count',terms=dict(count=3),min=7,max=13,source='design')]))
        result=api.check(self.path,assist=True)
        self.assertEqual(result['failed'],1)
        item=result['conditional_ranges'][0]
        self.assertEqual((item['min'],item['max']),(3,4))

    def test_report_order_and_snapshot(self):
        doc=self.contract()
        r=doc['rules'][0]
        doc['rules']=[dict(r,id='style',advisory=True,z_m=1.),dict(r,id='bad',z_m=2.),
                      dict(r,id='absent',mesh='Missing')]
        self.save(doc)
        code,r=self.run_cli('inspect',self.scene,self.path,self.out,'--limit','1')
        self.assertEqual(code,2)
        self.assertEqual(r['result']['issues'][0]['id'],'absent')
        self.assertEqual(r['result']['omitted'],2)
        with patch('tuligo.engine.inspect_scene.inspect',side_effect=AssertionError):
            record=api.report(self.out,rule='bad')
        self.assertTrue(record['snapshot'])
        self.assertEqual(record['record']['expected_m'],2)
        self.assertEqual(len(json.loads(self.out.read_bytes())['rules']),3)

    def test_lock_before_measurement(self):
        self.save(self.contract())
        lock=self.root/'lock.json'
        lock.write_text(json.dumps(dict(contract_sha256=hashlib.sha256(self.path.read_bytes()).hexdigest(),
                         inputs={'sheet.txt':'mismatched'})),'utf8')
        with self.assertRaises(ValueError):
            api.inspect(self.scene,self.path,self.out,lock=lock,sources=self.root)
        self.assertFalse(self.out.exists())
        self.path.write_text('{}','utf8')
        with self.assertRaises(ValueError):
            api.inspect(self.scene,self.path,self.out,lock=lock)
        self.assertFalse(self.out.exists())


    def test_duplicate_display_names_allowed_for_inventory_only(self):
        mesh.group('Cap','Mechanical','sample')
        mesh.cylinder(mesh.trim,0,0,.02,.04,.06,64)
        second=self.root/'multiple.glb'
        mesh.export(second)
        data=second.read_bytes().replace(b'"Cap"',b'"Hub"')
        second.write_bytes(data)
        self.assertEqual(api.inspect(second)['objects'],2)
        self.save(self.contract())
        with self.assertRaisesRegex(ValueError,'Duplicate node ID'):
            api.inspect(second,self.path,self.out)
