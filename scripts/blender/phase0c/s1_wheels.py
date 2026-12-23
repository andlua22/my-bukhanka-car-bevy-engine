"""Phase 0C.6 wheels (module 01): one deep-dish rim and one tyre shared by all five wheels, the spare split into
rim + Part_Wheel_Tire_Spare, lug holes with 60 degree seats, spare carrier holes, wheel colliders.

Wheel frame used by the builders: a = along the axle, + outboard; (r, t) = radius and angle in the wheel plane.
Road wheels: a -> local X * sign(world X), t = 0 -> +Y, t = 90 -> +Z.  Spare (lies flat, face down): a -> -Z,
t = 0 -> +X, t = 90 -> -Y."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.geometry import delaunay_2d_cdt

import uaz_tools as T
from phase0b.common import collider

CORNERS = ('FL', 'FR', 'RL', 'RR')
COLL = '01_Frame_Suspension'
TAU = 2 * math.pi

TYRE_R, TYRE_W = .3725, .229
RIM_R = .2205
RIM_HW = .0885  # half width over the flanges

# disc, front face (r, a); the back face is DISC_T further inboard
DISC_T = .009
BORE_R = .050
FACE_A = .053  # flat ring that carries the lug seats
LUG_RING_R = .086
SLOT_IN, SLOT_OUT = (.110, .022), (.164, .028)
DISC_EDGE = (.190, .044)
LUG_R = .0698  # half the 139.7 mm pitch circle: where the existing lug sockets are
SOCKET_A = .049  # lug sockets sit this far outboard of the wheel centre
NUT_SEAT_R = .00977  # seat radius at the socket plane: the nut's cone tip circle (9.5 mm) rests there
TAN30 = math.tan(math.radians(30))  # 60 degree included cone
SLOT_R, SLOT_HALF, SLOT_W = .137, .0155, .0125  # centre radius, half straight length, end radius
SLOT_PHASE = 36.0  # degrees; lugs are at 0, 72, ...
SPARE_HOLE_R = .0066  # 0.55 * M12

PITCHES = 28
NT = 40  # tyre segments
NB = ND = 30  # rim barrel and disc segments: equal, so the disc edge meets the barrel cleanly


def pol(r, t):
    return (r * math.cos(t), r * math.sin(t))


def ring(r, n, phase=0.0):
    return [pol(r, phase + TAU * i / n) for i in range(n)]


class Build:
    """Vertices in wheel coordinates (a, u, v) and faces with a material name."""

    def __init__(self):
        self.v, self.f = [], []

    def vert(self, a, u, v):
        self.v.append((a, u, v))
        return len(self.v) - 1

    def loop(self, pts2d, a):
        return [self.vert(a(math.hypot(*p)) if callable(a) else a, *p) for p in pts2d]

    def face(self, idx, mat):
        self.f.append((tuple(idx), mat))

    def bridge(self, a, b, mat):
        """Quads between two loops of equal length."""
        n = len(a)
        for i in range(n):
            j = (i + 1) % n
            self.face((a[i], a[j], b[j], b[i]), mat)

    def fan(self, centre, loop, mat):
        for i in range(len(loop)):
            self.face((centre, loop[i], loop[(i + 1) % len(loop)]), mat)

    def revolve(self, profile, n, mats, closed=True):
        """Surface of revolution of the (r, a) profile; r = 0 points become a single vertex.  mats: per segment."""
        loops = [[self.vert(a, 0, 0)] if r == 0 else self.loop(ring(r, n), a) for r, a in profile]
        m = len(loops) if closed else len(loops) - 1
        for k in range(m):
            p, q = loops[k], loops[(k + 1) % len(loops)]
            mat = mats(k) if callable(mats) else mats
            if len(p) == 1 and len(q) == 1:
                continue
            if len(p) == 1:
                self.fan(p[0], q, mat)
            elif len(q) == 1:
                self.fan(q[0], p, mat)
            else:
                self.bridge(p, q, mat)

    def fill(self, outer, inners, a, mat):
        """Constrained Delaunay fill of `outer` minus `inners` (2D point lists); returns the vertex loops."""
        loops2d = [outer, *inners]
        pts, edges, loops = [], [], []
        for l in loops2d:
            s = len(pts)
            pts += [Vector(p) for p in l]
            edges += [(s + i, s + (i + 1) % len(l)) for i in range(len(l))]
            loops.append(self.loop(l, a))
        ids = [i for l in loops for i in l]
        vs, _, tris, orig, _, _ = delaunay_2d_cdt(pts, edges, [], 0, 1e-7)
        assert len(vs) == len(pts), 'constraint loops cross'

        def inside(p, poly):
            c = False
            for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
                if (y0 > p[1]) != (y1 > p[1]) and p[0] < x0 + (p[1] - y0) / (y1 - y0) * (x1 - x0):
                    c = not c
            return c
        for t in tris:
            c = sum((vs[i] for i in t), Vector((0, 0))) / 3
            if inside(c, outer) and not any(inside(c, h) for h in inners):
                self.face([ids[orig[i][0]] for i in t], mat)
        return loops

    def prism(self, p0, p1, radius, n, mat):
        """Closed n-gon cylinder from p0 to p1 (wheel coordinates)."""
        p0, p1 = Vector(p0), Vector(p1)
        z = (p1 - p0).normalized()
        x = z.orthogonal().normalized()
        y = z.cross(x)
        ls = [[self.vert(*(p + radius * (x * math.cos(TAU * i / n) + y * math.sin(TAU * i / n)))) for i in range(n)]
              for p in (p0, p1)]
        self.bridge(ls[0], ls[1], mat)
        for l in ls:
            for i in range(1, n - 1):
                self.face((l[0], l[i], l[i + 1]), mat)

    def mesh(self, name, to_local, mats):
        """New mesh datablock: verts mapped by to_local(a, u, v), shells turned outward, smooth with sharp > 35 deg."""
        bm = bmesh.new()
        vs = [bm.verts.new(to_local(*c)) for c in self.v]
        for idx, mat in self.f:
            f = bm.faces.new([vs[i] for i in idx])
            f.material_index = mats.index(mat)
        bmesh.ops.triangulate(bm, faces=bm.faces, quad_method='BEAUTY')
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.normal_update()
        seen = set()
        for f0 in bm.faces:  # any shell still inside out is turned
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
            c = sh[0].verts[0].co
            if sum((f.verts[0].co - c).dot((f.verts[1].co - c).cross(f.verts[2].co - c)) for f in sh) < 0:
                bmesh.ops.reverse_faces(bm, faces=sh)
        bm.normal_update()
        uv = bm.loops.layers.uv.new('UVMap')
        for f in bm.faces:
            f.smooth = True
            n = f.normal
            k = max(range(3), key=lambda i: abs(n[i]))
            for l in f.loops:
                p = l.vert.co
                l[uv].uv = (p[(k + 1) % 3] / .75 + .5, p[(k + 2) % 3] / .75 + .5)
        for e in bm.edges:
            e.smooth = len(e.link_faces) == 2 and e.calc_face_angle(0) < math.radians(35)
        old = bpy.data.meshes.get(name)
        if old:
            old.name = name + '_old'
        me = bpy.data.meshes.new(name)
        for m in mats:
            me.materials.append(T.hole_material() if m == T.HOLE_MAT else bpy.data.materials[m])
        bm.to_mesh(me)
        bm.free()
        return me


OLIVE, DARK, STEEL, HUB = 'MAT_UAZ_Rim_OliveGrey', 'MAT_UAZ_Rim_InnerDark', 'MAT_UAZ_Steel_Machined', 'MAT_UAZ_Hub_Anodized'
BRASS, BUSH = 'MAT_UMZ_Brass_Copper', 'MAT_UAZ_Bushing_Rubber'
RIM_MATS = [OLIVE, DARK, STEEL, HUB, BRASS, BUSH, T.HOLE_MAT]
RUBBER, TREAD = 'MAT_UAZ_Tire_Rubber', 'MAT_UAZ_Tire_Tread'


def slot_loop(t):
    """Stadium vent slot, long side tangential, centred at angle t."""
    c = Vector(pol(SLOT_R, t))
    rad = c.normalized()
    tan = Vector((-rad.y, rad.x))
    out = []
    for side in (1, -1):
        for i in range(6):
            q = math.radians(-90 + 36 * i)
            p = c + tan * side * (SLOT_HALF + SLOT_W * math.cos(q)) + rad * side * SLOT_W * math.sin(q)
            out.append((p.x, p.y))
    return out


def disc_a(r, back=0.0):
    (r0, a0), (r1, a1) = SLOT_IN, SLOT_OUT
    return a0 + (a1 - a0) * (r - r0) / (r1 - r0) - back


def disc(b, extra_holes=()):
    """Pressed wheel disc with 5 lug seats, 5 vent slots and `extra_holes` [(angle, r, radius)] in the slot ring."""
    lug_top = NUT_SEAT_R + TAN30 * (FACE_A - SOCKET_A)
    lug_bore = .55 * .014
    low_a = SOCKET_A - (NUT_SEAT_R - lug_bore) / TAN30
    lugs = [math.radians(72 * k) for k in range(5)]
    slots = [math.radians(SLOT_PHASE + 72 * k) for k in range(5)]
    faces = []
    for back, mat, hole_r in ((0.0, OLIVE, lug_top), (DISC_T, DARK, lug_bore)):
        holes = [[tuple(Vector(pol(LUG_R, t)) + Vector(p)) for p in ring(hole_r, 12, t)] for t in lugs]
        lug_out, bore, *hl = b.fill(ring(LUG_RING_R, ND), [ring(BORE_R, ND // 2), *holes], FACE_A - back, mat)
        mid = b.loop(ring(.099, ND), .042 - back)
        b.bridge(lug_out, mid, mat)
        extra = [[tuple(Vector(pol(r, t)) + Vector(p)) for p in ring(rad, 12)] for t, r, rad in extra_holes]
        outer, inner, *sl = b.fill(ring(SLOT_OUT[0], ND), [ring(SLOT_IN[0], ND), *map(slot_loop, slots), *extra],
                                   lambda r, back=back: disc_a(r, back), mat)
        b.bridge(mid, inner, mat)
        edge = b.loop(ring(DISC_EDGE[0], ND), DISC_EDGE[1] - back)
        b.bridge(outer, edge, mat)
        faces.append((bore, hl, sl, edge))
    (bore0, lug0, slot0, edge0), (bore1, lug1, slot1, edge1) = faces
    b.bridge(bore0, bore1, DARK)
    b.bridge(edge0, edge1, DARK)
    for top, bot, t in zip(lug0, lug1, lugs):
        seat = [b.vert(low_a, *(Vector(pol(LUG_R, t)) + Vector(p))) for p in ring(lug_bore, 12, t)]
        b.bridge(top, seat, STEEL)  # 60 degree seat
        b.bridge(seat, bot, T.HOLE_MAT)
    for k, (top, bot) in enumerate(zip(slot0, slot1)):
        b.bridge(top, bot, DARK if k < 5 else T.HOLE_MAT)


# barrel section, closed: tyre side then axle side
BARREL = [(RIM_R, RIM_HW), (RIM_R, .080), (.203, .072), (.201, .045), (.186, .030), (.186, -.045), (.201, -.060),
          (.203, -.072), (RIM_R, -.080), (RIM_R, -RIM_HW), (.213, -RIM_HW), (.179, -.045), (.179, .030), (.213, RIM_HW)]


def rim(front, spare_holes=()):
    b = Build()
    disc(b, spare_holes)
    b.revolve(BARREL, NB, lambda k: OLIVE if k in (0, 1, 8, 9, 12, 13) else DARK)
    if front:  # manual free-wheel hub
        b.revolve([(0, .0525), (.055, .0525), (.055, .062), (.051, .066), (.041, .067), (.040, .088), (.034, .090),
                   (.034, .101), (.023, .102), (.022, .105), (0, .105)], 16,
                  lambda k: HUB if k in (4, 8, 9) else STEEL, closed=False)
        bar = [b.vert(a, u, v) for a in (.104, .109) for u, v in ((-.018, -.004), (.018, -.004), (.018, .004), (-.018, .004))]
        for ix in ((0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
            b.face([bar[i] for i in ix], HUB)
        head = (.047, .060, .070)
    else:  # plain grease cap
        b.revolve([(0, .0525), (.054, .0525), (.054, .061), (.040, .063), (.031, .065), (.029, .074), (0, .076)], 16,
                  lambda k: DARK if k == 1 else STEEL, closed=False)
        head = (.043, .060, .068)
    r, a0, a1 = head
    for k in range(6):
        u, v = pol(r, math.radians(30 + 60 * k))
        b.prism((a0, u, v), (a1, u, v), .0045, 6, STEEL)
    # valve stem through the outer part of the disc, between two slots
    b.prism((.024, .172, 0), (.036, .169, 0), .0085, 6, BUSH)
    b.prism((.033, .170, 0), (.056, .163, 0), .0045, 6, BRASS)
    b.prism((.054, .1635, 0), (.064, .1605, 0), .0055, 6, HUB)
    return b


# tyre carcass section (r, a): outside from the inboard bead to the outboard bead, then back along the inside
_HALF = [(.205, .078), (.214, .092), (.236, .1055), (.268, .1145), (.292, .1115), (.296, .1140), (.320, .1075),
         (.346, .096), (.359, .072)]
CARCASS = [(r, -a) for r, a in _HALF] + [(.3612, 0)] + _HALF[::-1] + \
          [(.205, .068), (.262, .097), (.338, .066), (.347, 0), (.338, -.066), (.262, -.097), (.205, -.068)]


def tyre():
    b = Build()
    b.revolve(CARCASS, NT, RUBBER)
    pitch = TAU / PITCHES

    def at(a, r, t):
        return b.vert(a, *pol(r, t))

    def block(sections):
        """Lofted tread block; sections = [[(a, r, t) x 4] ...] as top0, top1, bottom1, bottom0."""
        loops = [[at(*p) for p in s] for s in sections]
        for p, q in zip(loops, loops[1:]):
            b.bridge(p, q, TREAD)
        b.face(loops[0], TREAD)
        b.face(loops[-1][::-1], TREAD)

    for i in range(PITCHES):
        for side in (-1, 1):
            t = i * pitch + (0 if side < 0 else pitch / 2)
            # shoulder lug: across the tread edge and down onto the sidewall
            path = [((.052, TYRE_R), (.052, .356), .31), ((.090, .3695), (.083, .354), .31),
                    ((.110, .338), (.098, .338), .23)]
            block([[(side * ta, tr, t - w * pitch), (side * ta, tr, t + w * pitch),
                    (side * ba, br, t + w * pitch), (side * ba, br, t - w * pitch)] for (ta, tr), (ba, br), w in path])
            # centre block: slanted, the two rows form a chevron
            t2 = t + pitch * .22
            block([[(side * a, TYRE_R, t2 + s - .29 * pitch), (side * a, TYRE_R, t2 + s + .29 * pitch),
                    (side * a, .356, t2 + s + .33 * pitch), (side * a, .356, t2 + s - .33 * pitch)]
                   for a, s in ((.005, 0), (.043, .42 * pitch))])
    return b


def road_map(sign):
    return lambda a, u, v: Vector((sign * a, u, v))


def spare_map(a, u, v):
    return Vector((u, -v, -a))


def set_mesh(o, me):
    old, o.data = o.data, me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = o.name


def cylinder_points(centre, radius, width, axis, n=12):
    pts = []
    for h in (-width / 2, width / 2):
        for u, v in ring(radius, n):
            p = Vector((h, u, v)) if axis == 'X' else Vector((u, v, h))
            pts.append(centre + p)
    return pts


def colliders(o, radius, width, axis):
    collider('Col_' + o.name[len('Part_'):], o.name, cylinder_points(T.world(o).translation, radius, width, axis))


def run():
    O = bpy.data.objects
    bpy.context.view_layer.update()
    for c in CORNERS:
        r, t = O['Part_Wheel_Rim_' + c], O['Part_Wheel_Tire_' + c]
        M = T.world(r)
        sign = 1 if M.translation.x > 0 else -1
        to = road_map(sign)
        set_mesh(r, rim(M.translation.y < 0).mesh(r.name, to, RIM_MATS))
        set_mesh(t, tyre().mesh(t.name, to, [RUBBER, TREAD]))

    spare = O['Part_Wheel_Spare']
    socks = [O['Socket_Bolt_M12_Spare_0%d' % i] for i in (1, 2)]
    S = T.world(spare)
    holes, where = [], []
    for s in socks:  # the carrier bolts go through two extra holes where the sockets already are
        p = S.inverted() @ T.world(s).translation
        u, v = p.x, -p.y
        holes.append((math.atan2(v, u), math.hypot(u, v), SPARE_HOLE_R))
        where.append((s, p))
    set_mesh(spare, rim(False, holes).mesh(spare.name, spare_map, RIM_MATS))
    tire = O.get('Part_Wheel_Tire_Spare')
    if tire is None:
        tire = O.new('Part_Wheel_Tire_Spare', bpy.data.meshes.new('Part_Wheel_Tire_Spare'))
        bpy.data.collections[COLL].objects.link(tire)
    tire.parent, tire.matrix_parent_inverse, tire.matrix_basis = spare, Matrix(), Matrix()
    set_mesh(tire, tyre().mesh(tire.name, spare_map, [RUBBER, TREAD]))
    bpy.context.view_layer.update()
    for s, p in where:  # onto the outer (lower) face of the disc, same axis
        a = disc_a(math.hypot(p.x, p.y))
        M = T.world(s)
        M.translation = T.world(spare) @ Vector((p.x, p.y, -a))
        s.matrix_basis = (T.world(spare) @ s.matrix_parent_inverse).inverted() @ M
    bpy.context.view_layer.update()

    for c in CORNERS:
        for i in range(1, 6):
            T.seat_bolt(O['Socket_Bolt_M14_Lug_%s_0%d' % (c, i)])
    bpy.context.view_layer.update()

    for c in CORNERS:
        colliders(O['Part_Wheel_Rim_' + c], RIM_R, 2 * RIM_HW, 'X')
        colliders(O['Part_Wheel_Tire_' + c], TYRE_R, TYRE_W, 'X')
    colliders(spare, RIM_R, 2 * RIM_HW, 'Z')
    colliders(tire, TYRE_R, TYRE_W, 'Z')
    for m in [m for m in bpy.data.meshes if m.users == 0 and m.name.startswith(('Part_Wheel', 'Col_Wheel'))]:
        bpy.data.meshes.remove(m)
    bpy.context.view_layer.update()
    total = 0
    for o in bpy.data.collections[COLL].all_objects:
        if o.type == 'MESH' and (o.name.startswith('Part_Wheel') or o.name.startswith('Bolt_M14_Lug')):
            total += T.tris(o)
    print('s1 wheels: rim %d (spare %d) tyre %d, wheels with lug nuts %d triangles' %
          (T.tris(O['Part_Wheel_Rim_FL']), T.tris(spare), T.tris(tire), total))
