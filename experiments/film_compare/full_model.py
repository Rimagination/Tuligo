"""Blender builds original mesh data from the recipe. A shared standalone PBR
baker only processes material parameters. Independent comparisons happen later."""
import json, os, time, sys, subprocess, gc
from pathlib import Path
import bpy
sys.path.insert(0,str(Path(__file__).resolve().parent))
import geometry as geo

root=Path(os.environ['FBC'])
runner=Path(os.environ['WATERFRAME'])
tick=time.perf_counter
mode, count, *keys=sys.argv[sys.argv.index('--')+1:]
def build_mat(name,paths):
    mat=bpy.data.materials.new(name)
    mat.use_nodes=True
    tree=mat.node_tree
    nodes=tree.nodes
    connect=tree.links.new
    shader=nodes.get('Principled BSDF')
    def image(path,color=False):
        texture=nodes.new('ShaderNodeTexImage')
        texture.image=bpy.data.images.load(str(path),check_existing=False)
        texture.image.colorspace_settings.name='sRGB' if color else 'Non-Color'
        return texture.outputs['Color']
    connect(image(paths[0],True),shader.inputs['Base Color'])
    split=nodes.new('ShaderNodeSeparateColor')
    connect(image(paths[1]),split.inputs[0])
    connect(split.outputs[1],shader.inputs['Roughness'])
    connect(split.outputs[2],shader.inputs['Metallic'])
    normal=nodes.new('ShaderNodeNormalMap')
    connect(image(paths[2]),normal.inputs['Color'])
    connect(normal.outputs['Normal'],shader.inputs['Normal'])
    return mat

def run(k,index):
    dest=root/k/mode/f'r{index}'
    dest.mkdir(parents=True)
    cfg=json.loads((root/k/'config.json').read_bytes())
    recipe=Path(cfg['source'])/'recipe.json'
    bpy.ops.wm.read_factory_settings(use_empty=True)
    gc.collect()
    start=tick()
    specs=json.loads(recipe.read_bytes())['parts']
    data={name:geo.generate(s) for name,s in specs.items()}
    arrays=tick()
    meshes={name:geo.install(name,a) for name,a in data.items()}
    bpy.context.view_layer.update()
    ready=tick()
    with (dest/'bake.log').open('wb') as out:
        subprocess.run([runner,'--bake-pbr',recipe,dest],check=True,stdout=out,stderr=subprocess.STDOUT)
    baked=tick()
    params=json.loads((dest/'maps.json').read_bytes())
    mats={name:build_mat(name,[dest/f for f in images]) for name,images in params['slots'].items()}
    for name,m in meshes.items():
        m.materials.append(mats[specs[name]['material']])
    bpy.context.view_layer.update()
    bound=tick()
    result=bpy.ops.export_scene.gltf(filepath=str(dest/'model.glb'),export_format='GLB',
        export_yup=True,export_texcoords=True,export_normals=True,export_tangents=True,
        export_materials='EXPORT',export_image_format='AUTO',export_animations=False,export_cameras=False,
        export_lights=False,export_apply=False,export_extras=False)
    end=tick()
    assert result=={'FINISHED'}
    row=dict(array_s=arrays-start,geometry_s=ready-start,baker_process_s=baked-ready,
        shared_bake_s=params['setup_s']+params['dispatch_s']+params['encode_s'],
        bind_s=bound-baked,export_s=end-bound,whole_s=end-start,
        without_baker_launch_or_transfer_s=(ready-start)+(end-baked)+params['setup_s']+params['dispatch_s']+params['encode_s'])
    (dest/'time.json').write_text(json.dumps(row,indent=2),encoding='utf-8')
    print('BLENDER PRODUCT',k,index,round(row['geometry_s'],4),round(row['whole_s'],4),flush=True)
    if not index:
        check=geo.compare(Path(cfg['source'])/'model.glb',data,meshes)
        (dest/'control.json').write_text(json.dumps(check,indent=2),encoding='utf-8')
for rep in range(int(count)):
    for key in (keys if rep%2==0 else reversed(keys)):
        run(key,rep)
