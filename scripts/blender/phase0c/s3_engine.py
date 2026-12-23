"""Phase 0C, module 02 (UMZ-417): block pan rail, moved / eared bolt positions, drain plug, dipstick, hose clamp sockets,
flanged hose ends, anchors, seated bolts, holes, colliders."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector

import uaz_tools as T
from phase0b.common import box_points, collider, frame

COLL = '02_Engine_UMZ417'
P = 'Part_UMZ417_'
DOWN = (0, 0, -1)

# Sockets that move: the old place was inside or under other material of the same part.
MOVES = {
    'M6_ValveCover_01': (0, -1.205, 1.188),          # was under the oil filler cap
    'M6_PushrodCover_06': (.118, -.875, .885),       # was half off the end of the cover
    'M8_WaterPump_03': (-.070, -1.3632, .932),       # the lower pair was under the inlet neck and inside the
    'M8_WaterPump_04': (.0755, -1.3632, .9465),      # block's front boss; new ears above it (+X one over the alternator)
    'M8_CarbBase_01': (-.280, -1.136, 1.127),        # the heads were half inside the carburettor body;
    'M8_CarbBase_02': (-.180, -1.136, 1.127),        # new corner ears on the base flange
    'M8_CarbBase_03': (-.280, -1.024, 1.127),
    'M8_CarbBase_04': (-.180, -1.024, 1.127),
    'M10_Starter_01': (.262, -.797, .717),           # was inside the solenoid; new ear beside it
    'M8_OilFilter_03': (.1518, -1.000, .765),        # were inside the filter can; new ears on the plate
    'M8_OilFilter_04': (.1518, -.880, .765),
    'M10_Starter_02': (.258, -.797, .603),           # was inside the motor; new ear below Starter_01's
    # manifold studs between the runners and pipes (six in the same front-to-back order)
    'M8_Manifold_01': (-.137, -1.285, 1.046),
    'M8_Manifold_02': (-.137, -1.207, 1.029),
    'M8_Manifold_03': (-.137, -.992, 1.029),
    'M8_Manifold_04': (-.137, -.962, 1.029),
    'M8_Manifold_05': (-.137, -.875, 1.029),
    'M8_Manifold_06': (-.137, -.840, 1.063),
}
PAN_FLOOR = (.598, .620, .630)   # shallow pan floor: old z, new z, highest vertex that moves
CONROD_LUG = .029                                    # cap lug underside below the rod's origin
DRAIN = Vector((.045, -.88, .524))                   # sump floor
FILLER = Vector((0, -1.265, 1.226))                  # oil filler cap top
RAD_CAP = Vector((.125, -1.81, 1.185))
# dipstick: tube mouth on top, rod end inside the block
DIP = [Vector(p) for p in ((-.060, -.845, .748), (-.100, -.845, .755), (-.150, -.845, .768), (-.196, -.845, .832),
                           (-.232, -.845, 1.000), (-.240, -.845, 1.040))]
DIP_HANDLE = Vector((-.2445, -.845, 1.066))


def obj(n):
    return bpy.data.objects[n]


def mat_index(o, name):
    names = [m.name if m else None for m in o.data.materials]
    if name not in names:
        o.data.materials.append(bpy.data.materials[name])
        return len(names)
    return names.index(name)


class Add:
    """Append closed shells, given in world coordinates, to the mesh of `o`."""

    def __init__(self, o):
        self.o = o
        self.bm = bmesh.new()
        self.bm.from_mesh(o.data)
        self.uv = self.bm.loops.layers.uv.active or self.bm.loops.layers.uv.new('UVMap')
        self.inv = T.world(o).inverted()

    def shell(self, pts, faces, mat, smooth=True):
        vs = [self.bm.verts.new(self.inv @ Vector(p)) for p in pts]
        fs = [self.bm.faces.new([vs[i] for i in f]) for f in faces]
        bmesh.ops.recalc_face_normals(self.bm, faces=fs)
        self.bm.normal_update()
        m = mat_index(self.o, mat)
        for f in fs:
            f.material_index, f.smooth = m, smooth
            x = f.normal.orthogonal().normalized()
            y = f.normal.cross(x)
            for l in f.loops:
                l[self.uv].uv = (l.vert.co.dot(x) / .1, l.vert.co.dot(y) / .1)
        for e in {e for f in fs for e in f.edges}:
            if len(e.link_faces) == 2 and e.calc_face_angle(0) > math.radians(35):
                e.smooth = False
        return self

    def box(self, lo, hi, mat):
        pts = box_points(lo, hi)  # index = 4x + 2y + z
        return self.shell(pts, [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)], mat, False)

    def done(self):
        self.bm.to_mesh(self.o.data)
        self.bm.free()
        self.o.data.update()


def rings_faces(n, k, closed=False):
    """Faces joining k rings of n points; open ends get triangle fans, a closed loop joins the last to the first."""
    f = []
    for r in range(k if closed else k - 1):
        a, b = r * n, (r + 1) % k * n
        f += [(a + i, a + (i + 1) % n, b + (i + 1) % n, b + i) for i in range(n)]
    if not closed:
        f += [(0, i + 1, i) for i in range(1, n - 1)]
        e = (k - 1) * n
        f += [(e, e + i, e + i + 1) for i in range(1, n - 1)]
    return f


def sweep(path, radius, n):
    """Tube along a polyline in a plane of constant y: (points, faces)."""
    pts = []
    for i, p in enumerate(path):
        t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        u = Vector((0, 1, 0))
        v = t.cross(u).normalized()
        pts += [p + (u * math.cos(2 * math.pi * j / n) + v * math.sin(2 * math.pi * j / n)) * radius for j in range(n)]
    return pts, rings_faces(n, len(path))


def disc(c, r, z0, z1, n=16):
    pts = [Vector((c.x + r * math.cos(2 * math.pi * i / n), c.y + r * math.sin(2 * math.pi * i / n), z)) for z in (z0, z1) for i in range(n)]
    return pts, rings_faces(n, 2)


def new_part(name, origin):
    o = T.new_part(name, COLL, origin)
    bpy.context.view_layer.update()
    return o


def place_socket(s, p, axis=None):
    """Put the socket at the world point `p`; keeps its orientation unless `axis` is given."""
    M = frame(p, axis) if axis else T.world(s)
    M.translation = Vector(p)
    s.matrix_parent_inverse = Matrix()
    s.matrix_basis = T.world(s.parent).inverted() @ M
    bpy.context.view_layer.update()


def flip_inside_out(o):
    """Turn closed shells with negative volume the right way out."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    seen, n = set(), 0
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
            c = sh[0].verts[0].co.copy()
            vol = sum((f.verts[0].co - c).dot((f.verts[i].co - c).cross(f.verts[i + 1].co - c))
                      for f in sh for i in range(1, len(f.verts) - 1))
            if vol < 0:
                bmesh.ops.reverse_faces(bm, faces=sh)
                n += 1
    bm.to_mesh(o.data)
    bm.free()
    return n


