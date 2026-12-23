"""Phase 0D runner.  blender -b IN.blend -P phase0d/build.py -- OUT.blend [step ...] [--accept] [--export DIR]

IN is the finished Phase 0C file (kept as assets/models/uaz452_master_pre0D.blend). Steps run in the order listed in
STEPS (none when OUT is `-`, to check or export a finished file)."""
import importlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
STEPS = ('s1_hand', 's2_containers', 's3_jacks', 's4_new', 's5_anchors')
import bpy  # noqa: E402

import uaz_tools as T  # noqa: E402

# file -> root object; the GLB root sits at the origin because code places lamps and jacks
ROOTS = {'jack_bottle_5t.glb': 'Tool_BottleJack_5T', 'jack_floor_trolley.glb': 'Tool_FloorJack_Trolley',
         'lamp_enamel_pendant.glb': 'Lamp_Ceiling_EnamelPendant', 'lamp_fluorescent_t8.glb': 'Lamp_Wall_FluorescentT8',
         'lamp_pit_bulkhead.glb': 'Lamp_Pit_BulkheadCage', 'lamp_tripod_halogen.glb': 'Lamp_Tripod_HalogenTwin'}


def export_root(root, path):
    """One lamp or jack: the root, its children and their Col_*, with the root location zeroed for the export."""
    vl = bpy.context.view_layer
    lc = {}

    def walk(l):
        lc[l.name] = l
        for k in l.children:
            walk(k)
    walk(vl.layer_collection)
    col, hid = bpy.data.collections['COL_Colliders'], lc['COL_Colliders']
    saved = (col.hide_viewport, hid.exclude, hid.hide_viewport)
    col.hide_viewport, hid.exclude, hid.hide_viewport = False, False, False
    r = bpy.data.objects[root]
    at = r.location.copy()
    r.location = (0, 0, 0)
    vl.update()
    objs = [r, *r.children_recursive]
    for o in bpy.context.selected_objects:
        o.select_set(False)
    state = {}
    for o in objs:
        state[o] = (o.hide_get(), o.hide_viewport)
        o.hide_viewport = False
        o.hide_set(False)
        o.select_set(True)
    props = bpy.ops.export_scene.gltf.get_rna_type().properties
    kw = dict(filepath=path, export_format='GLB', use_selection=True, export_apply=True, export_yup=True, export_cameras=False,
              export_lights=False, export_animations=False, export_extras=False)
    bpy.ops.export_scene.gltf(**{k: v for k, v in kw.items() if k in props})
    for o, (h, hv) in state.items():
        o.select_set(False)
        o.hide_set(h)
        o.hide_viewport = hv
    r.location = at
    vl.update()
    col.hide_viewport, hid.exclude, hid.hide_viewport = saved
    return path, len(objs)


a = sys.argv[sys.argv.index('--') + 1:]
out, rest = a[0], a[1:]
exp = rest[rest.index('--export') + 1] if '--export' in rest else None
steps = [s for s in rest if not s.startswith('--') and s != exp]
for s in steps or ([] if out == '-' else STEPS):
    print('== step', s)
    importlib.import_module(s).run()
    bpy.context.view_layer.update()
if '--accept' in rest:
    importlib.import_module('check').run()
if out != '-':
    bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(out), copy=True)
if exp:
    os.makedirs(exp, exist_ok=True)
    print('export', T.export_module('06', exp))
    for fn, root in ROOTS.items():
        print('export', export_root(root, os.path.join(exp, fn)))
