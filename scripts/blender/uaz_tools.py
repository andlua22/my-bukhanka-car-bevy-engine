"""Shared Blender helpers for the Bukhanka phases (PLAN section 6): audits, overlaps, renders, export."""
import itertools
import math
import os
import re
import bmesh
import bpy
import numpy as np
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


# ---------------------------------------------------------------- bolt holes and seating (PLAN 0C.3 / 0C.4)
#
# Everything works in the socket frame: origin on the bolt seat plane, +Z = outward bolt axis.  The part that is tested,
# cut and seated on is socket['hole_part'] if set (cut_hole(part=...) sets it), else socket.parent.
#
#   needs_hole(s)            False for U-bolt and hose clamp sockets
#   head_gap(s)              metres, + = head floats, - = head is sunk; NO_SURFACE: nothing under it
#                            None without a bolt, and for U-bolt and hose clamp sockets
#   seat_bolt(s)             moves the socket along its axis until the head rests on the surface; returns the move or None
#   hole_test(s)             (ok, info): centre rays against a ring at 1.0 d, plus walls facing the axis
#   cut_hole(s, through, part)  'cut' | 'boss' | 'kept' (kept = nothing changed: no hole needed, already there, or failed)
#   control_plate()          self test of the above on temporary plates
NOMINAL = {'M6': .006, 'M8': .008, 'M10': .010, 'M12': .012, 'M14': .014}
HOLE_MAT = 'MAT_Hole_Dark'
SEG = 12
NO_SURFACE = 9.999
DEBUG = bool(os.environ.get('HOLE_DEBUG'))  # print why a cut was refused
REACH = .16  # a surface farther than this from the seat plane does not count


def bolt_size(socket):
    """'M6' ... 'M14' from the socket name."""
    m = re.search(r'_(M\d+)_', socket.name)
    if not m or m.group(1) not in NOMINAL:
        raise ValueError('no bolt size in socket name ' + socket.name)
    return m.group(1)


def needs_hole(socket):
    return not re.search(r'U_?Bolt|HoseClamp', socket.name)