# ---------------------------------------------------------------- geometry
def pan_rail():
    """Rail on the bottom of the block down to the pan flange, so the oil pan screws have something to thread into."""
    a = Add(obj(P + 'Block'))
    for x0, x1 in ((-.114, -.096), (.096, .114)):
        a.box((x0, -1.350, .652), (x1, -.810, .663), 'MAT_UMZ_Aluminum_Cast')
    a.done()


def ears():
    a = Add(obj(P + 'WaterPump'))
    for x0, x1, z0, z1 in ((-.082, -.058, .921, .944), (.062, .087, .936, .958)):
        a.box((x0, -1.3632, z0), (x1, -1.3455, z1), 'MAT_UMZ_Aluminum_Cast')
    a.done()
    a = Add(obj(P + 'Carburetor_K151'))
    for x in (-.280, -.180):
        for y in (-1.136, -1.024):
            a.box((x - .0115, y - .0115, 1.105), (x + .0115, y + .0115, 1.127), 'MAT_UMZ_Aluminum_Cast')
    a.done()
    a = Add(obj(P + 'OilFilterHousing'))
    for y0, y1 in ((-1.012, -.982), (-.898, -.868)):
        a.box((.128, y0, .753), (.1518, y1, .778), 'MAT_UMZ_Aluminum_Cast')
    a.done()
    a = Add(obj(P + 'Starter'))
    a.box((.238, -.795, .588), (.273, -.776, .624), 'MAT_UMZ_Aluminum_Cast')
    a.box((.246, -.795, .701), (.277, -.776, .733), 'MAT_UMZ_Aluminum_Cast')
    a.done()
    for i in range(1, 5):
        o = obj(P + f'ConRod_{i}')
        c = T.world(o).translation
        a = Add(o)
        for side in (-1, 1):
            x0, x1 = sorted((side * .022, side * .046))
            a.box((x0, c.y - .0145, c.z - CONROD_LUG), (x1, c.y + .0145, c.z - .006), 'MAT_UMZ_Steel_Forged')
        a.done()


