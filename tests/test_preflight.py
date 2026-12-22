"""Exercise the actual CLI with a synthetic survey, never a completed project."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import unittest

from tuligo import cli
from tuligo.engine.arch_constraints import platform_options, DesignError


class Preflight(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = p = Path(tmp.name)
        self.dims, self.obs = p/'尺寸.txt', p/'columns.txt'
        self.dims.write_text('W 12000 mm\nL 20 m\nH 8.5 m\nUpper platform W derived 11 m\n'
                             'Upper platform L derived 19 m\n', 'utf8')
        self.obs.write_text('Five short-side columns, nine long-side columns including corners.', 'utf8')
        self.b = dict(title='Synthetic', sources={k:dict(file=f.name,ref='test record') for k,f in
                      [('A',self.dims),('B',self.obs)]}, bind=dict(width='A:3',length='A:4',height='A:2'),
                      observed=dict(nx=[5,'B: short'],ny=[9,'B: long']),
                      assume=dict(deck=.9,column_h=5,diameter=.8,steps=3,plinth_step=.25),
                      envelope_basis='base',visual=dict(envelope_m=[12,20,8.5]))

    def invoke(self, *args):
        with redirect_stdout(StringIO()) as out:
            status=cli.main([*map(str,args),'--json'])
        data=json.loads(out.getvalue())
        self.assertEqual(data['ok'], status==0)
        return data

    def check(self):
        (self.root/'brief.json').write_text(json.dumps(self.b),'utf8')
        return self.invoke('check',self.root)

    def test_build_does_not_publish_unreviewed_files(self):
        # The plugin demo measures the platform without constraining the gable overhang.
        self.dims.write_text('Platform width 14 m\nPlatform length 26 m\nOverall height 15 m\n'
                             'Column diameter 1260 mm\nFour short-side columns, seven long-side columns including corners.', 'utf8')
        self.b=dict(title='Synthetic demo',sources={'A':dict(file=self.dims.name,ref='design')},
                    bind=dict(width='A:0',length='A:1',height='A:2',diameter='A:3'),
                    observed=dict(nx=[4,'A: four short-side columns'],ny=[7,'A: seven long-side columns']),
                    assume=dict(deck=1.25,column_h=8.5,order='plain',roof='gable'),
                    confirm=dict(width=14,length=26))
        checked=self.check()
        self.assertTrue(checked['ok'],checked)
        reply=self.invoke('build',self.root,'--mode','model','--revision','internal')
        self.assertTrue(reply['ok'],reply)
        result=reply['result']
        self.assertFalse(result['delivery_allowed'])
        self.assertFalse(result['delivered'])
        self.assertIsNone(result['approved_level'])
        self.assertIsNone(result['bundle'])
        self.assertTrue((self.root/'internal/Building.glb').is_file())
        self.assertFalse((self.root/'internal.zip').exists())
        self.assertFalse((self.root/'internal-delivery.json').exists())

    def test_source_evidence(self):
        result=self.invoke('evidence',self.dims,self.obs)['result']
        self.assertEqual(result['perimeter_columns'],24)
        self.assertEqual(result['candidates'][0]['value'],12)
        self.assertEqual(result['candidates'][3]['field'],'width')
        self.assertTrue(result['candidates'][3]['derived'])
        self.assertFalse((self.root/'brief.json').exists())
        self.assertEqual(self.check()['result']['footprint_m'],[12,20])

    def test_corner_basis_and_conflicts(self):
        self.obs.write_text('5 short-side columns and 9 long-side columns excluding corners', 'utf8')
        self.assertNotIn('perimeter_columns',self.invoke('evidence',self.obs)['result'])
        self.obs.write_text('短边5柱，长边9柱，含转角。','utf8')
        self.assertEqual(self.invoke('evidence',self.obs)['result']['perimeter_columns'],24)
        self.dims.write_text(self.dims.read_text('utf8')+'Upper platform W 10 m','utf8')
        self.assertEqual(self.check()['issue']['code'],'EVIDENCE_CONFLICT')

    def test_wrong_index_and_source(self):
        self.b['bind']['width']='A:5'
        self.assertEqual(self.check()['issue']['code'],'SOURCE_INDEX')
        self.b['bind']['width']='A:0'
        self.assertEqual(self.check()['issue']['code'],'SOURCE_CONFLICT')
        self.b['sources']['A']['file']='rows.json'
        (self.root/'rows.json').write_text('{}')
        self.assertEqual(self.check()['issue']['code'],'INTERMEDIATE_INPUT')

    def test_feasible_repair_and_no_revision_loss(self):
        self.b['assume']['inset']=.1
        before=self.check()
        self.assertEqual(before['issue']['code'],'COLUMN_EDGE_CLEARANCE')
        issue=self.invoke('build',self.root,'--mode','model')['issue']
        self.assertEqual(issue,before['issue'])
        self.assertFalse((self.root/'v1').exists())
        self.b['assume']['inset']=issue['suggested_m']
        self.assertTrue(self.check()['ok'])
        (self.root/'v1.zip').write_bytes(b'original')
        self.assertEqual(self.invoke('build',self.root,'--mode','model')['issue']['suggested_revision'],'v2')
        self.assertEqual((self.root/'v1.zip').read_bytes(),b'original')

    def test_no_silent_change_to_observed_inset(self):
        self.b['observed']['inset']=[.2,'test measurement']
        issue=self.check()['issue']
        self.assertTrue(issue['review_required'])
        self.assertNotIn('suggested_m',issue)

    def test_other_ranges(self):
        self.b['assume']['diameter']=3
        self.assertEqual(self.check()['issue']['code'],'NO_FEASIBLE_COLUMN_SPACING')
        self.b['assume'].update(diameter=1,column_h=8)
        self.assertEqual(self.check()['issue']['code'],'HEIGHT_BUDGET')
        self.b['assume'].update(column_h=4,plinth_step=.4)
        issue=self.check()['issue']
        self.assertEqual(issue['choices'],[dict(steps=3,plinth_step=.25)])
        self.b['assume'].update(issue['choices'][0])
        self.assertTrue(self.check()['ok'])
        with self.assertRaises(DesignError):
            platform_options((10,18),(9,16))

    def test_unlabelled_value_and_wrong_count(self):
        self.b['observed']['nx'][0]=6
        self.assertEqual(self.check()['issue']['field'],'nx')
        self.obs.write_text('门洞另详\n4200','utf8')
        self.assertEqual(self.invoke('evidence',self.obs)['result']['review'],['S1:0'])


    def test_grouped_cli_repair(self):
        self.b['bind'].update(nx='B:0',outer_width='A:0')
        self.b['assume'].update(order='Doric',frieze=.4,cornice=.2)
        errors=self.check()['issue']['fields']
        self.assertEqual({v['field'] for v in errors},
                         {'bind.nx','bind.outer_width','assume.order','assume.frieze','assume.cornice'})
        self.assertIn('doric',next(v['allowed'] for v in errors if v['field']=='assume.order'))
        self.assertFalse((self.root/'v1').exists())

    def test_nested_basis_same_as_root(self):
        self.b['visual']['envelope_basis']=self.b.pop('envelope_basis')
        self.b['assume']['plinth_step']=.16667
        issue=self.check()['issue']
        self.assertEqual(issue['code'],'PLINTH_OFFSETS')
        self.assertEqual(issue['choices'][0]['plinth_step'],.25)
        self.b['envelope_basis']='overall'
        self.assertEqual(self.check()['issue']['code'],'BRIEF_FIELDS')

    def test_explicit_source_selection_still_honors_confirmation(self):
        self.dims.write_text(self.dims.read_text('utf8')+'Upper platform W 10 m','utf8')
        self.b['selections']={'width':{'ref':'A:3','reason':'Drawing B supersedes preliminary width.'}}
        self.assertEqual(self.check()['result']['selections']['width']['ref'],'A:3')
        self.b['confirm']={'width':10}
        self.assertEqual(self.check()['issue']['code'],'CONFIRM_CONFLICT')
        self.b.pop('confirm')
        self.b['selections']['width']['ref']='A:5'
        self.assertEqual(self.check()['issue']['code'],'EVIDENCE_CONFLICT')
