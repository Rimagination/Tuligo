import sys
import unittest
from pathlib import Path
from tuligo.engine.mixed_trial import validate,score,JUDGES
from tuligo.engine.park import colonies


def case():
    data=[]
    replies=[]
    for group in ('previous','candidate','photo','photo'):
        for view in ('Front','Corner'):
            i=str(len(data))
            data.append(dict(id=i,sha256=i,group=group,view=view,page='P',
                             license='CC',license_url='L',author='A'))
            for m in JUDGES:
                replies.append(dict(requested=m,sha256=i,elapsed_s=2.,status='ok',
                    started='00',finished='01',result=dict(verdict='photo' if group=='photo' else 'render'),
                    usage=dict(input_tokens=108,cached_input_tokens=64,output_tokens=5)))
    return data,replies


class MixedTrial(unittest.TestCase):
    def test_balanced_discrimination(self):
        d,r=case()
        report=score(d,r)
        self.assertEqual(report['totals'][JUDGES[0]]['correct'],8)
        self.assertEqual(report['usage']['photo']['luna_input'],432)
        self.assertFalse(report['strict_uncertain'])

    def test_uncertainty_kept_apart(self):
        d,r=case()
        for x in r[4:8]:
            x['result']['verdict']='uncertain'
        r[8]['result']['verdict']='render'
        report=score(d,r)
        self.assertTrue(report['strict_uncertain'])
        self.assertEqual(report['totals'][JUDGES[0]]['photo_false_alarm'],1)
        self.assertEqual(report['totals'][JUDGES[1]]['correct'],6)
        r[4]['result']['verdict']='photo'
        self.assertFalse(score(d,r)['strict_uncertain'])

    def test_duplicate_mismatch_or_missing(self):
        d,r=case()
        for k,v in [('sha256','1'),('author',''),('view','Front')]:
            changed=d[:-1]+[dict(d[-1],**{k:v})]
            with self.assertRaises(ValueError):
                validate(changed)
        with self.assertRaises(ValueError):
            score(d,r[:-1])
        r[0]['status']='unavailable'
        with self.assertRaises(ValueError):
            score(d,r)

    def test_no_plant_centres_in_footprint_or_approach(self):
        q=dict(width=12.84,length=23.54,plinth_step=.29,steps=3,approach=False)
        a=colonies(q,4)
        self.assertEqual(a,colonies(q,4))
        self.assertEqual(len(a),7)
        for key,group in a.items():
            for x,y,*rest in group:
                if abs(x)<10.76:
                    self.assertGreater(abs(y),16.11)
                    self.assertGreater(abs(x),2.59)

