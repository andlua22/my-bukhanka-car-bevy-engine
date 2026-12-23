"""Small geometry kit for Phase 0D: build closed shells, swap shells of existing meshes, anchors, colliders, UVs.

All coordinates given to Geo are object local (metres)."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.geometry import tessellate_polygon

import uaz_tools as T

C06 = '06_Tools_Backpack_Workshop'
C07 = '07_Workshop_Lamps'
C08 = '08_Jacks_Equipment'
STAMP = 'MAT_Tool_Stamp'
V = Vector


def mat(name, color=(.5, .5, .5), metal=0.0, rough=.5):
    m = bpy.data.materials.get(name)
    if m is None:
        m = bpy.data.materials.new(name)
        m.use_nodes = True
        b = next(n for n in m.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
        b.inputs['Base Color'].default_value = (*color, 1)
        b.inputs['Metallic'].default_value = metal
        b.inputs['Roughness'].default_value = rough
        m.diffuse_color = (*color, 1)
    return m


class Geo:
    """Vertices + faces with material names.  `closed` faces get their normals recalculated; `flat` keep their winding."""

    def __init__(self):
        self.v, self.f, self.m, self.flat = [], [], [], set()

    def pts(self, points):
        n = len(self.v)
        self.v.extend(V(p) for p in points)
        return list(range(n, len(self.v)))

    def face(self, idx, m, flat=False):
        self.f.append(list(idx))
        self.m.append(m)
        if flat:
            self.flat.add(len(self.f) - 1)

    def band(self, a, b, m):
        """Quads between two loops of equal length."""
        n = len(a)
        for i in range(n):
            self.face((a[i], a[(i + 1) % n], b[(i + 1) % n], b[i]), m)

    def cap(self, loops, m):
        """Fill a planar polygon; further loops are holes."""
        flat = [i for l in loops for i in l]
        for tri in tessellate_polygon([[self.v[i] for i in l] for l in loops]):
            self.face([flat[k] for k in tri], m)

    def loft(self, loops, m, cap0=True, cap1=True):
        ids = [self.pts(l) for l in loops]
        for a, b in zip(ids, ids[1:]):
            self.band(a, b, m)
        if cap0:
            self.cap([ids[0]], m)
        if cap1:
            self.cap([ids[-1]], m)
        return ids

    def box(self, lo, hi, m, M=None):
        M = M or Matrix()
        c = [M @ V((x, y, z)) for z in (lo[2], hi[2]) for x, y in ((lo[0], lo[1]), (hi[0], lo[1]), (hi[0], hi[1]), (lo[0], hi[1]))]
        i = self.pts(c)
        for q in ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
            self.face([i[k] for k in q], m)

    def cyl(self, p0, p1, r, n, m, r1=None, phase=0.0):
        p0, p1 = V(p0), V(p1)
        d = (p1 - p0).normalized()
        self.loft([circle(p0, d, r, n, phase), circle(p1, d, r if r1 is None else r1, n, phase)], m)

    def tube(self, p0, p1, r_in, r_out, n, m):
        """Hollow cylinder, open at both ends (a closed shell: outer, rim, inner, rim)."""
        p0, p1 = V(p0), V(p1)
        d = (p1 - p0).normalized()
        a, b, c, e = (self.pts(circle(p, d, r, n)) for p, r in ((p0, r_out), (p1, r_out), (p1, r_in), (p0, r_in)))
        for x, y in ((a, b), (b, c), (c, e), (e, a)):
            self.band(x, y, m)

    def sweep(self, path, r, n, m, closed=False):
        """Tube of `n` sides along a polyline (parallel transported frame)."""
        P = [V(p) for p in path]
        N = len(P)
        loops, u = [], None
        for i in range(N):
            t = (P[(i + 1) % N] - P[i - 1]) if closed else (P[min(i + 1, N - 1)] - P[max(i - 1, 0)])
            t.normalize()
            if u is None:
                u = t.orthogonal().normalized()
            u = (u - t * u.dot(t)).normalized()
            w = t.cross(u)
            loops.append([P[i] + (u * math.cos(2 * math.pi * k / n) + w * math.sin(2 * math.pi * k / n)) * r for k in range(n)])
        ids = [self.pts(l) for l in loops]
        for a, b in zip(ids, ids[1:]):
            self.band(a, b, m)
        if closed:
            self.band(ids[-1], ids[0], m)
        else:
            self.cap([ids[0]], m)
            self.cap([ids[-1]], m)


def circle(c, axis, r, n, phase=0.0):
    c, d = V(c), V(axis).normalized()
    u = V((1, 0, 0)) - d * d.x
    if u.length < 1e-4:
        u = V((0, 1, 0)) - d * d.y
    u.normalize()
    w = d.cross(u)
    return [c + (u * math.cos(2 * math.pi * k / n + phase) + w * math.sin(2 * math.pi * k / n + phase)) * r for k in range(n)]


def rrect(cx, cy, z, hx, hy, r, seg=3):
    """Rounded rectangle in a z plane, CCW seen from above, 4*(seg+1) points starting at +X."""
    out = []
    for qx, qy, a0 in ((1, 1, 0), (-1, 1, 90), (-1, -1, 180), (1, -1, 270)):
        for k in range(seg + 1):
            a = math.radians(a0 + 90 * k / seg)
            out.append(V((cx + qx * (hx - r) + r * math.cos(a), cy + qy * (hy - r) + r * math.sin(a), z)))
    return out


# ---------------------------------------------------------------- shells of an existing mesh
def shells(bm):
    seen, out = set(), []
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
        out.append(sh)
    return out


def bbox(points):
    points = list(points)
    return (V([min(p[i] for p in points) for i in range(3)]), V([max(p[i] for p in points) for i in range(3)]))


def find_shells(o, lo, hi, tol=.0015):
    """Indices of the shells of `o` whose local bounds are (lo, hi)."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    hit = []
    for k, sh in enumerate(shells(bm)):
        a, b = bbox(v.co for f in sh for v in f.verts)
        if all(abs(a[i] - lo[i]) <= tol and abs(b[i] - hi[i]) <= tol for i in range(3)):
            hit.append(k)
    bm.free()
    if not hit:
        raise LookupError(f'{o.name}: no shell with bounds {lo} {hi}')
    return hit


