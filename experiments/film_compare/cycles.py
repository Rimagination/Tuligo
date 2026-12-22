"""blender -b --factory-startup -t ... --python-exit-code 1 -P cycles.py -- mode count"""
import bpy,os,sys,math,json,time,hashlib
from pathlib import Path
from mathutils import Vector
import numpy as np

root=Path(os.environ['FBC'])
mode,total,*names=sys.argv[sys.argv.index('--')+1:]
total=int(total)
def read(p):return json.loads(p.read_bytes())
def save(p,data):p.write_text(json.dumps(data,indent=2),encoding='utf8')
def hdri(scene,art):
    # Inverse Blender equirectangular mapping in engineering Z-up coordinates.
    h,w=1024,2048
    lat=((np.arange(h,dtype=np.float32)+.5)/h-.5)[:,None]*np.pi
    az=(.5-(np.arange(w,dtype=np.float32)+.5)/w)*2*np.pi
    x,y,z=np.cos(lat)*np.cos(az),np.cos(lat)*np.sin(az),np.sin(lat)
    image=np.ones((h,w,4),np.float32)
    image[:,:,:3]=art['fill']*(.85+.15*z[:,:,None])
    def dot(t):return t[0]*x+t[1]*y+t[2]*z
    for box in art['softboxes']:
        a,e=np.deg2rad([box['azimuth_deg'],box['elevation_deg']])
        axis=np.array([math.cos(a)*math.cos(e),math.sin(a)*math.cos(e),math.sin(e)])
        right=np.array([-math.sin(a),math.cos(a),0.])
        hw,hh=np.tan(np.deg2rad(box['size_deg'])*.5)
        d=dot(axis)
        edge=np.maximum(abs(dot(right/hw)),abs(dot(np.cross(axis,right)/hh)))
        f=np.clip(32*(1-edge/np.maximum(d,1e-9)),0,1)*(d>0)
        image[:,:,:3]+=f[:,:,None]*np.array(box['radiance'])
    hdr=bpy.data.images.new('Studio',width=w,height=h,float_buffer=True)
    hdr.colorspace_settings.name='Non-Color'
    hdr.pixels.foreach_set(image.ravel())
    hdr.update()
    scene.world=bpy.data.worlds.new('Studio')
    scene.world.use_nodes=True
    tree=scene.world.node_tree
    env=tree.nodes.new('ShaderNodeTexEnvironment')
    env.image=hdr
    tree.links.new(env.outputs[0],tree.nodes['Background'].inputs['Color'])
    scene.world.cycles.sampling_method='MANUAL'
    scene.world.cycles.sample_map_resolution=2048

