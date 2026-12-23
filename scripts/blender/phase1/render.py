"""QA renders of the exported GLBs (so the embedded textures are what gets judged).

    blender -b --factory-startup -P scripts/blender/phase1/render.py -- BODY.glb OUTDIR [--samples N] [--width W] [VIEW ...]

Module 04 comes from BODY.glb; the frame, wheels and drivetrain come from assets/models for context."""
import math
import os
import sys

import bpy
from mathutils import Vector

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
# name: (camera position, target, lens mm); Blender axes, front is -Y
VIEWS = {
    'front34': ((4.6, -5.4, 2.1), (0.0, -0.15, 1.05), 55),
    'side': ((8.6, 0.0, 1.25), (0.0, 0.0, 1.05), 62),
    'side_left': ((-8.6, 0.0, 1.25), (0.0, 0.0, 1.05), 62),
    'rear': ((-2.7, 6.6, 1.9), (0.0, 0.6, 1.05), 58),
    'arch': ((2.55, -2.45, 0.95), (0.93, -1.10, 0.74), 62),
    'seam': ((2.20, 0.25, 1.05), (0.95, -0.75, 0.85), 55),
    'top': ((3.0, -3.0, 6.0), (0.0, 0.0, 1.4), 55),
    'cab': ((0.45, -0.75, 1.75), (-0.75, -1.65, 1.05), 22),
}


def main():
    args = sys.argv[sys.argv.index('--') + 1:]

    def opt(name, default):
        if name in args:
            i = args.index(name)
            v = int(args[i + 1])
            del args[i:i + 2]
            return v
        return default

    samples, width = opt('--samples', 64), opt('--width', 1600)
    body, out, views = args[0], args[1], args[2:] or list(VIEWS)
    bpy.ops.wm.read_factory_settings(use_empty=True)
    models = os.path.join(ROOT, 'assets', 'models')
    for path in [body] + [os.path.join(models, f) for f in ('01_frame_suspension.glb', '03_transmission_drivetrain.glb')]:
        bpy.ops.import_scene.gltf(filepath=path)
    for o in bpy.data.objects:
        if o.name.startswith('Col_'):
            o.hide_render = True
    scene = bpy.context.scene

    world = bpy.data.worlds.new('sky')
    scene.world = world
    world.use_nodes = True
    bg = next(n for n in world.node_tree.nodes if n.type == 'BACKGROUND')
    bg.inputs['Color'].default_value = (.50, .60, .75, 1)
    bg.inputs['Strength'].default_value = .75
    for name, rot, power in (('sun', (48, 0, 35), 3.2), ('fill', (60, 0, -125), 1.1)):
        light = bpy.data.lights.new(name, 'SUN')
        light.energy = power
        light.angle = math.radians(3)
        light.color = (1.0, .95, .88) if name == 'sun' else (.85, .9, 1.0)
        o = bpy.data.objects.new(name, light)
        o.rotation_euler = [math.radians(a) for a in rot]
        scene.collection.objects.link(o)
    bpy.ops.mesh.primitive_plane_add(size=60, location=(0, 0, -.002))
    ground = bpy.context.object
    mat = bpy.data.materials.new('ground')
    mat.use_nodes = True
    bsdf = next(n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
    bsdf.inputs['Base Color'].default_value = (.16, .15, .14, 1)
    bsdf.inputs['Roughness'].default_value = .95
    ground.data.materials.append(mat)

    cam = bpy.data.cameras.new('cam')
    co = bpy.data.objects.new('cam', cam)
    scene.collection.objects.link(co)
    scene.camera = co
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.seed = 0
    scene.render.resolution_x, scene.render.resolution_y = width, width * 5 // 8
    scene.render.image_settings.file_format = 'JPEG'
    scene.render.image_settings.quality = 82
    for v in views:
        at, target, lens = VIEWS[v]
        cam.lens = lens
        cam.clip_start = .05
        co.location = at
        co.rotation_euler = (Vector(target) - Vector(at)).to_track_quat('-Z', 'Y').to_euler()
        scene.render.filepath = os.path.join(out, 'blender_paint_%s.jpg' % v)
        bpy.ops.render.render(write_still=True)
        print('rendered', scene.render.filepath, flush=True)


main()