def shell_verts(o, ids):
    """Vertex indices of the given shells."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    s = shells(bm)
    out = sorted({v.index for k in ids for f in s[k] for v in f.verts})
    bm.free()
    return out


def transform_shells(o, ids, M):
    for i in shell_verts(o, ids):
        o.data.vertices[i].co = M @ o.data.vertices[i].co
    o.data.update()


def slot_of(o, m):
    mats = o.data.materials
    for i, x in enumerate(mats):
        if x == m:
            return i
    mats.append(m)
    return len(mats) - 1


def write(o, geo=None, drop=(), bevel=0.0):
    """Remove the shells listed in `drop` from `o`, add `geo`, shade the new faces."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    if drop:
        s = shells(bm)
        bmesh.ops.delete(bm, geom=[f for k in drop for f in s[k]], context='FACES')
    if geo and geo.f:
        vs = [bm.verts.new(p) for p in geo.v]
        slots = {}
        closed, flat = [], []
        for k, (idx, m) in enumerate(zip(geo.f, geo.m)):
            f = bm.faces.new([vs[i] for i in idx])
            if m not in slots:
                slots[m] = slot_of(o, mat(m))
            f.material_index = slots[m]
            (flat if k in geo.flat else closed).append(f)
        bm.normal_update()
        if closed:
            bmesh.ops.recalc_face_normals(bm, faces=closed)
        loose = [v for v in vs if v.is_valid and not v.link_faces]
        if loose:
            bmesh.ops.delete(bm, geom=loose, context='VERTS')
        if bevel:
            edges = {e for f in closed if f.is_valid for e in f.edges
                     if len(e.link_faces) == 2 and e.calc_face_angle(0) > math.radians(35)}
            bmesh.ops.bevel(bm, geom=list(edges), offset=bevel, segments=1, affect='EDGES', profile=.5, clamp_overlap=True)
    bm.normal_update()
    for f in bm.faces:
        f.smooth = True
    for e in bm.edges:
        e.smooth = not (len(e.link_faces) == 2 and e.calc_face_angle(0) > math.radians(35))
    bm.to_mesh(o.data)
    bm.free()
    # drop material slots that no face uses any more
    used = {p.material_index for p in o.data.polygons}
    for i in range(len(o.data.materials) - 1, -1, -1):
        if i not in used:
            o.data.materials.pop(index=i)
    o.data.update()


def new_mesh(name, coll, loc=(0, 0, 0), parent=None):
    """Empty mesh object whose data carries the object's name; `loc` is a world position."""
    o = bpy.data.objects.new(name, bpy.data.meshes.new(name))
    o.data.name = name
    bpy.data.collections[coll].objects.link(o)
    if parent:
        o.parent = bpy.data.objects[parent]
        o.matrix_parent_inverse = Matrix()
        o.matrix_basis = T.world(o.parent).inverted() @ Matrix.Translation(V(loc))
    else:
        o.location = loc
    return o


def recentre(o):
    """Shift the mesh so the object origin is the centre of its bounds."""
    lo, hi = bbox(v.co for v in o.data.vertices)
    o.data.transform(Matrix.Translation(-(lo + hi) / 2))


def size(o):
    lo, hi = bbox(v.co for v in o.data.vertices)
    return hi - lo


