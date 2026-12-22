"""Shared Blender helpers for the Bukhanka phases (PLAN section 6): audits, overlaps, renders, export."""
import os
import re
import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
MODULES = {'01': ('01_Frame_Suspension', '01_frame_suspension.glb', 75000), '02': ('02_Engine_UMZ417', '02_engine_umz417.glb', 50000),
           '03': ('03_Transmission_Drivetrain', '03_transmission_drivetrain.glb', 42000),
           '04': ('04_Body_Bukhanka', '04_body_bukhanka.glb', 60000), '05': ('05_Wiring_Electrical', '05_wiring_electrical.glb', 6000),
           '06': ('06_Tools_Backpack_Workshop', '06_tools_backpack_workshop.glb', 18000)}


def world(o):
    """True world matrix even for objects in hidden collections."""
    m = o.matrix_parent_inverse @ o.matrix_basis if o.parent else o.matrix_basis
    return world(o.parent) @ m if o.parent else m


def tris(o):
    return sum(len(p.vertices) - 2 for p in o.data.polygons)


def tri_report():
    r = {}
    for k, (c, _, budget) in MODULES.items():
        n = sum(tris(o) for o in bpy.data.collections[c].all_objects if o.type == 'MESH' and not o.name.startswith('Col_'))
        r[k] = (n, budget, 'OK' if n <= budget else 'OVER')
    return r