def move_sockets():
    for n, p in MOVES.items():
        place_socket(obj('Socket_Bolt_' + n), p)
    for i in range(1, 5):
        c = T.world(obj(P + f'ConRod_{i}')).translation
        for k, side in (('01', -1), ('02', 1)):
            place_socket(obj(f'Socket_Bolt_M8_ConRod{i}_{k}'), (side * .034, c.y, c.z - CONROD_LUG))


def pan_clear_axle():
    """Raise the floor of the shallow front half of the pan: the front diff rose into it at full bump (+0.088)."""
    pan = obj(P + 'OilPan')
    M = T.world(pan)
    inv = M.inverted()
    co = [M @ v.co for v in pan.data.vertices]
    lab = T._shell_ids(pan.data)
    low = {}
    for i, p in enumerate(co):
        low.setdefault(int(lab[i]), []).append(p)
    front = [k for k, P_ in low.items() if abs(min(p.z for p in P_) - PAN_FLOOR[0]) < .002 and max(p.y for p in P_) < -1.0]
    assert len(front) == 1, f'shallow pan shell: {len(front)}'
    top = max(p.z for p in low[front[0]])
    k = (top - PAN_FLOOR[1]) / (top - PAN_FLOOR[0])
    for i, v in enumerate(pan.data.vertices):
        if int(lab[i]) == front[0] and co[i].z < PAN_FLOOR[2]:
            v.co = inv @ Vector((co[i].x, co[i].y, top - (top - co[i].z) * k))
    pan.data.update()


def pan_relief():
    """Chamfer the lower +X edge of the deep sump: the front driveshaft rises into it at full bump."""
    pan = obj(P + 'OilPan')
    M = T.world(pan)
    lab = T._shell_ids(pan.data)
    sump = {int(lab[v.index]) for v in pan.data.vertices if (M @ v.co).z < .53 and (M @ v.co).x > .08 and (M @ v.co).y > -1.0}
    bm = bmesh.new()
    bm.from_mesh(pan.data)
    bm.verts.ensure_lookup_table()
    uv = bm.loops.layers.uv.active
    geom = {bm.verts[i] for i in range(len(lab)) if int(lab[i]) in sump}
    geom = list(geom) + list({e for v in geom for e in v.link_edges}) + list({f for v in geom for f in v.link_faces})
    a, b = Vector((.061, -.9, .524)), Vector((.099, -.9, .561))  # the floor stays flat up to past the drain plug
    n = (b - a).cross(Vector((0, 1, 0))).normalized()
    if n.x < 0:
        n.negate()
    inv = M.inverted()
    cut = bmesh.ops.bisect_plane(bm, geom=geom, plane_co=inv @ a, plane_no=(M.to_3x3().transposed() @ n).normalized(),
                                 clear_outer=True, dist=1e-6)
    edges = [e for e in cut['geom_cut'] if isinstance(e, bmesh.types.BMEdge) and e.is_valid and e.is_boundary]
    faces = bmesh.ops.holes_fill(bm, edges=edges)['faces']
    bm.normal_update()
    for f in faces:
        f.material_index, f.smooth = f.edges[0].link_faces[0].material_index, False
        for l in f.loops:
            co = M @ l.vert.co
            l[uv].uv = (co.y / .1, (co.x + co.z) / .1)
        for e in f.edges:
            e.smooth = False
    bmesh.ops.triangulate(bm, faces=faces)
    bm.to_mesh(pan.data)
    bm.free()
    pan.data.update()


