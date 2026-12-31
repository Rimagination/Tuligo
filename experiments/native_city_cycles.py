"""Optional Blender comparison. Only takes a completed native city folder and an output PNG."""
import json
import math
from pathlib import Path
import sys
from time import perf_counter

import bpy
from mathutils import Vector

root, png = (Path(s).resolve() for s in sys.argv[sys.argv.index("--") + 1:])
if png.exists():
    raise FileExistsError(png)
project = json.loads((root / "render/project.json").read_text(encoding="utf-8"))
shot, art = project["shot"], project["art"]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "CYCLES"
prefs = bpy.context.preferences.addons["cycles"].preferences
prefs.compute_device_type = "OPTIX"
prefs.get_devices()
devices = []
for device in prefs.devices:
    device.use = device.type == "OPTIX"
    if device.use:
        devices.append(device.name)
if not devices:
    raise RuntimeError("OptiX GPU unavailable, no CPU fallback")
scene.cycles.device = "GPU"
scene.cycles.samples = project["spp"]
scene.cycles.use_adaptive_sampling = False
scene.cycles.use_denoising = True
scene.cycles.denoiser = "OPTIX"
scene.render.resolution_x = project["width"]
scene.render.resolution_y = project["height"]
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = "PNG"
scene.render.filepath = str(png)
scene.view_settings.view_transform = "AgX"
scene.view_settings.exposure = math.log2(art["exposure"])
start = perf_counter()
if "FINISHED" not in bpy.ops.import_scene.gltf(filepath=str(root / "city.glb")):
    raise RuntimeError("GLB import failed")
imported = perf_counter()
triangles = sum(len(obj.data.loop_triangles) for obj in scene.objects if obj.type == "MESH")

def add(name, data, axis):
    obj = bpy.data.objects.new(name, data)
    scene.collection.objects.link(obj)
    obj.rotation_euler = Vector(axis).to_track_quat("-Z", "Y").to_euler()
    return obj

camera = bpy.data.cameras.new("Camera")
camera.sensor_fit = "HORIZONTAL"
camera.sensor_width = shot["sensor_mm"]
camera.lens = shot["lens_mm"]
camera.clip_start = 0.1
camera.clip_end = 10000
scene.camera = add("Camera", camera, Vector(shot["target_m"]) - Vector(shot["eye_m"]))
scene.camera.location = shot["eye_m"]
sun = bpy.data.lights.new("Sun", type="SUN")
a = math.radians(shot["azimuth_deg"])
e = math.radians(shot["elevation_deg"])
add("Sun", sun, (-math.cos(a) * math.cos(e), -math.sin(a) * math.cos(e), -math.sin(e)))
sun.angle = math.radians(art["sun_angle"])
sun.energy = art["direct"]
warm = art.get("warmth", 0.6)
sun.color = (1.0, 0.94 - 0.29 * warm, 0.88 - 0.51 * warm)

# Approximate Waterframe's altitude gradient. The sun halo, BSDF and film response differ.
world = scene.world = bpy.data.worlds.new("Daylight")
world.use_nodes = True
nodes, links = world.node_tree.nodes, world.node_tree.links
coord = nodes.new("ShaderNodeTexCoord")
split = nodes.new("ShaderNodeSeparateXYZ")
links.new(coord.outputs["Generated"], split.inputs[0])
scale = nodes.new("ShaderNodeMath")
scale.operation = "MULTIPLY_ADD"
scale.inputs[1].default_value = 0.5
scale.inputs[2].default_value = 0.5
links.new(split.outputs["Z"], scale.inputs[0])
gradient = nodes.new("ShaderNodeValToRGB")
ramp = gradient.color_ramp.elements
ramp[0].position = 0.499
ramp[0].color = (0.074, 0.087, 0.086, 1)
for z in (0, 0.025, 0.1, 0.3, 0.6, 1):
    point = ramp[-1] if z == 1 else ramp.new((1 + z) / 2)
    point.color = tuple(art["fill"] * (lo + (hi - lo) * z ** 0.41)
                        for lo, hi in zip((0.84, 0.908, 0.982), (0.125, 0.289, 0.565))) + (1,)
links.new(scale.outputs[0], gradient.inputs[0])
links.new(gradient.outputs["Color"], nodes["Background"].inputs["Color"])
before = perf_counter()
bpy.ops.render.render(write_still=True)
print("CITY_METRICS", json.dumps(dict(version=bpy.app.version_string, devices=devices,
      triangles=triangles, import_s=imported - start, render_s=perf_counter() - before)))