def mesh_health(o):
    """ngons, loose verts, edges with >2 faces, open edges, zero faces, UV layer present, shells turned inside out."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    seen, inv = set(), 0
    for f0 in bm.faces:
        if f0 in seen:
            continue
        st, sh = [f0], []
        seen.add(f0)
        while st:
            f = st.pop()
            sh.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g not in seen:
                        seen.add(g)
                        st.append(g)
        if all(len(e.link_faces) == 2 for f in sh for e in f.edges):
            c = sh[0].verts[0].co
            v = sum((f.verts[0].co - c).dot((f.verts[i].co - c).cross(f.verts[i + 1].co - c)) for f in sh for i in range(1, len(f.verts) - 1))
            inv += v < 0
    r = dict(ngon=sum(len(f.verts) > 4 for f in bm.faces), loose=sum(not v.link_faces for v in bm.verts),
             nonman=sum(len(e.link_faces) > 2 for e in bm.edges), open=sum(len(e.link_faces) == 1 for e in bm.edges),
             zero=sum(f.calc_area() < 1e-10 for f in bm.faces), uv=bool(o.data.uv_layers), inverted=inv, tris=tris(o))
    bm.free()
    return r


def bvh(o, M=None):
    M = M or world(o)
    return BVHTree.FromPolygons([M @ v.co for v in o.data.vertices], [p.vertices[:] for p in o.data.polygons]), M


def overlaps(a, b, Ma=None, Mb=None):
    """Intersecting face pairs of two objects and the box around them."""
    ta, Ma = bvh(a, Ma)
    tb, _ = bvh(b, Mb)
    p = ta.overlap(tb)
    if not p:
        return 0, None
    c = [Ma @ a.data.polygons[i].center for i, _ in p]
    return len(p), tuple((round(min(v[k] for v in c), 3), round(max(v[k] for v in c), 3)) for k in range(3))


def move(names, d):
    """Shift objects (children follow) by a world vector."""
    for n in names if not isinstance(names, str) else [names]:
        o = bpy.data.objects[n]
        o.matrix_world = Matrix.Translation(Vector(d)) @ world(o)


def new_part(name, coll='04_Body_Bukhanka', loc=(0, 0, 0)):
    """Mesh object ready for Mesh.write(); reuses an object with that name."""
    o = bpy.data.objects.get(name)
    if o is None:
        o = bpy.data.objects.new(name, bpy.data.meshes.new(name))
        bpy.data.collections[coll].objects.link(o)
    o.matrix_world = Matrix.Translation(Vector(loc))
    return o


def set_origin(o, loc, rot=None):
    """Put the origin of `o` at a world point without moving its mesh or its children."""
    kids = {c: world(c) for c in o.children}
    old = world(o)
    new = Matrix.Translation(Vector(loc)) @ (rot or Matrix())
    o.data.transform(new.inverted() @ old)
    o.matrix_world = new
    bpy.context.view_layer.update()
    for c, m in kids.items():
        c.matrix_parent_inverse = new.inverted()
        c.matrix_basis = m


def anchor(name, parent, loc, rot=None):
    """Anchor_* empty: marks a point the Rust code reads."""
    o = bpy.data.objects.get(name) or bpy.data.objects.new(name, None)
    p = bpy.data.objects[parent]
    for c in list(o.users_collection):
        c.objects.unlink(o)
    p.users_collection[0].objects.link(o)
    o.empty_display_size = .03
    o.parent = p
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = world(p).inverted() @ (Matrix.Translation(Vector(loc)) @ (rot or Matrix()))
    return o


def remove(names):
    """Delete objects with all their children."""
    for n in names:
        o = bpy.data.objects.get(n)
        if o:
            for c in [*o.children_recursive, o]:
                bpy.data.objects.remove(c)


# ---------------------------------------------------------------- QA renders
def qa_light():
    sc = bpy.context.scene
    for n, loc, e, sz in (('QA_Key', (4, -6, 6), 900, 4), ('QA_Fill', (-6, -3, 3), 350, 5), ('QA_Rim', (-2, 6, 5), 600, 4)):
        if n not in bpy.data.objects:
            l = bpy.data.lights.new(n, 'AREA')
            l.energy, l.size = e, sz
            o = bpy.data.objects.new(n, l)
            sc.collection.objects.link(o)
            o.location = loc
            o.rotation_euler = (Vector((0, 0, 1)) - Vector(loc)).to_track_quat('-Z', 'Y').to_euler()


VIEWS = {'front_q': ((4.2, -5.2, 2.2), (0, -.2, 1.0)), 'rear_q': ((-4.4, 4.9, 2.3), (0, .1, 1.0)),
         'left_q': ((-4.4, -4.6, 1.9), (0, -.2, 1.0)), 'nose': ((1.2, -4.6, 1.3), (0, -1.9, 1.15)),
         'photo': ((2.35, -6.2, 1.72), (.35, -.6, 1.02)), 'cab': ((.615, -1.0, 1.62), (.35, -2.2, 1.25))}


def shot(path, loc, look, hide=None, only=None, lens=45, ortho=None, res=(1000, 720)):
    """Render from `loc` towards `look`. hide / only are regexes on object names. Tools are always hidden."""
    sc = bpy.context.scene
    qa_light()
    c = bpy.data.objects.get('QA_Cam')
    if not c:
        c = bpy.data.objects.new('QA_Cam', bpy.data.cameras.new('QA_Cam'))
        sc.collection.objects.link(c)
    c.location = loc
    c.rotation_euler = (Vector(look) - Vector(loc)).to_track_quat('-Z', 'Y').to_euler()
    c.data.type, c.data.lens, c.data.clip_start = ('ORTHO' if ortho else 'PERSP'), lens, .02
    if ortho:
        c.data.ortho_scale = ortho
    sc.camera = c
    sc.render.resolution_x, sc.render.resolution_y = res
    sc.render.resolution_percentage = 100
    saved = {}
    for o in sc.objects:
        if o.type == 'MESH' and (re.match(r'(Tool_|Item_|Lamp_|Part_Jack|Part_Toolbox|Part_Backpack)', o.name) or
                                 (hide and re.search(hide, o.name)) or (only and not re.search(only, o.name))):
            saved[o] = o.hide_render
            o.hide_render = True
    sc.render.filepath = os.path.abspath(path)
    bpy.ops.render.render(write_still=True)
    for o, v in saved.items():
        o.hide_render = v


def clean_qa():
    for o in [o for o in bpy.data.objects if o.name.startswith('QA_')]:
        bpy.data.objects.remove(o)


# ---------------------------------------------------------------- export
def export_module(key, out_dir=None):
    """Write one module GLB: its collection plus the matching Col_* children, nothing else."""
    coll, fn, _ = MODULES[key]
    path = os.path.join(out_dir or os.path.join(ROOT, 'assets', 'models'), fn)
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
    vl.update()
    objs = list(bpy.data.collections[coll].all_objects)
    objs += [c for c in col.all_objects if c.parent in objs]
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
    col.hide_viewport, hid.exclude, hid.hide_viewport = saved
    return path, len(objs)