def setup(item,cfg,dest,fresh=False):
    if not fresh:
        bpy.ops.wm.read_factory_settings(use_empty=True)
    prefs=bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type='OPTIX'
    prefs.refresh_devices()
    for d in prefs.devices:d.use=(d.type=='OPTIX')
    devices=[d.name for d in prefs.devices if d.use]
    assert len(devices)==1 and '4070' in devices[0],devices
    path=Path(cfg['source'])/'model.glb'
    if not fresh:
        assert hashlib.sha256(path.read_bytes()).hexdigest()==cfg['sha256']
    scene=bpy.context.scene
    scene.render.engine='CYCLES'
    scene.cycles.device='GPU'
    scene.cycles.use_denoising=True
    scene.cycles.denoiser='OPTIX'
    scene.cycles.use_auto_tile=False
    scene.cycles.denoising_use_gpu=True
    scene.cycles.denoising_input_passes='RGB_ALBEDO_NORMAL'
    scene.cycles.max_bounces=8
    scene.cycles.diffuse_bounces=4
    scene.cycles.glossy_bounces=4
    scene.render.use_persistent_data=False
    scene.render.resolution_percentage=100
    scene.render.image_settings.file_format='PNG'
    scene.render.image_settings.color_depth='16'
    scene.render.image_settings.color_mode='RGB'
    scene.render.image_settings.compression=15
    scene.render.film_transparent=False
    scene.render.dither_intensity=0
    scene.view_settings.view_transform='AgX'
    scene.view_settings.look='AgX - Medium High Contrast'
    scene.view_settings.exposure=float(os.getenv('BEXPOSURE','0'))
    art=cfg['art']
    bpy.ops.import_scene.gltf(filepath=str(path),import_shading='NORMALS',merge_vertices=False)
    objs=[o for o in scene.objects if o.type=='MESH']
    count=sum(len(o.data.polygons) for o in objs)
    assert count=={'planter':89344,'sofa':612624}[item],count
    box=np.array([o.matrix_world@Vector(v) for o in objs for v in o.bound_box])
    low,high=box.min(0),box.max(0)
    span=max(.1,float(np.linalg.norm(high-low)))
    x,y,_=(high+low)/2
    bpy.ops.mesh.primitive_plane_add(size=80*span,location=(x,y,low[2]-span*1.e-5))
    mat=bpy.data.materials.new('StudioFloor')
    mat.use_nodes=True
    shader=mat.node_tree.nodes.get('Principled BSDF')
    shader.inputs['Base Color'].default_value=(*art['studio_set']['floor_rgb'],1.)
    shader.inputs['Roughness'].default_value=art['studio_set']['roughness']
    bpy.context.object.data.materials.append(mat)
    hdri(scene,art)
    cam=bpy.data.objects.new('Camera',bpy.data.cameras.new('Camera'))
    scene.collection.objects.link(cam)
    scene.camera=cam
    cam.data.sensor_fit='HORIZONTAL'
    cam.data.clip_start=.001
    cam.data.clip_end=1000
    scene.view_layers[0].cycles.denoising_store_passes=False
    raw=None
    if not fresh:
        scene.use_nodes=True
        tree=scene.node_tree
        raw=tree.nodes.new('CompositorNodeOutputFile')
        raw.base_path=str(dest)
        raw.format.file_format='PNG'
        raw.format.color_mode='RGB'
        raw.format.color_depth='16'
        raw.format.compression=15
        tree.links.new(tree.nodes['Render Layers'].outputs['Noisy Image'],raw.inputs[0])
    save(dest/'settings.json',dict(blender=bpy.app.version_string,devices=devices,backend=prefs.compute_device_type,
         objects=len(objs),triangles=count,materials=[m.name for m in bpy.data.materials],source_sha256=cfg['sha256'],
         denoiser=scene.cycles.denoiser,gpu_denoise=scene.cycles.denoising_use_gpu,
         exposure=scene.view_settings.exposure,view=scene.view_settings.look,
         cpu_threads=scene.render.threads,thread_mode=scene.render.threads_mode,
         persistent=scene.render.use_persistent_data,png_depth=scene.render.image_settings.color_depth,
         max_bounces=scene.cycles.max_bounces,compression=scene.render.image_settings.compression))
    return scene,cam,raw

def render(item):
    cfg=read(root/item/'config.json')
    dest=root/item/mode
    dest.mkdir()
    fresh=mode.startswith('fresh')
    if fresh:
        assert hashlib.sha256((Path(cfg['source'])/'model.glb').read_bytes()).hexdigest()==cfg['sha256']
    else:
        scene,cam,raw=setup(item,cfg,dest)
    for rep in range(-1,total):
        for name,c in cfg['shots'].items():
            if rep<0 and name!='hero':continue
            if fresh:
                bpy.ops.wm.read_factory_settings(use_empty=True)
                begin=time.perf_counter()
                scene,cam,raw=setup(item,cfg,dest,True)
            f=c['shot']
            cam.location=f['eye_m']
            cam.rotation_euler=(Vector(f['target_m'])-cam.location).to_track_quat('-Z','Y').to_euler()
            cam.data.lens=f['lens_mm']
            cam.data.sensor_width=f['sensor_mm']
            scale=4 if rep<0 or mode.startswith('probe') else 1
            scene.render.resolution_x=c['width']//scale
            scene.render.resolution_y=c['height']//scale
            cy=scene.cycles
            cy.samples=16 if scale!=1 else c['spp']
            cy.use_adaptive_sampling=not mode.startswith('fixed') or name=='macro'
            cy.adaptive_min_samples=128 if name=='macro' and mode.startswith('fixed') else 0
            cy.adaptive_threshold=.035 if name=='macro' and mode.startswith('fixed') else float(os.getenv('BNOISE','.035'))
            tag='warmup' if rep<0 else name+str(rep)
            bpy.context.view_layer.update()
            height=scene.render.resolution_y
            scene.render.filepath=str(dest/(tag+'.png'))
            if raw:
                raw.file_slots[0].path=tag+'-raw-'
            start=time.perf_counter()
            bpy.ops.render.render(write_still=True)
            elapsed=time.perf_counter()-start
            assert (dest/(tag+'.png')).exists()
            if raw:
                assert (dest/(tag+'-raw-0001.png')).exists()
            save(dest/(tag+'.json'),dict(wall_s=elapsed,setup_s=start-begin if fresh else None,
                 to_png_s=elapsed+start-begin if fresh else None,spp=cy.samples,adaptive=cy.use_adaptive_sampling,
                 threshold=cy.adaptive_threshold,min_samples=cy.adaptive_min_samples,
                 width=scene.render.resolution_x,height=height))
            print('MEASURE',item,tag,elapsed,flush=True)
for name in names or ['planter','sofa']:
    render(name)
