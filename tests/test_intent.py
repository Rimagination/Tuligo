"""Offline intent tests. Synthetic drawings exercise the existing reconstruction engine."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from tuligo import api, cli
from tuligo.engine.camera import read
from tuligo.engine.intent import OPTIONS, STANDARD_EN, load


class IntentTests(unittest.TestCase):
    def test_modeling_standards_and_movie_style(self):
        labels=dict(L1='概念级建模',L2='标准级建模',L3='精细级建模',L4='高保真复原',
                    L5='测绘级建模',FILM='影视级建模')
        self.assertEqual(OPTIONS['level'],labels)
        self.assertEqual(OPTIONS['style']['cinema'],'电影感画面')
        for code,label in labels.items():
            for term in (label,STANDARD_EN[code]):
                with self.subTest(term=term):
                    r=api.intent(term+'，电影感画面')
                    self.assertEqual(r['selected']['level'],code)
                    self.assertEqual(r['basis']['level'],'wording')
                    self.assertEqual(r['selected']['style'],'cinema')
                    self.assertIn(label+' · 电影感画面',r['text'])
                    self.assertFalse(r['questions'])
        self.assertEqual(api.intent('不要高保真复原，只做体块')['selected']['level'],'L1')
        self.assertEqual(api.intent('影视级建模，白模')['selected']['style'],'clay')
        self.assertNotIn('film',api.intent('L4 电影感画面'))
        self.assertTrue(api.intent('高保真复原与影视级建模')['review_required'])
        self.assertIn('影视级建模',api.guide('film')['text'])
        self.assertIn('你希望这个模型达到什么制作标准？',api.guide('intent')['text'])

    def test_pre_rename_briefs_remain_bound_to_original_revision(self):
        old_labels=dict(L1='概念模型',L2='标准模型',L3='精细模型',L4='高仿真复原',
                        L5='测绘级复原',FILM='电影级建模')
        for code,label in old_labels.items():
            old=api.intent('旧资料',level=code,style='cinema')
            old['text']=old['text'].replace(OPTIONS['level'][code],label).replace('电影感画面','电影级表现')
            if code=='FILM':
                old['film']['scope']='电影级美术设计一致性，不认证历史原貌或测量精度'
            self.assertEqual(load(old),old)
            self.assertEqual(api.intent(from_file=old)['selected'],old['selected'])
            self.assertIn(OPTIONS['level'][code],api.intent(from_file=old)['text'])
            old['text']+=' edited'
            self.assertRaises(ValueError,load,old)

    def test_film_model_is_independent_from_camera_style(self):
        result=api.intent('电影级建模，先生成概念图，白模，自由旋转',focus=['檐口'])
        self.assertEqual(result['selected']['level'],'FILM')
        self.assertEqual(result['selected']['style'],'clay')
        self.assertEqual(result['reconstruction_target'],'final')
        self.assertIn('rear',[s['id'] for s in result['film']['shots']])
        self.assertIn('檐口',result['film']['art_direction'])
        self.assertIn('侧背面与完整环绕',result['film']['review'])
        self.assertNotIn('film',api.intent('电影级效果图'))
        self.assertTrue(api.intent('电影级')['review_required'])
        self.assertTrue(api.intent('电影级建模，同时做测绘级复原')['review_required'])
        self.assertNotEqual(api.intent('先出几张概念图再建模')['selected']['level'],'L1')
        self.assertNotIn('film',api.intent('L4 复原，电影级表现'))
        self.assertNotIn('film',api.intent('不用电影级建模，低模'))
        self.assertTrue(api.intent('L4 与电影级建模')['review_required'])
        with TemporaryDirectory() as tmp:
            path=Path(tmp)/'film.json'
            with redirect_stdout(StringIO()):
                self.assertEqual(cli.main(['intent','园林','--level','FILM','--style','photo',
                                           '--output',str(path),'--json']),0)
            saved=api.intent(from_file=path)
            self.assertEqual(saved['selected']['style'],'photo')
            self.assertEqual(saved['selected']['level'],'FILM')
            self.assertNotIn('rear',[s['id'] for s in saved['film']['shots']])
            self.assertEqual(list(Path(tmp).iterdir()),[path])

    def test_conversational_intake_has_no_web_form(self):
        self.assertNotIn('chooser',cli.parser().format_help())
        self.assertFalse(hasattr(api,'chooser'))
        self.assertIn('每轮只问一个',api.guide('intent')['text'])

    def test_independent_choices(self):
        for level in OPTIONS['level']:
            for style in OPTIONS['style']:
                targets=set()
                for speed in OPTIONS['priority']:
                    r=api.intent('模型',level=level,style=style,priority=speed)
                    self.assertEqual((level,style,speed),tuple(r['selected'][k] for k in ('level','style','priority')))
                    targets.add(r['reconstruction_target'])
                self.assertEqual(len(targets),1)
        self.assertEqual(api.intent('级别 L1，电影级效果图')['selected']['level'],'L1')
        self.assertEqual(api.intent('不要照片级，只要测绘级白模')['selected']['style'],'clay')
        self.assertEqual(api.intent('不要测绘级，做一个游戏远景低模')['selected']['level'],'L2')
        self.assertEqual(api.intent('不用测绘级复原，做一版低模')['selected']['level'],'L2')
        self.assertEqual(api.intent('跟照片对比，没必要追求照片级')['selected']['level'],'L4')
        self.assertEqual(api.intent('没必要追求照片级')['selected']['style'],'realistic')
        self.assertEqual(api.intent('重点核对底部工艺、开孔。')['focus'],['底部工艺','开孔'])
        self.assertEqual(api.intent('做一只青花瓶，近距离看瓶口')['focus'],['瓶口'])
        self.assertEqual(api.intent('高精度复原，尽快预览')['reconstruction_target'],'final')
        self.assertIn('交互预览',api.intent('近距离观察，可旋转')['deliverables'])
        self.assertNotEqual(api.intent('photorealistic close-up')['selected']['level'],'L5')
        self.assertEqual(api.intent('产品展示，电影级概念模型')['selected']['style'],'cinema')
        self.assertTrue(api.intent('概念模型和高仿真复原')['questions'])
        self.assertFalse(api.intent('概念模型和高仿真复原', level='L4')['questions'])

    def test_file_and_cli(self):
        with TemporaryDirectory() as tmp:
            path=Path(tmp)/'需求.json'
            with redirect_stdout(StringIO()) as io:
                self.assertEqual(cli.main(['intent','要沙盘和电影级成片','--json']),2)
            self.assertTrue(json.loads(io.getvalue())['result']['questions'])
            saved=api.intent('按图纸复原',focus=['窗列','柱距'],output=path)
            self.assertEqual(api.intent(from_file=path),saved)
            self.assertRaises(FileExistsError,api.intent,'概念',output=path)
            altered=read(path)
            altered['reconstruction_target']='calibrated'
            self.assertRaises(ValueError,api.intent,from_file=altered)
            existing=dict(schema=1,request='按图纸复原',choices={'level':'L4','style':'clay'})
            self.assertEqual(api.intent(from_file=existing)['reconstruction_target'],'detailed')
            self.assertEqual(api.intent(from_file=existing,level='L1')['selected']['level'],'L1')
