"""Create an immutable production and independently reviewable evidence. No automatic approvals."""
import argparse
from tuligo import api
from tuligo.engine.camera import read,save
from study import root

def build(subject,tag,previous=None,changes=None):
    home=root/subject
    run=home/tag
    print('Building',subject,tag,flush=True)
    if not (run/'production.json').exists():
        prev=home/previous if previous else None
        task=home/'task.json'
        if prev:
            if not changes:
                raise ValueError('Describe the changes to the previous production')
            updated=dict(read(task),changes=changes)
            task=home/(tag+'-task.json')
            save(task,updated)
        problems=api.produce(task,check=True,previous=prev)['blockers']
        if problems:
            raise ValueError(problems)
        p=api.produce(task,run,verify=True,previous=prev)
        print(p['stage'],p['measurements'],p['blockers'],flush=True)
    if read(run/'production.json')['record']['blockers']:
        raise ValueError('Production blocked')
    rev=run/'revision'
    if not rev.exists():
        r=api.reconstruct(home/'plan.json',rev,scene=run/'model.glb',art=run/'art.json',
                          target='final',budget=20000000,render=True,spp=512,
                          previous=home/previous/'revision' if previous else None)
        print(subject,r.get('stage'),r.get('blockers'),flush=True)

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('tag')
    parser.add_argument('subjects',nargs='*')
    parser.add_argument('--previous')
    parser.add_argument('--changes')
    args=parser.parse_args()
    for subject in args.subjects or ['planter','sofa']:
        build(subject,args.tag,args.previous,args.changes)
