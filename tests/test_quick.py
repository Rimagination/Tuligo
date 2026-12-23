"""Cross-domain smoke tests: static parts, structural profiles, multi-shell and invalid deliveries."""
import json
import shutil
import struct
from contextlib import redirect_stdout
from io import StringIO
from tempfile import TemporaryDirectory
from pathlib import Path
from unittest import TestCase, skipUnless
from unittest.mock import patch

import numpy as np
from PIL import Image
from tuligo import api, cli
from tuligo.engine import arch_mesh as mesh
from tuligo.engine.examples import example,RULES
from tuligo.engine.quality import orientation


class GenericDeliveryTests(TestCase):
    def setUp(self):
        tmp=TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder=Path(tmp.name)
        self.part=self.folder/'偏心装配.glb'
        self.spec=self.folder/'design.json'
        mesh.reset()
        self.addCleanup(mesh.reset)
        mesh.group("Piece","Machine")
        mesh.box(mesh.iron,0,0,0.04,0.35,0.1,0.08)
        mesh.group("Bracket","Machine")
        mesh.box(mesh.trim,0.3,0,0.04,0.05,0.12,0.08)
        mesh.export(self.part)

    def invoke(self,*args):
        with redirect_stdout(StringIO()) as output:
            status=cli.main([*map(str,args),'--json'])
        return status,json.loads(output.getvalue())

    def test_examples_work(self):
        for name in RULES:
            code,doc=self.invoke('inspect','--example',name)
            self.assertEqual(code,0)
            self.assertEqual(doc['result'],example(name))
            self.assertEqual(self.invoke('inspect','--schema',name)[1]['result']['example'],doc['result'])
        self.spec.write_text(json.dumps(example('size')),'utf8')
        self.assertTrue(api.inspect(self.part,self.spec,self.folder/'result.json')['passed'])
        self.spec.write_text(json.dumps(example('check')),'utf8')
        self.assertEqual(api.check(self.spec)['failed'],0)

    def test_separate_optional_ground_and_quality(self):
        with patch('tuligo.engine.quality.standard',side_effect=AssertionError):
            self.assertIsNone(api.inspect(self.part)['passed'])
        with patch('tuligo.engine.quality.shutil.which',return_value=None):
            r=api.validate(self.part,ground=.01)
            self.assertFalse(r['passed'])
            self.assertEqual(r['format']['status'],'unavailable')
            self.assertEqual(r['issues'][0]['code'],'GROUND')
        self.assertEqual(self.invoke('validate',self.part,'--ground','nan')[0],1)

    def test_signed_volume_by_component(self):
        a=mesh.cube[mesh.faces]
        stats=orientation(np.concatenate([a,(a[:,::-1]+[3,0,0]),(a[:2]+[6,0,0])]))
        self.assertEqual(stats,dict(closed=2,inward=1,open_or_nonmanifold=1,inconsistent=0))

    @skipUnless(shutil.which('node'),'offline Khronos check needs node')
    def test_validator_and_invalid_attribute(self):
        output=self.folder/'checks.json'
        r=api.validate(self.part,ground=0,report=output)
        self.assertTrue(r['passed'],r)
        with self.assertRaises(FileExistsError):
            api.validate(self.part,report=output)
        raw=self.part.read_bytes()
        n=struct.unpack_from('<I',raw,12)[0]
        doc=json.loads(raw[20:20+n])
        prim=doc["meshes"][0]["primitives"][0]
        prim["attributes"]["NORMAL"]=len(doc["accessors"])
        doc["accessors"].append(dict(doc['accessors'][prim['attributes']['POSITION']],count=3))
        meta=json.dumps(doc).encode()
        meta+=b" "*(-len(meta)%4)
        self.part.write_bytes(struct.pack('<4sIIII',b'glTF',2,len(raw)-n+len(meta),len(meta),0x4e4f534a)+meta+raw[20+n:])
        code,record=self.invoke('inspect',self.part,'--quality')
        self.assertEqual(code,2)
        qa=record['result']['quality']
        self.assertGreater(qa['format']['errors'],0)
        self.assertEqual(qa['issues'][0]['code'],'ATTRIBUTE_COUNT')
        with self.assertRaisesRegex(ValueError,'unequal'):
            api.preview(self.part,self.folder/'invalid.png')

    def test_general_profile_checks(self):
        doc=example('coplanar')
        doc['rules'][0]['meshes']=['Piece','Bracket']
        self.spec.write_text(json.dumps(doc),'utf8')
        self.assertTrue(api.inspect(self.part,self.spec,self.folder/'levels.json')['passed'])
        doc=example('bevel')
        self.spec.write_text(json.dumps(doc),'utf8')
        self.assertFalse(api.inspect(self.part,self.spec,self.folder/'flat.json')['passed'])
        mesh.reset()
        mesh.group('Piece','Aluminium extrusion')
        mesh.quad(mesh.iron,[0,0,.077],[.003,0,.08],[.003,1,.08],[0,1,.077])
        mesh.export(self.part)
        self.assertTrue(api.inspect(self.part,self.spec,self.folder/'bevel.json')['passed'])

    @skipUnless(shutil.which('cargo'),'Rust preview needs cargo')
    def test_watercolor_outline_uses_ground_under_canopy(self):
        out=self.folder/'plan.png'
        opts=dict(style='watercolor',site_outline=True,elevation=90)
        with self.assertRaisesRegex(ValueError,'landscape surface'):
            api.preview(self.part,out,**opts)
        mesh.reset()
        mesh.group('Ground')
        mesh.box(mesh.paint('Lawn',[.46,.61,.16]),0,0,-.05,4,3,.1)
        mesh.group('Canopy')
        mesh.box(mesh.paint('Foliage_1_0',[.12,.23,.05]),0,0,1,1,1,.4)
        scene=self.folder/'park.glb'
        mesh.export(scene)
        before=scene.read_bytes()
        args=('preview',scene,out,'--width',320,'--height',240,'--style','watercolor',
              '--azimuth',-90,'--elevation',90,'--frame-fill',.9)
        status,record=self.invoke(*args,'--site-outline')
        self.assertEqual(status,0,record)
        self.assertEqual(record['result']['renderer'],'Rust watercolor')
        with Image.open(out) as image:
            outlined=np.array(image)
        self.assertEqual(self.invoke(*args,'--replace')[0],0)
        with Image.open(out) as image:
            plain=np.array(image)
        # Ground spans x=16..304. The canopy silhouette must not become an inner red line.
        self.assertTrue(np.any(outlined[120,14:18,0] > outlined[120,14:18,1] + 80.))
        np.testing.assert_array_equal(outlined[40:-40,40:-40],plain[40:-40,40:-40])
        self.assertEqual(self.invoke(*args,'--replace','--detail',.5,.5,3)[0],0)
        with Image.open(out) as image:
            zoomed=np.array(image)
        # The dark canopy should cover more area after refitting the camera.
        self.assertGreater((zoomed[:,:,0]<150).sum(),3*(plain[:,:,0]<150).sum())
        self.assertEqual(scene.read_bytes(),before)
        with self.assertRaisesRegex(ValueError,'elevation 90'):
            api.preview(scene,out,style='watercolor',site_outline=True,replace=True)

    @skipUnless(shutil.which('cargo'),'Rust preview needs cargo')
    def test_studio_preview_from_arbitrary_scene(self):
        out=self.folder/'test.png'
        before=self.part.read_bytes()
        api.preview(self.part,out,width=320,height=240)
        with Image.open(out) as im:
            self.assertEqual(im.size,(320,240))
            self.assertGreater(np.std(im),10)
        self.assertEqual(before,self.part.read_bytes())
        with self.assertRaises(FileExistsError):
            api.preview(self.part,out)
        previous=out.read_bytes()
        api.preview(self.part,out,width=320,height=240,replace=True)
        self.assertEqual(previous,out.read_bytes())
        api.preview(self.part,out,width=320,height=240,elevation=-90,replace=True)
        self.assertNotEqual(previous,out.read_bytes())
        with self.assertRaises(ValueError):
            api.preview(self.part,self.part,replace=True)