def hole_material():
    m = bpy.data.materials.get(HOLE_MAT)
    if m is None:
        m = bpy.data.materials.new(HOLE_MAT)
        m.use_nodes = True
        b = next(n for n in m.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
        b.inputs['Base Color'].default_value = (.012, .011, .010, 1)
        b.inputs['Roughness'].default_value = .85
        b.inputs['Metallic'].default_value = 0
        m.diffuse_color = (.012, .011, .010, 1)
    return m


def _hole_part(socket):
    n = socket.get('hole_part')
    o = bpy.data.objects.get(n) if n else socket.parent
    return o if o is not None and o.type == 'MESH' else None


def _sframe(socket):
    """World matrix of the socket without scale: socket coordinates <-> world."""
    M = world(socket)
    z = (M.to_3x3() @ Vector((0, 0, 1))).normalized()
    x = M.to_3x3() @ Vector((1, 0, 0))
    x = (x - z * x.dot(z)).normalized()
    F = Matrix((x, z.cross(x), z)).transposed().to_4x4()
    F.translation = M.translation
    return F


def _shell_ids(me):
    """Per vertex, the lowest vertex index of its connected shell."""
    e = np.empty(len(me.edges) * 2, dtype=np.int32)
    me.edges.foreach_get('vertices', e)
    e0, e1 = e[0::2], e[1::2]
    lab = np.arange(len(me.vertices), dtype=np.int64)
    while True:
        old = lab.copy()
        m = np.minimum(lab[e0], lab[e1])
        np.minimum.at(lab, lab[e0], m)
        np.minimum.at(lab, lab[e1], m)
        while True:
            jump = lab[lab]
            if np.array_equal(jump, lab):
                break
            lab = jump
        if np.array_equal(old, lab):
            return lab


class _Geo:
    """Triangles of one part near the socket axis, in socket coordinates."""

    def __init__(self, ob, socket, radius):
        me = ob.data
        M = np.array(_sframe(socket).inverted() @ world(ob))
        V = np.empty(len(me.vertices) * 3, dtype=np.float32)
        me.vertices.foreach_get('co', V)
        V = V.reshape(-1, 3).astype(np.float64) @ M[:3, :3].T + M[:3, 3]
        me.calc_loop_triangles()
        T = np.empty(len(me.loop_triangles) * 3, dtype=np.int32)
        me.loop_triangles.foreach_get('vertices', T)
        T = T.reshape(-1, 3)
        if np.linalg.det(M[:3, :3]) < 0:  # mirrored object
            T = T[:, ::-1]
        vshell = _shell_ids(me)
        # shells with a boundary edge are "open": no inside, every face is a sheet
        le = np.empty(len(me.loops), dtype=np.int32)
        me.loops.foreach_get('edge_index', le)
        ev = np.empty(len(me.edges) * 2, dtype=np.int32)
        me.edges.foreach_get('vertices', ev)
        use = np.bincount(le, minlength=len(me.edges))
        self.open = set(vshell[ev.reshape(-1, 2)[use == 1, 0]].tolist())
        P = V[T]  # (n, 3, 3)
        lo, hi = P[:, :, :2].min(1), P[:, :, :2].max(1)
        near = np.all((lo <= radius) & (hi >= -radius), 1)
        self.P, self.shell = P[near], vshell[T[near, 0]]
        self.V, self.allV = V, V
        self.allT, self.vshell = T, vshell
        a, b, c = self.P[:, 0], self.P[:, 1], self.P[:, 2]
        self.a, self.e1, self.e2 = a, b - a, c - a
        self.den = self.e1[:, 0] * self.e2[:, 1] - self.e2[:, 0] * self.e1[:, 1]
        self.ok = np.abs(self.den) > 1e-13
        self._bvh = None

    def hits(self, x, y):
        """All crossings of the line (x, y) parallel to the axis: (z, shell), unsorted."""
        x, y = x + 1.3e-6, y + .7e-6  # off the fan centres and edges
        dx, dy = x - self.a[:, 0], y - self.a[:, 1]
        den = np.where(self.ok, self.den, 1)
        u = (dx * self.e2[:, 1] - self.e2[:, 0] * dy) / den
        v = (self.e1[:, 0] * dy - dx * self.e1[:, 1]) / den
        m = self.ok & (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
        z = self.a[m, 2] + u[m] * self.e1[m, 2] + v[m] * self.e2[m, 2]
        return list(zip(z.tolist(), self.shell[m].tolist()))

    def intervals(self, x, y):
        """Material along the line (x, y): ({shell: [[lo, hi], ...]}, merged intervals); a sheet has lo == hi."""
        hit = {}
        for z, s in self.hits(x, y):
            hit.setdefault(s, []).append(z)
        per, iv = {}, []
        for s, zs in hit.items():
            zs.sort()
            u = [zs[0]]
            for z in zs[1:]:
                if z - u[-1] > 2e-6:
                    u.append(z)
            if s in self.open:
                per[s] = [[z, z] for z in u]
            else:
                per[s] = [[u[i], u[i + 1]] for i in range(0, len(u) - 1, 2)]
                if len(u) % 2:
                    per[s].append([u[-1], u[-1]])
            iv += [list(i) for i in per[s]]
        iv.sort()
        out = []
        for a, b in iv:
            if out and a <= out[-1][1] + 2e-5:
                out[-1][1] = max(out[-1][1], b)
            else:
                out.append([a, b])
        return per, out

    def solid(self, x, y):
        return self.intervals(x, y)[1]

    def under(self, x, y, start):
        """First surface at or below `start`; -inf if none."""
        return max((z for z, _ in self.hits(x, y) if z <= start), default=-math.inf)

    def bvh(self):
        if self._bvh is None:
            self._bvh = BVHTree.FromPolygons([Vector(p) for p in self.P.reshape(-1, 3)],
                                             [(3 * i, 3 * i + 1, 3 * i + 2) for i in range(len(self.P))])
        return self._bvh


def _circle(r, n, phase=.13):
    return [(r * math.cos(phase + 2 * math.pi * i / n), r * math.sin(phase + 2 * math.pi * i / n)) for i in range(n)]


def _bolt_head(socket):
    """(underside height, underside radius) of the bolt under `socket`, in socket coordinates; None without a bolt."""
    d = NOMINAL[bolt_size(socket)]
    for b in socket.children:
        if b.type != 'MESH' or not b.data.vertices:
            continue
        M = b.matrix_parent_inverse @ b.matrix_basis
        V = [M @ v.co for v in b.data.vertices]
        head = [v for v in V if math.hypot(v.x, v.y) > .62 * d]
        if not head:
            return 0.0, .9 * d
        z0 = min(v.z for v in head)
        return z0, max(math.hypot(v.x, v.y) for v in V if abs(v.z - z0) < 3e-4 and math.hypot(v.x, v.y) > .62 * d)
    return None


def _third(vals):
    vals = sorted(vals, reverse=True)
    return vals[min(2, len(vals) - 1)]


def _seat_level(geo, radii, d, n=8):
    """(level, support): the height, on the socket axis, of the surface a head of these radii rests on.

    The plate is the shell whose top under the ring lies nearest to the seat plane (so a dome or housing that reaches
    into part of the head does not count); material up to 0.95 d above it (pad, washer, rib, boss) lifts the seat, and
    so does any material that buries the whole ring.  The third highest sample counts, so one stray edge does not.  support = fraction of the ring that hits material there."""
    pts = [p for k, r in enumerate(radii) for p in _circle(r, n, .13 + k * math.pi / n)]
    tops, solids = {}, []
    for i, (x, y) in enumerate(pts):
        per, iv = geo.intervals(x, y)
        solids.append(iv)
        for s, spans in per.items():
            z = min((b for _, b in spans), key=abs)
            if abs(z) <= REACH:
                tops.setdefault(s, {})[i] = z
    if not tops:
        return None, 0
    enough = {s: t for s, t in tops.items() if len(t) >= 4} or tops
    plate = min(enough.values(), key=lambda t: (round(abs(_third(t.values())), 4), -len(t)))
    base = _third(plate.values())
    vals, over = [], []
    for i, iv in enumerate(solids):
        ref = plate.get(i, base)
        u = next((b for a, b in iv if a - 3e-5 <= ref <= b + 3e-5), None)
        if u is None:
            if i in plate:
                vals.append(plate[i])
            continue
        over.append(u)
        if u - ref <= .95 * d:
            vals.append(u)
        elif i in plate:
            vals.append(plate[i])
    # buried all round: the whole head would be inside the part, so come out of it
    buried = sum(u - base > .95 * d for u in over)
    if buried >= .9 * len(pts):
        vals = [u for u in over if u <= REACH] or vals
    level = _third(vals)
    return level, sum(abs(v - level) < .002 for v in vals) / len(pts)


def _head_radii(socket, head):
    d, r = NOMINAL[bolt_size(socket)], head[1]
    if bolt_size(socket) == 'M14':  # lug nut: its cone tip circle rests on the cone of the seat
        return (r * .995, r * .995)
    return (min(.8 * d, .9 * r), min(.98 * d, .97 * r))


def head_gap(socket):
    """Signed distance between the bolt head and the surface under it, metres (+ floating, - sunk)."""
    if not needs_hole(socket):  # U-bolts and hose clamps have no head to seat
        return None
    head = _bolt_head(socket)
    if head is None:
        return None
    ob = _hole_part(socket)
    if ob is None:
        return NO_SURFACE
    geo = _Geo(ob, socket, 2 * NOMINAL[bolt_size(socket)])
    lv = _seat_level(geo, _head_radii(socket, head), NOMINAL[bolt_size(socket)])[0]
    return NO_SURFACE if lv is None else head[0] - lv


def _move_socket(socket, dist):
    """Move a socket `dist` metres along its own axis (world)."""
    axis = (_sframe(socket).to_3x3() @ Vector((0, 0, 1))).normalized()
    P = (world(socket.parent) if socket.parent else Matrix()) @ socket.matrix_parent_inverse
    b = socket.matrix_basis.copy()
    b.translation = b.translation + P.to_3x3().inverted() @ (axis * dist)
    socket.matrix_basis = b


def seat_bolt(socket):
    """Move the socket (the bolt follows) so the head underside sits on the surface; metres moved, or None."""
    total = None
    for _ in range(4):
        gap = head_gap(socket)
        if gap is None or gap == NO_SURFACE:
            break
        total = total or 0
        if abs(gap) < 2e-5:
            break
        _move_socket(socket, -gap)
        total -= gap
    return total


# ---------------------------------------------------------------- hole test
def _plane_fit(pts, tol=5e-4):
    """Plane z = a + b x + c y carrying the most of `pts` (then the highest): (coeffs, inliers)."""
    P = np.array(pts)
    A = np.c_[np.ones(len(P)), P[:, 0], P[:, 1]]
    idx = np.array(list(itertools.combinations(range(len(P)), 3)))
    M = A[idx]
    ok = np.abs(np.linalg.det(M)) > 1e-7
    if not ok.any():
        return None, 0
    c = np.linalg.solve(M[ok], P[idx[ok], 2][:, :, None])[:, :, 0]
    c = c[np.hypot(c[:, 1], c[:, 2]) <= 1.2]
    if not len(c):
        return None, 0
    on = np.abs(A @ c.T - P[:, 2:3]) < tol  # (points, planes)
    n = on.sum(0)
    best = np.lexsort((c[:, 0], n))[-1]
    m = on[:, best]
    return np.linalg.lstsq(A[m], P[m, 2], rcond=None)[0], int(n[best])


def hole_test(socket):
    """(ok, info): is there a real hole on the socket axis?

    A ring of rays at 1.0 d finds the seat plane (at least 4 of 16 must lie on one plane); the centre rays must go at
    least 0.5 d deeper than it or miss everything; and at some depth at least 10 of 12 radial rays from the axis must hit
    a wall 0.4..0.9 d away that faces the axis."""
    if not needs_hole(socket):
        return True, {'skip': 'no hole needed'}
    ob = _hole_part(socket)
    if ob is None:
        return False, {'why': 'no mesh part'}
    d = NOMINAL[bolt_size(socket)]
    geo = _Geo(ob, socket, 2 * d)
    lv = _seat_level(geo, (d, d), d)[0]
    if lv is None:
        return False, {'why': 'no surface around the axis'}
    ring = [(x, y, geo.under(x, y, lv + .004)) for x, y in _circle(d, 16)]
    ring = [p for p in ring if p[2] > lv - 1.6 * d]
    c, n = _plane_fit(ring) if len(ring) >= 4 else (None, 0)
    if n < 4:
        return False, {'why': 'no seat around the axis', 'ring': n}
    a = float(c[0])
    plane = lambda x, y: a + float(c[1]) * x + float(c[2]) * y

    def centre(x, y):
        """Depth below the seat plane of the first material at or under it (what floats above it does not count)."""
        z = plane(x, y)
        top = max((hi for lo, hi in geo.solid(x, y) if lo <= z + 4e-4), default=-math.inf)
        return z - top
    depth = min(centre(x, y) for x, y in [(0, 0), *_circle(.3 * d, 6)])
    info = {'ring': n, 'level': round(a * 1000, 2), 'depth': round(depth * 1000, 2) if depth < 1 else 'through'}
    if depth < .5 * d:
        info['why'] = 'centre not deeper than the ring' if depth > -4e-4 else \
            'material of the part stands %.1f mm above the seat on the axis: move the socket' % (-depth * 1000)
        return False, info
    thick = []
    for x, y, z in ring:
        lv2 = next((i for i in geo.solid(x, y) if i[0] - 1e-5 <= z <= i[1] + 1e-5), None)
        if lv2 and lv2[1] - lv2[0] > 1e-4:
            thick.append(z - lv2[0])
    levels = [.0004, .1 * d, .2 * d, .35 * d, .55 * d, .75 * d, 1.0 * d, 1.3 * d]
    if thick:
        t = float(np.median(thick))
        levels += [.25 * t, .5 * t, .75 * t]
    tree, best = geo.bvh(), 0
    for h in levels:
        if h >= depth:
            continue
        walls = 0
        for x, y in _circle(1, 12, .21):
            hit = tree.ray_cast(Vector((0, 0, a - h)), Vector((x, y, 0)), 1.2 * d)
            walls += bool(hit[0]) and .4 * d <= hit[3] <= .9 * d and hit[1].x * x + hit[1].y * y < -.2
        best = max(best, walls)
        if best >= 10:
            break
    info['walls'] = best
    if best < 10:
        info['why'] = 'no walls facing the axis'
        return False, info
    return True, info


# ---------------------------------------------------------------- hole cutting
def _cutter_rings(d, R, level, depth, sink, slope, up):
    """[(radius, z)] from top to bottom of the revolved cutter; `sink` = countersink radius at the surface."""
    tilt, up = up
    if sink <= R:
        return [(R, level + up), (R, level - depth)]
    u = max(.0004, sink * tilt + .0002)
    top = sink + u * slope
    return [(top, level + up), (top, level + u), (R, level - (sink - R) / slope), (R, level - depth)]


def _cutter_mesh(rings, M, mats, dark, uvname, rot):
    bm = bmesh.new()
    uv = bm.loops.layers.uv.new(uvname)
    loops = [[bm.verts.new(M @ Vector((r * math.cos(rot + 2 * math.pi * i / SEG), r * math.sin(rot + 2 * math.pi * i / SEG), z)))
              for i in range(SEG)] for r, z in rings]
    faces = []
    for k in range(len(rings) - 1):
        a, b = loops[k], loops[k + 1]
        for i in range(SEG):
            j = (i + 1) % SEG
            faces.append((bm.faces.new((a[i], b[i], b[j], a[j])), [(i / SEG, k + 0), (i / SEG, k + 1), ((i + 1) / SEG, k + 1), ((i + 1) / SEG, k + 0)]))
    faces.append((bm.faces.new(loops[0]), _circle(.4, SEG, rot)))
    faces.append((bm.faces.new(loops[-1][::-1]), _circle(.4, SEG, rot)))
    for f, uvs in faces:
        f.material_index = dark
        for l, c in zip(f.loops, uvs):
            l[uv].uv = (c[0] * .05, c[1] * .01)
    bm.normal_update()
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new('_hole_cutter')
    for m in mats:
        me.materials.append(m)
    bm.to_mesh(me)
    bm.free()
    return me


def _volume(bm):
    v = 0.0
    for f in bm.faces:
        p = [l.vert.co for l in f.loops]
        for i in range(1, len(p) - 1):
            v += p[0].dot(p[i].cross(p[i + 1])) / 6
    return v


def _boolean(target, cutter):
    """Mesh `target` minus mesh `cutter` (both in the same space) as a new mesh."""
    sc = bpy.context.scene
    a, b = bpy.data.objects.new('_hole_a', target), bpy.data.objects.new('_hole_b', cutter)
    sc.collection.objects.link(a)
    sc.collection.objects.link(b)
    m = a.modifiers.new('cut', 'BOOLEAN')
    m.operation, m.object, m.solver, m.material_mode = 'DIFFERENCE', b, 'EXACT', 'INDEX'
    dg = bpy.context.evaluated_depsgraph_get()
    res = bpy.data.meshes.new_from_object(a.evaluated_get(dg), preserve_all_data_layers=True, depsgraph=dg)
    bpy.data.objects.remove(a)
    bpy.data.objects.remove(b)
    return res


def _no_slivers(bm):
    """Remove zero-area triangles: collapse a tiny edge, or turn the long edge of a flat one."""
    for _ in range(4):
        bad = [f for f in bm.faces if f.calc_area() < 2e-10]
        if not bad:
            return
        for f in bad:
            if not f.is_valid or f.calc_area() >= 2e-10:
                continue
            short = min(f.edges, key=lambda e: e.calc_length())
            if short.calc_length() < 3e-5:
                bmesh.ops.collapse(bm, edges=[short], uvs=True)
            elif len(f.verts) == 3:
                bmesh.utils.edge_rotate(max(f.edges, key=lambda e: e.calc_length()), True)


def _tidy(res, dark, smooth):
    """Clean a boolean result: merge needless splits of flat faces, triangulate n-gons, sharp hole rim.

    Returns a bmesh, or None if the result is not a closed manifold."""
    bm = bmesh.new()
    bm.from_mesh(res)
    if not bm.faces or any(len(e.link_faces) != 2 for e in bm.edges):
        bm.free()
        return None
    bm.normal_update()
    rim = dict.fromkeys(v for f in bm.faces if f.material_index == dark for v in f.verts)  # ordered: same result every run
    patch = dict.fromkeys(f for v in rim for f in v.link_faces if f.material_index != dark)
    # flat faces around the hole: dissolve their inner edges, keeping UV seams, sharp edges and materials
    uv = bm.loops.layers.uv.active

    def seam(e):
        if uv is None:
            return False
        f, g = e.link_faces
        for v in e.verts:
            a = next(l for l in f.loops if l.vert == v)[uv].uv
            b = next(l for l in g.loops if l.vert == v)[uv].uv
            if (a - b).length > 1e-5:
                return True
        return False
    edges = [e for e in dict.fromkeys(e for f in patch for e in f.edges) if all(f in patch for f in e.link_faces) and e.smooth
             and e.link_faces[0].material_index == e.link_faces[1].material_index
             and e.link_faces[0].normal.dot(e.link_faces[1].normal) > .99999 and not seam(e)]
    if edges:
        bmesh.ops.dissolve_edges(bm, edges=edges, use_verts=False, use_face_split=False)
        # vertices left in the middle of a straight edge
        mid = [v for v in bm.verts if v.is_valid and len(v.link_edges) == 2 and v not in rim
               and any(f in patch for f in v.link_faces if f.is_valid)
               and (v.link_edges[0].other_vert(v).co - v.co).normalized().dot(
                   (v.link_edges[1].other_vert(v).co - v.co).normalized()) < -.999999]
        if mid:
            bmesh.ops.dissolve_verts(bm, verts=mid)
    bm.normal_update()
    big = [f for f in bm.faces if len(f.verts) > 4]
    quads = [f for f in bm.faces if len(f.verts) == 4 and f.material_index != dark and any(v in rim for v in f.verts)]
    if big or quads:
        bmesh.ops.triangulate(bm, faces=big + quads, quad_method='BEAUTY', ngon_method='BEAUTY')
    _no_slivers(bm)
    bm.normal_update()
    for f in bm.faces:
        if f.material_index == dark:
            f.smooth = smooth
    # hole rim, and the edges around the faces the hole was cut into: sharp over 35 degrees, else the long triangles
    # of the new triangulation smear the shading of the neighbouring sides across the flat face
    for f in [f for f in bm.faces if any(g.material_index == dark for v in f.verts for g in v.link_faces)]:
        for e in f.edges:
            if len(e.link_faces) == 2 and e.link_faces[0].normal.dot(e.link_faces[1].normal) < .82:
                e.smooth = False
    if any(len(e.link_faces) != 2 for e in bm.edges) or any(not v.link_faces for v in bm.verts):
        bm.free()
        return None
    return bm


def _keep_normals(me):
    """Remember hand-set corner normals in a float attribute that survives the surgery."""
    if not me.has_custom_normals:
        return False
    n = np.empty(len(me.loops) * 3, dtype=np.float32)
    me.corner_normals.foreach_get('vector', n)
    a = me.attributes.new('_hole_n', 'FLOAT_VECTOR', 'CORNER')
    a.data.foreach_set('vector', n)
    return True


def _restore_normals(me):
    a = me.attributes.get('_hole_n')
    if a is None:
        return
    n = np.empty(len(me.loops) * 3, dtype=np.float32)
    a.data.foreach_get('vector', n)
    n = n.reshape(-1, 3)
    ln = np.linalg.norm(n, axis=1)
    n = np.where(ln[:, None] > .5, n / np.maximum(ln, 1e-9)[:, None], 0)
    me.attributes.remove(me.attributes['_hole_n'])
    me.normals_split_custom_set(n.tolist())


def _affected_shells(geo, rings):
    """Shells with a face or vertex inside the cutter."""
    rmax = max(r for r, _ in rings)
    zt, zb = rings[0][1], rings[-1][1]
    pts = [Vector((x, y, z)) for r, z in ((rmax, zt), (rmax, zb)) for x, y in _circle(r, SEG, 0)]
    polys = [(i, (i + 1) % SEG, (i + 1) % SEG + SEG, i + SEG) for i in range(SEG)] + [tuple(range(SEG)), tuple(range(2 * SEG - 1, SEG - 1, -1))]
    hit = {int(geo.shell[j]) for _, j in BVHTree.FromPolygons(pts, polys).overlap(geo.bvh())}
    V = geo.allV
    inside = (np.hypot(V[:, 0], V[:, 1]) < rmax) & (V[:, 2] < zt) & (V[:, 2] > zb)
    hit |= set(geo.vshell[inside].tolist())
    return hit


def _why(*a):
    if DEBUG:
        print('  cut refused:', *a)
    return False


def _cut_shells(ob, socket, through, level, geo, rot, stretch):
    """Boolean the hole into every shell of `ob` it meets.  Edits ob.data; False = cannot (caller restores)."""
    size = bolt_size(socket)
    d = NOMINAL[size]
    R = .55 * d
    thick = []
    for x, y in [(0, 0), *_circle(R, 8)]:
        z = geo.under(x, y, level + .004)
        iv = next((i for i in geo.solid(x, y) if i[0] - 1e-5 <= z <= i[1] + 1e-5), None)
        if iv and z > level - .004:
            thick.append(level - iv[0])
    t = max(thick, default=None)
    depth = 1.5 * d * stretch
    if t is not None:
        if through or depth - .0002 <= t <= depth + .0008:
            depth = t + .001
        elif t < depth:  # through hole: stop just behind this plate, leave what is farther back alone
            depth = max(t + .0006, .6 * d * stretch)
    sink, slope = 0, 1
    if size == 'M14':  # no deeper than the plate, so a thin one keeps a seat for the nut
        slope = math.tan(math.radians(30))
        sink = min(.0115, R + .9 * slope * t) if t is not None else .0115
    elif size == 'M6' and t is not None and t <= .006:
        sink = R + .15 * d
    ring = [(x, y, geo.under(x, y, level + .004)) for x, y in _circle(d, 16)]
    ring = [p for p in ring if p[2] > level - 1.6 * d]
    c = _plane_fit(ring)[0] if len(ring) >= 4 else None
    tilt = min(1.2, math.hypot(c[1], c[2])) if c is not None else 0
    # reach over anything that stands on the axis inside the height of the head (pin, pad, stud)
    up = max(.6 * d, R * tilt + .002)
    for lo, hi in geo.solid(0, 0):
        if level < hi <= level + 1.2 * d:
            up = max(up, hi - level + .001)
    rings = _cutter_rings(d, R, level, depth, sink, slope, (tilt, up))
    shells = _affected_shells(geo, rings)
    probes = [(0, 0), *_circle(.5 * R, 6), *_circle(R, 12)]
    for s in shells & geo.open:
        zs = [z for x, y in probes for z, k in geo.hits(x, y) if k == s]
        if zs and max(zs) <= level - .55 * d:
            shells = shells - {s}  # a skin behind the plate, below the depth the hole test looks at
    if not shells or shells & geo.open:
        return _why('open shell' if shells else 'nothing under the hole')
    me = ob.data
    names = [m.name if m else None for m in me.materials]
    if HOLE_MAT not in names:
        me.materials.append(hole_material())
    dark = [m.name if m else None for m in me.materials].index(HOLE_MAT)
    mats = list(me.materials)
    uvname = me.uv_layers.active.name if me.uv_layers.active else 'UVMap'
    # cut in the part's own space
    M = world(ob).inverted() @ _sframe(socket)
    cutter = _cutter_mesh(rings, M, mats, dark, uvname, rot)
    custom = _keep_normals(me)
    cyl = math.pi * max(r for r, _ in rings) ** 2 * (rings[0][1] - rings[-1][1]) * 1.05 / abs(world(ob).determinant())
    ok = True
    new, dead = [], set()
    cv = np.array([v.co for v in cutter.vertices])
    for s in shells:
        keep = geo.vshell == s
        bm = bmesh.new()
        bm.from_mesh(me)
        bm.verts.ensure_lookup_table()
        bmesh.ops.delete(bm, geom=[bm.verts[i] for i in np.flatnonzero(~keep)], context='VERTS')
        vol = _volume(bm)
        smooth = sum(f.smooth for f in bm.faces) * 2 >= len(bm.faces)
        loc = geo.allV[keep]
        if np.all(np.hypot(loc[:, 0], loc[:, 1]) < R) and loc[:, 2].max() < rings[0][1] and loc[:, 2].min() > rings[-1][1]:
            bm.free()  # a shell entirely inside the hole disappears
            dead.add(s)
            continue
        src = bpy.data.meshes.new('_hole_src')
        for m in mats:
            src.materials.append(m)
        if vol < 0:  # inside-out shell: cut it the right way round, then turn it back
            bmesh.ops.reverse_faces(bm, faces=bm.faces)
        bm.to_mesh(src)
        bm.free()
        res = _boolean(src, cutter)
        out = _tidy(res, dark, smooth)
        bpy.data.meshes.remove(src)
        bpy.data.meshes.remove(res)
        if out is None:
            ok = _why('result not manifold')
            break
        v2 = _volume(out)
        if (v2 < 0) != (vol < 0):
            bmesh.ops.reverse_faces(out, faces=out.faces)
            v2 = -v2
        if abs(vol) > 1e-12 and not (-max(1e-8, 5e-4 * abs(vol)) <= abs(vol) - abs(v2) <= cyl):
            out.free()
            ok = _why('volume', vol, v2, cyl)
            break
        part = bpy.data.meshes.new('_hole_res')
        for m in mats:
            part.materials.append(m)
        out.to_mesh(part)
        out.free()
        new.append(part)
        dead.add(s)
        if DEBUG:
            n0 = int(sum(keep[geo.allT[:, 0]]))
            print('  shell', s, 'tris', n0, '->', sum(len(p.vertices) - 2 for p in part.polygons))
    if ok:
        bm = bmesh.new()
        bm.from_mesh(me)
        bm.verts.ensure_lookup_table()
        bmesh.ops.delete(bm, geom=[bm.verts[i] for i in np.flatnonzero(np.isin(geo.vshell, list(dead)))], context='VERTS')
        for part in new:
            bm.from_mesh(part)
        bm.to_mesh(me)
        bm.free()
        me.update()
    for part in new:
        bpy.data.meshes.remove(part)
    bpy.data.meshes.remove(cutter)
    if custom:
        _restore_normals(me)
    return ok


def _add_boss(ob, socket, top, web, base=None):
    """Closed boss (radius 1.4 d, about 0.8 d high, top at socket height `top`) with a blind hole, appended to the part.

    `web`: also join it to the nearest point of the part (a mounting ear)."""
    d = NOMINAL[bolt_size(socket)]
    R, Ro, h = .55 * d, 1.4 * d, .8 * d
    lo, floor = top - h - .0003, top - h + .0001
    if base is not None:  # (lowest, highest) surface under the boss: reach down to one, keep the floor over the other
        lo, floor = base[0] - .0003, base[1] + .0001
    if web:
        lo, floor = top - h, top - h + .1 * d
    me = ob.data
    M = world(ob).inverted() @ _sframe(socket)
    near = None
    if me.polygons:
        tree = BVHTree.FromPolygons([v.co for v in me.vertices], [p.vertices[:] for p in me.polygons])
        hit = tree.find_nearest(M @ Vector((0, 0, top - h / 2)))
        if hit[0] is not None:
            near = hit
    mat = me.polygons[near[2]].material_index if near else 0
    names = [m.name if m else None for m in me.materials]
    if HOLE_MAT not in names:
        if not names:
            me.materials.append(None)
        me.materials.append(hole_material())
    dark = [m.name if m else None for m in me.materials].index(HOLE_MAT)
    custom = _keep_normals(me)
    bm = bmesh.new()
    bm.from_mesh(me)
    uv = bm.loops.layers.uv.active or bm.loops.layers.uv.new('UVMap')
    made = []

    def face(pts, m, smooth=False):
        f = bm.faces.new(pts)
        f.material_index, f.smooth = m, smooth
        made.append(f)
        return f

    def ring(r, z):
        return [bm.verts.new(M @ Vector((x, y, z))) for x, y in _circle(r, SEG, 0)]
    ot, ob_, it, ib = ring(Ro, top), ring(Ro, lo), ring(R, top), ring(R, floor)
    for i in range(SEG):
        j = (i + 1) % SEG
        face((ob_[i], ob_[j], ot[j], ot[i]), mat, True)
        face((ot[i], ot[j], it[j], it[i]), mat)
        face((it[i], it[j], ib[j], ib[i]), dark, True)
    for i in range(1, SEG - 1):
        face((ib[0], ib[i], ib[i + 1]), dark)
        face((ob_[0], ob_[i + 1], ob_[i]), mat)
    if web and near:
        C = Vector((0, 0, top - h / 2))
        Mi = M.inverted()
        # the arm must not cross the space in front of the hole: aim beside it (2 d out) or below the boss
        clear = lambda p: math.hypot(p.x, p.y) >= 2 * d or p.z <= lo
        T = Mi @ near[0]
        if not clear(T):
            T = min((q for q in (Mi @ v.co for v in me.vertices) if clear(q)), key=lambda q: (q - C).length, default=None)
        if T is not None:
            r = math.hypot(T.x, T.y)
            out = Vector((T.x / r, T.y / r, 0)) if r > 1e-5 else Vector((1, 0, 0))
            a = out * 1.05 * d + Vector((0, 0, C.z if T.z > lo else lo + .25 * h))
            v = T - a
            if v.length > .2 * d:
                u = v.normalized()
                b = T + u * .4 * d
                side = Vector((-out.y, out.x, 0))
                up = u.cross(side).normalized()
                q = [bm.verts.new(M @ (p + side * sx * .45 * d + up * sz * .25 * h)) for p in (a, b)
                     for sx, sz in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
                box = [face([q[k] for k in ix], mat) for ix in
                       ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7))]
                bmesh.ops.recalc_face_normals(bm, faces=box)
    bm.normal_update()
    for f in made:
        x = f.normal.orthogonal().normalized()
        y = f.normal.cross(x)
        for l in f.loops:
            l[uv].uv = (l.vert.co.dot(x) / .1, l.vert.co.dot(y) / .1)
        for e in f.edges:
            if len(e.link_faces) == 2 and e.link_faces[0].normal.dot(e.link_faces[1].normal) < .82:
                e.smooth = False
    bm.to_mesh(me)
    bm.free()
    me.update()
    if custom:
        _restore_normals(me)


def _revert(ob, backup):
    name = ob.data.name
    bad = ob.data
    ob.data = backup.copy()
    bad.user_remap(ob.data)
    bpy.data.meshes.remove(bad)
    ob.data.name = name


def cut_hole(socket, through=False, part=None):
    """Hole for the socket (PLAN 0C.4): radius 0.55 d, depth 1.5 d, 12 sides, MAT_Hole_Dark.

    Every shell of the part that meets the hole is cut on its own (exact Boolean); where that is impossible a boss or
    ear with a hole is added.  A seated bolt is re-seated afterwards (on a boss, or into the M14 cone).  `part`: the
    object to cut if it is not the socket's parent (remembered in socket['hole_part']).  Returns 'cut', 'boss', 'kept'."""
    if not needs_hole(socket):
        return 'kept'
    if part is not None:
        socket['hole_part'] = getattr(part, 'name', part)
    ob = _hole_part(socket)
    if ob is None:
        print('cut_hole: no mesh part for', socket.name)
        return 'kept'
    if hole_test(socket)[0]:
        return 'kept'
    d = NOMINAL[bolt_size(socket)]
    gap = head_gap(socket)
    seated = gap is not None and abs(gap) <= .001
    head = _bolt_head(socket)
    geo = _Geo(ob, socket, 3 * d)
    radii = _head_radii(socket, head) if head and bolt_size(socket) != 'M14' else (.9 * d, d)
    level, support = _seat_level(geo, radii, d)
    if level is None:
        level, support = _seat_level(geo, (d, d), d)
    if level is not None:
        stands = max((hi - level for lo, hi in geo.solid(0, 0) if lo <= level + 4e-4), default=0)
        if stands > 1.2 * d:
            print('cut_hole: %s is inside %s (material %.0f mm above its seat on the axis): move the socket; left unchanged'
                  % (socket.name, ob.name, stands * 1000))
            return 'kept'
    backup = ob.data.copy()

    def done(how):
        nonlocal backup
        bpy.data.meshes.remove(backup)
        if head and (seated or how == 'boss'):
            seat_bolt(socket)
        return how
    if level is not None:
        for rot, stretch in ((0, 1), (.11, 1.02), (.23, .97)):
            if _cut_shells(ob, socket, through, level, geo, rot, stretch):
                ok, info = hole_test(socket)
                if ok:
                    return done('cut')
                _why('hole_test', info)
            _revert(ob, backup)
            geo = _Geo(ob, socket, 3 * d)
    # boss on the surface, or a flush ear where there is (almost) nothing under the head
    tries = []
    if level is not None:
        # surfaces under the boss (curved or tilted seats): its floor clears the highest under the hole
        def under(x, y):
            return geo.under(x, y, level + .9 * d)
        high = [z for z in (under(x, y) for x, y in [(0, 0), *_circle(.3 * d, 6), *_circle(.55 * d, 12)])
                if z > level - .8 * d]
        low = [z for z in (under(x, y) for x, y in _circle(1.35 * d, 12)) if z > level - .8 * d]
        hmax = max(high, default=None)

        def on():  # standing on the seat
            z = level if hmax is None else max(level, hmax)
            return max(level + .8 * d, z + .7 * d), False, (min([level, *low, *high]), z)

        def flush(web):  # ear level with what little is there, its floor still over anything under the hole
            top = level if hmax is None else max(level, hmax + .7 * d)
            lo = top - .8 * d
            return top, web, (lo, lo if hmax is None else max(lo, hmax))
        tries = [on(), flush(support < .25)] if support >= .5 else [flush(support < .25), on()]
    tries.append((head[0] if head else 0.0, True, None))
    for top, web, base in tries:
        _add_boss(ob, socket, top, web, base)
        if hole_test(socket)[0]:
            print('cut_hole: boss' + (' with ear' if web else ''), socket.name, 'on', ob.name)
            return done('boss')
        _revert(ob, backup)
    print('cut_hole: FAILED, left unchanged', socket.name, 'on', ob.name)
    bpy.data.meshes.remove(backup)
    return 'kept'


# ---------------------------------------------------------------- self test
def control_plate():
    """hole_test, cut_hole, head_gap and seat_bolt on temporary plates; True if all behave.

    A plate without a hole and a plate with only a dark disc must FAIL; cut plates (thick, thin, open surface) must pass."""
    sc = bpy.context.scene
    made = []

    def plate(name, size, t, z, disc=False, sheet=False):
        bm = bmesh.new()
        if sheet:
            bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=size / 2)
        else:
            bmesh.ops.create_cube(bm, size=1, matrix=Matrix.Translation((0, 0, -t / 2)) @ Matrix.Diagonal((size, size, t, 1)))
        if disc:
            bmesh.ops.create_cone(bm, cap_ends=True, segments=12, radius1=.55 * .008, radius2=.55 * .008, depth=.0002,
                                  matrix=Matrix.Translation((0, 0, .0001)))
        bm.loops.layers.uv.new('UVMap')
        me = bpy.data.meshes.new(name)
        bm.to_mesh(me)
        bm.free()
        me.materials.append(bpy.data.materials.get(HOLE_MAT) if disc else None)
        o = bpy.data.objects.new(name, me)
        sc.collection.objects.link(o)
        o.location = (20, 20, z)
        s = bpy.data.objects.new(f'_ctl_M8_{name}', None)
        sc.collection.objects.link(s)
        s.parent = o
        made.extend((s, o))
        return s, o
    res = {}
    try:
        hole_material()
        s, o = plate('_ctl_solid', .06, .02, 0)
        res['solid plate fails'] = not hole_test(s)[0]
        s2, o2 = plate('_ctl_disc', .06, .02, 1, disc=True)
        res['dark disc fails'] = not hole_test(s2)[0]
        res['blind cut'] = cut_hole(s) == 'cut' and hole_test(s)[0]
        h = mesh_health(o)
        res['blind clean'] = not (h['ngon'] or h['loose'] or h['nonman'] or h['open'] or h['zero'] or h['inverted'])
        s3, o3 = plate('_ctl_thin', .06, .002, 2)
        res['thin plate fails'] = not hole_test(s3)[0]
        res['through cut'] = cut_hole(s3) == 'cut' and hole_test(s3)[1].get('depth') == 'through'
        s4, o4 = plate('_ctl_sheet', .06, 0, 3, sheet=True)
        res['open sheet fails'] = not hole_test(s4)[0]
        res['open sheet gets a boss'] = cut_hole(s4) == 'boss' and hole_test(s4)[0]
        b = bpy.data.objects.new('_ctl_bolt', bpy.data.meshes.new('_ctl_bolt'))
        sc.collection.objects.link(b)
        b.data.from_pydata([(.0088 * math.cos(i), .0088 * math.sin(i), 0) for i in range(12)], [], [tuple(range(12))])
        b.parent = s
        made.insert(0, b)
        _move_socket(s, .005)
        res['head gap'] = abs((head_gap(s) or 0) - .005) < 1e-4
        seat_bolt(s)
        res['seated'] = abs(head_gap(s)) < 1e-4 and hole_test(s)[0]
    finally:
        for o in made:
            me = o.data
            bpy.data.objects.remove(o)
            if me is not None and not me.users:
                bpy.data.meshes.remove(me)
    bad = [k for k, v in res.items() if not v]
    if bad:
        print('control_plate failed:', bad)
    return not bad
