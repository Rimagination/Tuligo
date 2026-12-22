"""Small failure-path tests. No Vulkan, assets, model or previous deliveries required."""
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tuligo.engine import delivery
from tuligo.engine import proof


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stage = self.root/'stage'
        for path in (self.root/'rounds', self.root/'cache', self.stage):
            path.mkdir()
        (self.stage/'A1.png').write_bytes(b'fixture')
        (self.stage/'A-summary.json').write_text('{}')
        self.info = dict(kind='render', inputs={}, repeatable=True, nodes={'delivery':'a'})

    def test_interrupted_commit_is_invisible(self):
        marker = delivery.receipt(self.root,'A')
        marker.write_bytes(b'older')
        with self.assertRaises(FileExistsError):
            delivery.publish(self.root, self.stage, 'A', self.info)
        self.assertFalse(list((self.root/'rounds').iterdir()))
        self.assertEqual(marker.read_bytes(), b'older')

    def test_changed_product_or_record(self):
        delivery.publish(self.root,self.stage,'A',self.info)
        self.assertEqual(delivery.verified(self.root,'A')['kind'],'render')
        image = self.root/'rounds/A1.png'
        image.write_bytes(b'tampered')
        with self.assertRaises(ValueError):
            delivery.verified(self.root,'A')
        image.write_bytes(b'fixture')
        f = delivery.receipt(self.root,'A')
        f.write_text(f.read_text().replace('"delivery": "a"','"delivery": "b"'))
        self.assertFalse(delivery.lookup(self.root,'A',{'delivery':'b'},'test'))

    def test_policy_is_separate_from_measurement(self):
        old = dict(regions={'road':[.2,.4,.6,.7]}, controls=[])
        nodes = delivery.policy_nodes(old)
        self.assertEqual(delivery.review_action(nodes,old),'unchanged')
        self.assertEqual(delivery.review_action(nodes,dict(old,controls=[{}])),'rescore')
        self.assertEqual(delivery.review_action(nodes,dict(old,spots=[])),'remeasure')
        self.assertEqual(delivery.review_action(nodes,dict(old,regions={})),'remeasure')
        with self.assertRaises(ValueError):
            proof.validate_review({'regions':{'frame':[0,0,1,1]}})

    def test_render_failure_cannot_publish(self):
        args = type('Options', (), dict(rounds=1, width=128, spp=3))()
        frames = proof.revisions.Frames(True)
        def fail(*a):
            a[3].write('ERROR_OUT_OF_DEVICE_MEMORY')
            raise RuntimeError('device error')
        with patch.object(frames,'render',fail), patch.object(proof.aec_release,'executable',return_value='dummy'):
            with self.assertRaises(RuntimeError):
                proof.render(args,self.root,self.stage,'Fail',{}, {}, {}, frames, (),
                             {'scene':'scene'},[],{}, {}, [])
        self.assertEqual(list((self.root/'rounds').iterdir()),[])
        self.assertFalse(delivery.receipt(self.root,'Fail').exists())
        self.assertEqual(len(list((self.root/'cache').glob('failed-*.log'))),1)

    def test_unknown_fields_cannot_be_retoned(self):
        key = delivery.art_nodes('X',{},['exposure'])
        tone = delivery.art_nodes('X',{'exposure':2},['exposure'])
        self.assertEqual(key['trace'],tone['trace'])
        self.assertNotEqual(key['post'],tone['post'])
        for field in ('direct','pbr','unknown'):
            self.assertNotEqual(key['trace'],delivery.art_nodes('X',{field:2},['exposure'])['trace'])


if __name__=='__main__':
    unittest.main()