# ---------------------------------------------------------------- anchors, colliders, UVs
def frame(up, away):
    """Grip frame: local +Z = `up` (through the fist), local -Y = `away` (from the palm).  Bevy +Y / +Z."""
    z = V(up).normalized()
    y = -V(away)
    y = (y - z * y.dot(z)).normalized()
    return Matrix((y.cross(z), y, z)).transposed().to_4x4()


def axis_frame(z):
    """Frame whose local +Z (Bevy +Y) is `z`."""
    z = V(z).normalized()
    y = V((0, 1, 0)) if abs(z.y) < .9 else V((0, 0, 1))
    y = (y - z * y.dot(z)).normalized()
    return Matrix((y.cross(z), y, z)).transposed().to_4x4()


def anchor(name, parent, local, rot=None):
    """Anchor empty at a parent-local point; `rot` is in parent-local axes."""
    p = bpy.data.objects[parent]
    W = T.world(p)
    w = W @ V(local)
    R = W.to_quaternion().to_matrix().to_4x4() @ (rot or Matrix())
    return T.anchor(name, parent, w, R)


def collider(name, parent, points=None, hull=False):
    """Convex pick proxy under `parent` with identity local transform: a box, or a convex hull of `points`."""
    p = bpy.data.objects[parent]
    pts = points or [v.co.copy() for v in p.data.vertices]
    o = bpy.data.objects.get(name)
    if o is None:
        o = bpy.data.objects.new(name, bpy.data.meshes.new(name))
        o.data.name = name
        bpy.data.collections['COL_Colliders'].objects.link(o)
    o.parent = p
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = Matrix()
    o.display_type = 'WIRE'
    o.hide_render = True
    bm = bmesh.new()
    if hull:
        for q in pts:
            bm.verts.new(q)
        r = bmesh.ops.convex_hull(bm, input=bm.verts[:])
        junk = list({e for e in r['geom_interior'] + r['geom_unused'] if isinstance(e, bmesh.types.BMVert)})
        bmesh.ops.delete(bm, geom=junk, context='VERTS')
        bmesh.ops.dissolve_limit(bm, angle_limit=math.radians(12), verts=bm.verts[:], edges=bm.edges[:])
        bmesh.ops.triangulate(bm, faces=bm.faces[:])
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    else:
        lo, hi = bbox(pts)
        v = [bm.verts.new((x, y, z)) for z in (lo.z, hi.z) for x, y in ((lo.x, lo.y), (hi.x, lo.y), (hi.x, hi.y), (lo.x, hi.y))]
        for q in ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
            bm.faces.new([v[k] for k in q])
    bm.to_mesh(o.data)
    bm.free()
    return o


def density(o):
    """UV units per metre of the object's current layout (median over its edges)."""
    me = o.data
    uv = me.uv_layers[0].uv
    r = []
    for p in me.polygons:
        ls = list(p.loop_indices)
        for a, b in zip(ls, ls[1:] + ls[:1]):
            d = (me.vertices[me.loops[a].vertex_index].co - me.vertices[me.loops[b].vertex_index].co).length
            if d > .005:
                r.append((uv[a].vector - uv[b].vector).length / d)
    return sorted(r)[len(r) // 2]


def box_uv(o, d):
    """Cube projection at `d` UV units per metre: the layout the textured tool materials of 06 were made for."""
    me = o.data
    layer = me.uv_layers[0] if me.uv_layers else me.uv_layers.new(name='UVMap')
    for p in me.polygons:
        n = p.normal
        axis = max(range(3), key=lambda i: abs(n[i]))
        a, b = ((1, 2), (0, 2), (0, 1))[axis]
        for i in p.loop_indices:
            co = me.vertices[me.loops[i].vertex_index].co
            layer.uv[i].vector = (co[a] * d, co[b] * d)


def unwrap(objs):
    """Smart UV projection, one object at a time (lamps and jacks: no textures, islands must not overlap)."""
    vl = bpy.context.view_layer
    if bpy.context.object and bpy.context.object.mode != 'OBJECT':
        bpy.ops.object.mode_set(mode='OBJECT')
    for o in objs:
        state = (o.hide_viewport, o.hide_get())
        o.hide_viewport = False
        o.hide_set(False)
        for s in bpy.context.selected_objects:
            s.select_set(False)
        o.select_set(True)
        vl.objects.active = o
        if not o.data.uv_layers:
            o.data.uv_layers.new(name='UVMap')
        bpy.ops.object.mode_set(mode='EDIT')
        bpy.ops.mesh.select_all(action='SELECT')
        bpy.ops.uv.smart_project(angle_limit=math.radians(66), island_margin=.01)
        bpy.ops.object.mode_set(mode='OBJECT')
        o.select_set(False)
        o.hide_viewport = state[0]
        o.hide_set(state[1])