def drain_plug():
    pan = obj(P + 'OilPan')
    # the old plug was a shell of the pan hanging under the sump
    bm = bmesh.new()
    bm.from_mesh(pan.data)
    M = T.world(pan)
    old = [v for v in bm.verts if ((M @ v.co).xy - DRAIN.xy).length < .016 and (M @ v.co).z < .5275]
    bmesh.ops.delete(bm, geom=old, context='VERTS')
    bm.to_mesh(pan.data)
    bm.free()
    # threaded hole in the sump floor, seen when the plug is out
    s = bpy.data.objects.new('_s3tmp_M10_drain', None)
    bpy.context.scene.collection.objects.link(s)
    s.parent = pan
    place_socket(s, DRAIN, DOWN)
    print('drain hole in pan:', T.cut_hole(s))
    bpy.data.objects.remove(s)

    plug = new_part(P + 'DrainPlug', DRAIN)
    pts, faces = disc(DRAIN, .0145, DRAIN.z - .005, DRAIN.z)
    Add(plug).shell(pts, faces, 'MAT_UMZ_Brass_Copper').done()
    name = 'Bolt_M10_DrainPlug'
    s = bpy.data.objects.new('Socket_' + name, None)
    b = bpy.data.objects.new(name, bpy.data.meshes['Bolt_M10_17mm'])
    for o in (s, b):
        o.empty_display_size = .02
        bpy.data.collections[COLL].objects.link(o)
    s.parent, b.parent = plug, s
    bpy.context.view_layer.update()
    place_socket(s, DRAIN - Vector((0, 0, .005)), DOWN)
    T.anchor('Anchor_DrainPlug', pan.name, DRAIN - Vector((0, 0, .008)))


def dipstick():
    block = obj(P + 'Block')
    a = Add(block)
    tube = DIP[1:]
    a.shell(*sweep(tube, .0065, 8), 'MAT_UMZ_Steel_Black')
    a.done()
    o = new_part(P + 'Dipstick', DIP_HANDLE)
    d = Add(o)
    top = DIP[-1]
    t = (top - DIP[-2]).normalized()
    d.shell(*sweep([*DIP, top + t * .010], .0028, 6), 'MAT_UMZ_Aluminum_Machined')  # rod
    d.shell(*sweep([top - t * .003, top + t * .009], .0090, 10), 'MAT_UMZ_Rubber_Hose', False)  # stopper
    u = t
    v = Vector((0, 1, 0)).cross(u).normalized()
    R, r, n, k = .0165, .0038, 6, 14
    pts = []
    for i in range(k):
        a_ = 2 * math.pi * i / k
        out = u * math.cos(a_) + v * math.sin(a_)
        pts += [DIP_HANDLE + out * R + (out * math.cos(2 * math.pi * j / n) + Vector((0, 1, 0)) * math.sin(2 * math.pi * j / n)) * r
                for j in range(n)]
    d.shell(pts, rings_faces(n, k, closed=True), 'MAT_UMZ_FilterSeal_Orange')
    d.done()
    T.anchor('Anchor_Dipstick', block.name, DIP_HANDLE)


def hose_rings(o):
    """Ring centres of a hose tube (18 vertices per ring) from the first end to the other, world."""
    M = T.world(o)
    V = [M @ v.co for v in o.data.vertices]
    return [sum(V[i:i + 18], Vector()) / 18 for i in range(0, len(V), 18)]


