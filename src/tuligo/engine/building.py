"""Build an internal working revision. Graded publication belongs to tuligo deliver."""
import argparse,time,shutil
from datetime import datetime
from pathlib import Path
from types import SimpleNamespace
from tuligo.engine.arch_intake import read,write,sha
from tuligo.engine.arch_constraints import DesignError

S=Path(__file__).resolve().parent
def now():return datetime.now().astimezone().isoformat(timespec='milliseconds')
def start(folder):
    if folder.exists():
        raise DesignError('FOLDER_EXISTS', 'start creates a new directory. In an existing project use evidence, check or build directly.')
    folder.mkdir(parents=True,exist_ok=False)
    write(folder/'start.json',dict(start=now(),unix=time.time()))
    print('START',read(folder/'start.json'))

def run(folder,rev,mode,profile=None):
    if profile not in (None,'park'):raise ValueError('Unknown visual profile')
    if mode not in ('model','preview','full'):raise ValueError('Unknown build mode')
    if mode=='model' and profile:raise ValueError('Visual profile requires preview or full')
    start_clock=time.perf_counter()
    timestamp=now()
    from tuligo.engine import cycle,arch_build,arch_review,arch_scene,arch_mesh,arch_preflight
    if rev in ('','.','..') or Path(rev).name!=rev:raise ValueError('Choose a revision name')
    def occupied(name):
        return any((folder/(name+suffix)).exists() for suffix in ('','.zip','-delivery.json'))
    def available():
        i=1
        while occupied('v'+str(i)):
            i+=1
        return 'v'+str(i)
    if rev=='auto':
        rev=available()
    if occupied(rev):
        raise DesignError('REVISION_EXISTS','Keep existing work. Use --revision auto or the proposed name.',
                          revision=rev,suggested_revision=available())
    src=folder/'brief.json'
    if not src.is_file():
        raise DesignError('MISSING_BRIEF','Use tuligo evidence on original files and write brief.json.')
    fingerprint=sha(src)
    brief=read(src)
    v,evidence,scans,q,report=arch_preflight.prepare(folder,brief)
    out=folder/rev
    out.mkdir(exist_ok=False)
    inputs=out/'sources';inputs.mkdir()
    marker=folder/'start.json'
    if marker.exists():shutil.copyfile(marker,out/'start.json')
    originals={'brief.json':fingerprint}
    originals.update({s['file']:s['sha256'] for s in scans.values()})
    for name,expected in originals.items():
        shutil.copyfile(folder/name,inputs/name)
        if sha(inputs/name)!=expected:
            raise RuntimeError('Inputs changed during preflight: '+name)
    write(out/'preflight.json',report)
    write(out/'evidence.json',dict(scans=scans,parameters=evidence))
    write(out/'layout.json',dict(title=brief['title'],frame='m / Z up / ground=0 / entrance -Y',
        schedule=q,column_centres=[[k,float(x),float(y)] for k,x,y in arch_build.grid(q)],
        defaults_assumed=sorted(set(q)-set(v)-{'head','roof_z','x_pitch','y_pitch'}),
        estimate_notes=brief.get('notes',[])))
    write(out/'checks.json',arch_build.checks(v,q,brief.get('extra_checks',[])))
    cycle.freeze(SimpleNamespace(rules=out/'checks.json',lock=out/'contract.lock.json',inputs=list(inputs.iterdir())))
    t1=time.perf_counter()
    stats=arch_build.assembly(q,out)
    t2=time.perf_counter()
    print('MODEL',stats,now(),flush=True)
    settings=brief.get('visual',{})
    try:
        shots,corners,review=arch_review.inspect(out,q,settings)
    except ValueError as exc:
        if (out/'envelope-failure.json').exists():
            raise DesignError('MESH_ENVELOPE','Review platform offsets and trim at extreme nodes, then use another revision.',
                              revision=rev,**read(out/'envelope-failure.json')) from exc
        if (out/'sightlines.json').exists():
            raise DesignError('MESH_CLEARANCE','Review mesh intersections and assumed core dimensions. Use another revision.',
                              revision=rev,conflicts=read(out/'sightlines.json')['forbidden_overlaps'][:5]) from exc
        raise
    arch_review.viewer(out/'index.html',out/'Building.glb',brief['title'],corners,stats)
    arch_scene.paving(q)
    arch_mesh.export(out/'Plant.glb')
    t3=time.perf_counter()
    record=dict(revision=rev,mode=mode,profile=profile,started=timestamp,model=stats,preparation_s=t1-start_clock,geometry_s=t2-t1,
        building_ready_s=t2-start_clock,review_viewer_site_s=t3-t2,warnings=review['warnings'],views=[],
        script_sha256={p.name:sha(p) for p in [*S.glob('arch_*.py'),S/'building.py',S/'arch_view.html',S/'proof.py']})
    from tuligo.engine import proof
    runtime=proof.Runtime(offline=True)
    audit_hash=sha(out/'Plant.glb')
    for i,(label,shot) in enumerate(shots.items()):
        vf=out/label;vf.mkdir()
        for item in ['Plant.glb','checks.json','contract.lock.json']:
            shutil.copyfile(out/item,vf/item)
        lights=settings.get('lights',{}).get(label,{})
        if set(lights)-{'azimuth_deg','elevation_deg','sun_from_right'}:raise ValueError('Lighting keys required')
        shot.update(lights)
        shifts=arch_scene.environment(vf,shot,corners,settings,profile=profile,q=q,view_index=i)
        w,spp=([(3840,256),(2880,160)][i] if mode=='full' else (1280,16))
        cmd=[str(vf),'--series','Built','--rounds','1',
             '--audit','--sources',str(inputs),'--full-recompute']
        if mode=='model':cmd.append('--audit-only')
        else:cmd+=['--width',str(w),'--spp',str(spp),'--record-proof']
        t=time.perf_counter()
        proof.execute(proof.options(cmd),runtime)
        duration=time.perf_counter()-t
        rounds=vf/'rounds'
        audit=read(rounds/'Built-audit.json')
        if audit['scene_sha256']!=audit_hash or audit['summary']['counts']['match']!=len(audit['rules']):
            raise RuntimeError('Unverified geometry')
        item=dict(label=label,seconds=duration,finished=now(),passed=len(audit['rules']),site_adjustments=shifts)
        if mode!='model':
            trace=read(rounds/'Built1.json')
            quality=read(rounds/'Built1-quality.json')
            if trace['retone'] or trace['spp']!=spp or trace['width']!=w:raise RuntimeError('Unexpected image')
            item.update(trace=trace,frame=quality['frame'])
            if quality['frame']['clipped']>.012 or quality['frame']['crushed']>.065 or quality['structure']['span']<.135:
                record['warnings'].append(dict(camera=label,review='exposure or low structure contrast'))
            for suffix,ext in [('.png','.png'),('-view.jpg','.jpg'),('-details.jpg','-detail.jpg')]:
                shutil.copyfile(rounds/('Built1'+suffix),out/(label+ext))
        record['views'].append(item)
        if mode=='model':break
    for name in ['building.py','arch_view.html',*[p.name for p in S.glob('arch_*.py')]]:
        (out/'generator').mkdir(exist_ok=True)
        shutil.copyfile(S/name,out/'generator'/name)
    script='''$ErrorActionPreference = "Stop"
$rev = "rerun-" + (Get-Date -Format "yyyyMMdd-HHmmss")
tuligo build (Join-Path $PSScriptRoot "sources") --revision $rev --mode MODE_ARGS
if ($LASTEXITCODE -ne 0) { throw "Tuligo failed" }
'''
    (out/'rebuild.ps1').write_text(script.replace('MODE_ARGS',mode+(' --profile park' if profile else '')),'utf-8')
    record.update(end=now(),run_s=time.perf_counter()-start_clock,building_sha256=sha(out/'Building.glb'),
                  delivery_allowed=False,delivered=False,approved_level=None)
    if marker.exists():record['elapsed_from_research_s']=time.time()-read(marker)['unix']
    write(out/'timing.json',record)
    note=[brief['title'],'内部工作版本，未经等级验收。正式交付需通过 tuligo deliver。','',
          '采用 Tuligo 参数化外观模型。单位为米，地面标高为零。可用浏览器打开 index.html 内部检查。',
          'Building.glb 是可独立打开的建筑，配景与光追贴图在成图时加载。bounds.svg 是三个方向的节点包围框示意。',
          '查阅 sources/brief.json 获取可编辑的参数、取值依据和假设。evidence.json 列出源数据与标注位置。',
          '双机位检查仅覆盖指定构件的取样视线、几何边界和指定碰撞对。工程施工与结构判断仍需完整图纸和专业复核。',
          '在已安装对应版本 Tuligo 的机器上运行 rebuild.ps1 可生成新修订。generator 保存本次新增模块的源码快照。','']
    notes=brief.get('notes',[])
    note.extend(notes.values() if isinstance(notes,dict) else notes)
    note.extend(src['ref'] for src in brief.get('sources',{}).values())
    note.extend(['','时长与检查见 timing.json。完整计时含资料检索的前提是检索前已运行 start。'])
    (out/'Readme.txt').write_text('\n'.join(note),'utf-8-sig')
    # A build checks construction constraints only. Never archive unreviewed sources or previews.
    return dict(revision=rev,mode=mode,folder=str(out),bundle=None,
                delivery_allowed=False,delivered=False,approved_level=None,
                scope='Working revision only. Use reconstruct, accept and deliver before handoff.',
                checks=[v['passed'] for v in record['views']],warnings=record['warnings'],
                images=[v['label']+'.png' for v in record['views']] if mode!='model' else [])

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('command',choices=['start','run'])
    p.add_argument('folder',type=Path)
    p.add_argument('--revision',default='v1')
    p.add_argument('--mode',choices=['model','preview','full'],default='full')
    args=p.parse_args()
    if args.command=='start':start(args.folder.resolve())
    else:run(args.folder.resolve(),args.revision,args.mode)