def hoses():
    for h in ('Upper', 'Lower'):
        hose = obj(P + 'RadiatorHose_' + h)
        C = hose_rings(hose)  # before the flanges are appended
        a = Add(hose)
        for end, into in ((C[0], C[1]), (C[-1], C[-2])):
            t = (into - end).normalized()
            u = t.orthogonal().normalized()
            v = t.cross(u)
            n = 18
            prof = ((.0222, -.0004), (.0285, -.0004), (.0285, .0045), (.0240, .0065), (.0222, .0065))  # (radius, along)
            pts = [end + t * z + (u * math.cos(2 * math.pi * i / n) + v * math.sin(2 * math.pi * i / n)) * r
                   for r, z in prof for i in range(n)]
            a.shell(pts, rings_faces(n, len(prof), closed=True), 'MAT_UMZ_Rubber_Hose')
        a.done()
        for k in ('01', '02'):
            clamp = obj(f'Hose_Clamp_{h}Hose_{k}')
            M = T.world(clamp)
            pos = M.translation.copy()
            near_first = (pos - C[0]).length < (pos - C[-1]).length
            inward = (C[1] - C[0]) if near_first else (C[-2] - C[-1])
            # the game backs a loose socket child out along the socket's +Z and spins it about that axis:
            # along the hose, so a slack clamp slides towards the middle and turns around the rubber
            Ms = M.to_quaternion().to_matrix().to_4x4()
            if Ms.col[2].xyz.dot(inward) < 0:
                Ms = Ms @ Matrix.Rotation(math.pi, 4, 'X')
            Ms.translation = pos
            name = f'Socket_Bolt_M6_HoseClamp_{h}_{k}'
            s = bpy.data.objects.get(name) or bpy.data.objects.new(name, None)
            s.empty_display_size = .02
            if not s.users_collection:
                bpy.data.collections[COLL].objects.link(s)
            s.parent, s.matrix_parent_inverse = hose, Matrix()
            s.matrix_basis = T.world(hose).inverted() @ Ms
            clamp.parent, clamp.matrix_parent_inverse, clamp.matrix_basis = s, Matrix(), Matrix()
    bpy.context.view_layer.update()


def bolts_and_holes():
    bpy.context.view_layer.update()
    print('AirFilter_Base shells turned right side out:', flip_inside_out(obj(P + 'AirFilter_Base')))
    res = {}
    for s in sorted((o for o in bpy.data.collections[COLL].all_objects if o.name.startswith('Socket_Bolt_')),
                    key=lambda o: o.name):
        if not T.needs_hole(s):
            continue
        T.seat_bolt(s)
        bpy.context.view_layer.update()
        r = T.cut_hole(s)
        bpy.context.view_layer.update()
        res.setdefault(r, []).append(s.name[12:])
    print('holes:', {k: len(v) for k, v in res.items()}, 'not cut:', {k: v for k, v in res.items() if k != 'cut'})


# ---------------------------------------------------------------- colliders
def support(pts):
    """The points farthest along 26 directions: a small hull that follows the part."""
    dirs = [Vector((x, y, z)).normalized() for x in (-1, 0, 1) for y in (-1, 0, 1) for z in (-1, 0, 1) if x or y or z]
    return list({tuple(max(pts, key=lambda p: p.dot(d))) for d in dirs})


def proxy(part, pts):
    return collider('Col_' + part.name[len('Part_'):], part.name, pts)


def colliders():
    bpy.context.view_layer.update()
    changed = {'ConRod_1', 'ConRod_2', 'ConRod_3', 'ConRod_4', 'OilPan', 'WaterPump', 'OilFilterHousing', 'Starter',
               'RadiatorHose_Upper', 'RadiatorHose_Lower', 'Flywheel',
               'Carburetor_K151'}
    for o in list(bpy.data.collections[COLL].all_objects):
        if o.type != 'MESH' or not o.name.startswith('Part_'):
            continue
        short = o.name[len(P):]
        if short not in changed and any(c.name.startswith('Col_') for c in o.children):
            continue
        M = T.world(o)
        V = [M @ v.co for v in o.data.vertices]
        if short == 'Flywheel':
            lo = [min(v[i] for v in V) for i in range(3)]
            hi = [max(v[i] for v in V) for i in range(3)]
            c = [(a + b) / 2 for a, b in zip(lo, hi)]
            pts = [Vector((c[0] + .17 * math.cos(2 * math.pi * i / 16), y, c[2] + .17 * math.sin(2 * math.pi * i / 16)))
                   for y in (c[1] - .015, c[1] + .015) for i in range(16)]
        elif short == 'Dipstick':  # only what shows: the stopper and the ring
            pts = support([v for v in V if v.z > DIP[-1].z - .008])
        else:
            pts = support(V)
        proxy(o, pts)


def run():
    bpy.context.view_layer.update()
    pan_rail()
    ears()
    move_sockets()
    hoses()
    pan_relief()
    pan_clear_axle()
    drain_plug()
    dipstick()
    T.anchor('Anchor_OilFiller', P + 'ValveCover', FILLER)
    T.anchor('Anchor_RadiatorCap', P + 'Radiator', RAD_CAP)
    bolts_and_holes()
    colliders()
    bpy.context.view_layer.update()
    print('02 triangles', T.tri_report()['02'])
