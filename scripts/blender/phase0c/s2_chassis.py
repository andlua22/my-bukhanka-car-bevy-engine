"""0C step 2: module 01 without the wheels.

0C.2 clearances: rear shocks stand on top of the spring U-bolt plates at |x| .563 (mounts rebuilt on the ladder and the
rear axle), front shocks are rebuilt with their eyes along X (the lower end 34 mm further out, clear of the U-bolt
plate; bracket, pin and studs cut back to the eye faces), the drag link is cranked inboard under the front spring so that
the FR tyre never reaches it.  Spring eye hangers moved under their bolt heads and the two body mount brackets that
swallowed the front shackle bolts shortened.  Diff bolt circle onto the flange, tank strap bolts onto the straps.
Then every bolt is seated, every hole cut, colliders rebuilt and the chassis anchors added.
(The ladder already ends at |x| < .59 around y 1.0 since 0A moved that body mount; check_s2 verifies it.)"""
import math
import re

import bmesh
import bpy
from mathutils import Matrix, Vector

import uaz_tools as T
from phase0b.common import add_socket, box_points, collider

SIDE = {'FL': -1, 'RL': -1, 'FR': 1, 'RR': 1}  # sign of X
Z_DIFF = .372
LINK_F = Vector((.475, -1.615, .435))          # front joint on the pitman arm, unchanged
LINK_M = Vector((.375, -1.400, .402))          # crank: inboard of the tyre at full lock, under the spring pack
LINK_R = Vector((.468, -1.250, .405))          # rear joint, just ahead of the knuckle
LINK_R0 = Vector((.555, -1.320, .424))         # where the rear joint was
KNUCKLE = Vector((.550, -1.170, .415))         # inside the knuckle ball, where the steering arm starts
SHOCK_X, SHOCK_Y, SHOCK_LO, SHOCK_UP = .562, 1.150, .537, .815
FRONT_SHOCK_OUT = .034
DIFF_R = .146                                  # bolt circle: heads between the cover (r .137) and the pinion root (.157)


def O(name):
    return bpy.data.objects[name]


def mine():
    """Sockets of module 01 that are not the wheel step's."""
    return [s for s in bpy.data.collections['01_Frame_Suspension'].all_objects if s.name.startswith('Socket_Bolt_')
            and not re.search(r'_M14_|Spare|Lug', s.name) and not s.parent.name.startswith('Part_Wheel')]


# ------------------------------------------------------------------ mesh helpers (world space)
def islands(bm):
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


def sverts(faces):
    return list(dict.fromkeys(v for f in faces for v in f.verts))


def bounds(pts):
    pts = list(pts)
    return (Vector([min(p[k] for p in pts) for k in range(3)]), Vector([max(p[k] for p in pts) for k in range(3)]))


def shell_boxes(o, mat=None):
    """[(lo, hi)] of the connected pieces of `o` in world space, optionally only those using material `mat`."""
    M = T.world(o)
    bm = bmesh.new()
    bm.from_mesh(o.data)
    out = [bounds(M @ v.co for v in sverts(s)) for s in islands(bm)
           if mat is None or any(o.data.materials[f.material_index].name == mat for f in s)]
    bm.free()
    return out


class Edit:
    """bmesh of an object, edited in world coordinates."""

    def __init__(self, o):
        self.o, self.M = o, T.world(o).copy()
        self.inv = self.M.inverted()
        self.bm = bmesh.new()
        self.bm.from_mesh(o.data)

    def box(self, shell):
        return bounds(self.M @ v.co for v in sverts(shell))

    def shift(self, verts, fn):
        for v in verts:
            v.co = self.inv @ fn(self.M @ v.co)

    def mat(self, name):
        names = [m.name for m in self.o.data.materials]
        if name not in names:
            self.o.data.materials.append(bpy.data.materials[name])
            names.append(name)
        return names.index(name)

    def delete(self, shells):
        bmesh.ops.delete(self.bm, geom=sverts([f for s in shells for f in s]), context='VERTS')

    def _finish(self, faces, mat):
        uv = self.bm.loops.layers.uv.active
        i = self.mat(mat)
        bmesh.ops.recalc_face_normals(self.bm, faces=faces)
        for f in faces:
            f.material_index, f.smooth = i, True
            f.normal_update()
            a = max(range(3), key=lambda k: abs(f.normal[k]))
            u, w = [k for k in range(3) if k != a]
            for lp in f.loops:
                if uv:
                    lp[uv].uv = (lp.vert.co[u] / .25 + .5, lp.vert.co[w] / .25 + .5)
        for e in dict.fromkeys(e for f in faces for e in f.edges):
            e.smooth = len(e.link_faces) == 2 and e.calc_face_angle(0) <= math.radians(35)

    def tube(self, path, r, mat, seg=12):
        """Closed tube of radius `r` through world points, mitred at the bends; caps are triangle fans."""
        path = [Vector(p) for p in path]
        rings, side = [], None
        for k, p in enumerate(path):
            a = (p - path[k - 1]).normalized() if k else None
            b = (path[k + 1] - p).normalized() if k < len(path) - 1 else None
            t = ((a or b) + (b or a)).normalized()
            side = (t.orthogonal() if side is None else side - t * side.dot(t)).normalized()
            up = t.cross(side)
            rad = [side * math.cos(2 * math.pi * i / seg) + up * math.sin(2 * math.pi * i / seg) for i in range(seg)]
            if a and b:  # stretch the ring across the bend so the tube keeps its thickness
                n = (b - a).normalized()
                c = max(.5, a.dot(t))
                rad = [q + n * q.dot(n) * (1 / c - 1) for q in rad]
            rings.append([self.bm.verts.new(self.inv @ (p + q * r)) for q in rad])
        new = []
        for a, b in zip(rings, rings[1:]):
            new += [self.bm.faces.new((a[i], a[(i + 1) % seg], b[(i + 1) % seg], b[i])) for i in range(seg)]
        for loop in (rings[0][::-1], rings[-1]):
            new += [self.bm.faces.new((loop[0], loop[i], loop[i + 1])) for i in range(1, seg - 1)]
        self._finish(new, mat)

    def block(self, pts, mat):
        """Box from 8 world points ordered x, then y, then z."""
        v = [self.bm.verts.new(self.inv @ Vector(p)) for p in pts]
        new = [self.bm.faces.new([v[i] for i in q]) for q in
               ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))]
        self._finish(new, mat)

    def done(self):
        self.bm.to_mesh(self.o.data)
        self.bm.free()
        self.o.data.update()


def socket(s, p, axis=None):
    """Move an existing socket (its bolt follows) to a world point, optionally turning it."""
    o = O('Socket_' + s)
    if axis is None:
        axis = T.world(o).to_3x3().col[2]
    add_socket(s, o.parent.name, p, axis, re.search(r'_(M\d+)_', s).group(1), bolt=False)
    bpy.context.view_layer.update()


def box_x(sx, x0, x1, y0, y1, z0, z1):
    return box_points((min(sx * x0, sx * x1), y0, z0), (max(sx * x0, sx * x1), y1, z1))


# ------------------------------------------------------------------ 0C.2 shocks
def rear_shocks():
    ladder = Edit(O('Part_Frame_Ladder'))
    old = []
    for s in islands(ladder.bm):  # the old towers and studs behind the axle
        lo, hi = ladder.box(s)
        if min(abs(lo.x), abs(hi.x)) > .50 and max(abs(lo.x), abs(hi.x)) < .63 and lo.y > 1.20 and hi.y < 1.30 and hi.z > .75:
            old.append(s)
    assert len(old) == 4, f'rear shock towers: {len(old)} shells'
    ladder.delete(old)
    for sx in (-1, 1):  # tower plate on the outer face of the rail, wide at the rail and narrow at the eye
        pts = box_x(sx, .528, .537, 0, 1, .600, .842)
        for i, p in enumerate(pts):
            half = .026 if p.z > .7 else .040
            pts[i] = Vector((p.x, SHOCK_Y + (half if p.y > .5 else -half), p.z))
        ladder.block(pts, 'MAT_UAZ_Frame_MatteBlack')
        ladder.tube([(sx * .536, SHOCK_Y, SHOCK_UP), (sx * (SHOCK_X - .016), SHOCK_Y, SHOCK_UP)], .012,
                    'MAT_UAZ_Frame_MatteBlack')  # spacer between the plate and the upper eye
    ladder.done()

    axle = Edit(O('Part_Axle_Rear'))
    old = []
    for s in islands(axle.bm):  # the old lower studs and their nuts behind the spring
        lo, hi = axle.box(s)
        if min(abs(lo.x), abs(hi.x)) > .55 and max(abs(lo.x), abs(hi.x)) < .65 and lo.y > 1.20 and hi.y < 1.25 and hi.z < .38:
            old.append(s)
    assert len(old) == 4, f'rear shock studs: {len(old)} shells'
    axle.delete(old)
    for sx in (-1, 1):  # upright from the axle tube through the leaf pack to the lower eye, clear of the rail at full bump
        axle.block(box_x(sx, .538, .545, SHOCK_Y - .022, SHOCK_Y + .022, .400, .550), 'MAT_UAZ_Frame_MatteBlack')
    axle.done()

    for c in ('RL', 'RR'):
        sx = SIDE[c]
        o = O('Part_Susp_Shock_' + c)
        lo_p, up_p = Vector((sx * SHOCK_X, SHOCK_Y, SHOCK_LO)), Vector((sx * SHOCK_X, SHOCK_Y, SHOCK_UP))
        T.set_origin(o, (lo_p + up_p) / 2)
        bpy.context.view_layer.update()
        e = Edit(o)
        e.delete(islands(e.bm))
        for p in (lo_p, up_p):
            e.tube([p - Vector((.016, 0, 0)), p + Vector((.016, 0, 0))], .022, 'MAT_UAZ_Bushing_Rubber')
        e.tube([lo_p + Vector((0, 0, .016)), Vector((sx * SHOCK_X, SHOCK_Y, .705))], .0165, 'MAT_UAZ_Steel_BlackOxide')
        e.tube([Vector((sx * SHOCK_X, SHOCK_Y, .640)), up_p - Vector((0, 0, .016))], .024, 'MAT_UAZ_Shock_SovietBlue')
        e.done()
        for end, p in (('Bot', lo_p), ('Top', up_p)):
            socket(f'Bolt_M12_Shock_{c}_{end}', p + Vector((sx * .016, 0, 0)), (sx, 0, 0))


def front_shocks():
    """The lower eyes cut the edge of the U-bolt plate and both eyes sat crosswise to their pins: rebuild them along X,
    lean the lower end out, the upper mount stays."""
    eyes = {}
    for c in ('FL', 'FR'):
        sx = SIDE[c]
        o = O('Part_Susp_Shock_' + c)
        lo_c, up_c = sorted(((a + b) / 2 for a, b in shell_boxes(o, 'MAT_UAZ_Bushing_Rubber')), key=lambda p: p.z)
        lo_p = lo_c + Vector((sx * FRONT_SHOCK_OUT, 0, 0))
        eyes[sx] = (lo_p, up_c)
        d = (up_c - lo_p).normalized()
        e = Edit(o)
        e.delete(islands(e.bm))
        for p in (lo_p, up_c):
            e.tube([p - Vector((.016, 0, 0)), p + Vector((.016, 0, 0))], .019, 'MAT_UAZ_Bushing_Rubber')
        e.tube([lo_p + d * .017, lo_p.lerp(up_c, .65)], .0165, 'MAT_UAZ_Steel_BlackOxide')
        e.tube([lo_p.lerp(up_c, .50), up_c - d * .030], .022, 'MAT_UAZ_Shock_SovietBlue')
        e.tube([up_c - d * .034, up_c - d * .012], .011, 'MAT_UAZ_Steel_BlackOxide')  # neck under the upper eye
        e.done()
        for end, p in (('Bot', lo_p), ('Top', up_c)):
            socket(f'Bolt_M12_Shock_{c}_{end}', p + Vector((sx * .016, 0, 0)), (sx, 0, 0))

    def clamp(edit, shell, sx, x):
        """Cut a shell back to |x| <= x."""
        edit.shift(sverts(shell), lambda p: Vector((sx * min(sx * p.x, x), p.y, p.z)))

    axle = Edit(O('Part_Axle_Front'))
    n = 0
    for s in islands(axle.bm):  # their studs on the axle go with them
        lo, hi = axle.box(s)
        if .40 < min(abs(lo.x), abs(hi.x)) and max(abs(lo.x), abs(hi.x)) < .50 and lo.y > -1.11 and hi.y < -1.06 and hi.z < .38:
            sx = 1 if lo.x > 0 else -1
            axle.shift(sverts(s), lambda p: p + Vector((sx * FRONT_SHOCK_OUT, 0, 0)))
            x = abs(eyes[sx][0].x)
            clamp(axle, s, sx, x + .016 if max(abs(lo.x), abs(hi.x)) > .48 else x - .025)  # pin : boss
            n += 1
    assert n == 4, f'front shock studs: {n} shells'
    axle.done()
    ladder = Edit(O('Part_Frame_Ladder'))
    n = 0
    for s in islands(ladder.bm):  # upper mounts: bracket behind the body tube, pin ending under the bolt head
        lo, hi = ladder.box(s)
        if not (lo.y > -1.11 and hi.y < -1.03 and lo.z > .59 and hi.z < .71 and hi.x - lo.x < .08):
            continue
        sx = 1 if lo.x > 0 else -1
        clamp(ladder, s, sx, abs(eyes[sx][1].x) + .016 if hi.z - lo.z < .03 else .408)
        n += 1
    assert n == 4, f'front shock mounts: {n} shells'
    ladder.done()


# ------------------------------------------------------------------ spring hangers
def eye_face(c, p):
    """Outer |x| of the spring bushing at world point p."""
    for lo, hi in shell_boxes(O('Part_Susp_LeafSpring_' + c)):
        if hi.z - lo.z < .05 and lo.y < p.y < hi.y and lo.z < p.z < hi.z:
            return max(abs(lo.x), abs(hi.x))
    raise ValueError('no spring eye at %s %s' % (c, tuple(p)))


def hangers():
    """0A-built hanger plates and two body mount brackets stood through the spring eye and shackle bolt heads."""
    ladder = Edit(O('Part_Frame_Ladder'))
    shells = [(ladder.box(s), s) for s in islands(ladder.bm)]
    for c, sx in SIDE.items():
        p = T.world(O(f'Socket_Bolt_M12_SpringEye_{c}_01')).translation
        face = eye_face(c, p)
        plate = [(b, s) for b, s in shells if b[1].x - b[0].x < .012 and b[0].y < p.y < b[1].y and b[1].z < .60
                 and abs(sx * (b[0].x + b[1].x) / 2 - face) < .012]
        assert len(plate) == 1, f'hanger plate {c}: {len(plate)}'
        (lo, hi), s = plate[0]
        d = face - .0005 - max(abs(lo.x), abs(hi.x))  # just inside the eye face (no z-fighting), under the bolt head
        ladder.shift(sverts(s), lambda q: Vector((q.x + sx * d, q.y, q.z + (p.z + .016 - hi.z if q.z > p.z - .02 else 0))))
    n = 0
    for c in ('FL', 'FR'):
        sx = SIDE[c]
        p = T.world(O(f'Socket_Bolt_M12_Shackle_{c}_02')).translation
        for (lo, hi), s in shells:
            if s[0].is_valid and lo.y < p.y < hi.y and lo.z < p.z < hi.z and sx * (lo.x + hi.x) > 0 and hi.x - lo.x < .2:
                ladder.shift(sverts(s), lambda q: Vector((q.x, q.y, q.z + .091 if q.z < .60 else q.z)))
                n += 1
    assert n == 2, f'body mount brackets over the shackle bolts: {n}'
    ladder.done()


def hanger_holes():
    """The spring eye bolts pass through the hanger plate too."""
    for c in SIDE:
        s = O(f'Socket_Bolt_M12_SpringEye_{c}_01')
        print('s2 hanger hole', c, T.cut_hole(s, part='Part_Frame_Ladder'))
        del s['hole_part']
        bpy.context.view_layer.update()


# ------------------------------------------------------------------ 0C.2 drag link
def drag_link():
    o = O('Part_Susp_DragLink')
    e = Edit(o)
    tube, rear = [], []
    for s in islands(e.bm):
        lo, hi = e.box(s)
        if hi.y - lo.y > .15:
            tube.append(s)
        elif (lo.y + hi.y) / 2 > -1.47:
            rear.append(s)
    assert len(tube) == 1 and len(rear) == 2, (len(tube), len(rear))
    d = LINK_R - LINK_R0
    for s in rear:
        e.shift(sverts(s), lambda p: p + d)
    low = min(e.box(s)[0].z for s in rear)
    e.delete(tube)
    e.tube([LINK_F, LINK_M, LINK_R], .018, 'MAT_UAZ_Frame_MatteBlack')
    e.done()
    socket('Bolt_M10_DragLink_02', (LINK_R.x, LINK_R.y, low), (0, 0, -1))  # reached from underneath
    axle = Edit(O('Part_Axle_Front'))  # the knuckle's steering arm, on top of the rear joint (there was none)
    axle.tube([(LINK_R.x, LINK_R.y, .437), KNUCKLE], .013, 'MAT_UAZ_CastIron_Axle')
    axle.done()


# ------------------------------------------------------------------ diff covers and tank straps
def diffs():
    """The cover dome and the pinion housing swallowed half of the cover bolts' heads."""
    for name, yc, xc, toward in (('Part_Axle_Front', -1.15, .110, 1), ('Part_Axle_Rear', 1.15, .060, -1)):
        e = Edit(O(name))
        dome = pinion = None
        for s in islands(e.bm):
            lo, hi = e.box(s)
            if hi.x - lo.x > .2 and hi.x - lo.x < .3 and hi.z - lo.z > .25:
                dome = s
            elif hi.x - lo.x < .13 and lo.x > -.01 and hi.x < .18 and .12 < hi.y - lo.y < .15 and \
                    max(abs(lo.y - yc), abs(hi.y - yc)) > .22 and min(abs(lo.y - yc), abs(hi.y - yc)) < .11:
                pinion = s
        assert dome and pinion, name

        def shrink(p):
            if p.x <= xc + .001:
                return p
            return Vector((p.x, yc + (p.y - yc) * .71, Z_DIFF + (p.z - Z_DIFF) * .80))
        e.shift(sverts(dome), shrink)

        def back(p):  # its root ends at the flange rim instead of under the cover bolts
            if (p.y - yc) * toward < .157:
                return Vector((p.x, yc + toward * .157, p.z))
            return p
        e.shift(sverts(pinion), back)
        # a neck keeps the root joined to the cover behind the flange, where no bolt is
        e.tube([(xc - .045, yc + toward * .125, .387), (xc - .045, yc + toward * .159, .387)], .040, 'MAT_UAZ_CastIron_Axle')
        e.done()
    for c in ('F', 'R'):
        yc = -1.15 if c == 'F' else 1.15
        for i in range(1, 11):
            s = f'Bolt_M8_Diff{c}_{i:02d}'
            p = T.world(O('Socket_' + s)).translation
            v = Vector((0, p.y - yc, p.z - Z_DIFF)).normalized() * DIFF_R
            socket(s, (p.x, yc + v.y, Z_DIFF + v.z), (1, 0, 0))


def tank_straps():
    for c, tank, sx in (('L', 'Part_Fuel_Tank_Left', -1), ('R', 'Part_Fuel_Tank_Right', 1)):
        straps = [b for b in shell_boxes(O(tank), 'MAT_UAZ_Frame_MatteBlack') if b[1].z - b[0].z > .2]
        for i, (lo, hi) in enumerate(sorted(straps, key=lambda b: b[0].y), 1):
            outer = max(abs(lo.x), abs(hi.x))
            socket(f'Bolt_M8_TankStrap_{c}_{i:02d}', (sx * (outer - .017), (lo.y + hi.y) / 2, hi.z), (0, 0, 1))


def rear_ubolts():
    """The new tyre's sidewall met the outer U-bolt legs at full droop (2.7 mm): the rear U-bolts sit 4 mm inboard."""
    for c, sx in (('RL', -1), ('RR', 1)):
        for i in (1, 2):
            n = f'Bolt_UBolt_Leaf_{c}_{i:02d}'
            p = T.world(O('Socket_' + n)).translation.copy()
            o = O('Socket_' + n)
            M = T.world(o).copy()
            M.translation = p - Vector((sx * .004, 0, 0))
            o.matrix_world = M
    bpy.context.view_layer.update()


# ------------------------------------------------------------------ bolts, holes
def bolts():
    bpy.context.view_layer.update()
    socks = [s for s in mine() if T.needs_hole(s)]
    res = {}
    for s in sorted(socks, key=lambda s: s.name):
        T.seat_bolt(s)
        bpy.context.view_layer.update()
    for s in sorted(socks, key=lambda s: s.name):
        res.setdefault(T.cut_hole(s), []).append(s.name)
        bpy.context.view_layer.update()
    print('s2 holes:', {k: len(v) for k, v in res.items()}, {k: v for k, v in res.items() if k != 'cut'})


# ------------------------------------------------------------------ colliders, anchors
def mesh_points(o):
    M = T.world(o)
    return [M @ v.co for v in o.data.vertices]


def colliders():
    for c in SIDE:
        for n in (f'Susp_Shock_{c}',):
            collider('Col_' + n, 'Part_' + n, box_points(*bounds(mesh_points(O('Part_' + n)))))
    for n in ('Axle_Front', 'Axle_Rear', 'Frame_Ladder'):
        collider('Col_' + n, 'Part_' + n, box_points(*bounds(mesh_points(O('Part_' + n)))))
    # the link is bent: hull of the tube itself, not of its box
    collider('Col_Susp_DragLink', 'Part_Susp_DragLink', mesh_points(O('Part_Susp_DragLink')))
    for o in bpy.data.collections['COL_Colliders'].objects:  # no loose vertices in any chassis proxy
        if o.parent and o.parent.name in bpy.data.collections['01_Frame_Suspension'].all_objects and \
                not o.parent.name.startswith('Part_Wheel'):
            bm = bmesh.new()
            bm.from_mesh(o.data)
            loose = [v for v in bm.verts if not v.link_faces]
            if loose:
                bmesh.ops.delete(bm, geom=loose, context='VERTS')
                bm.to_mesh(o.data)
            bm.free()


def eye_centres(name, mat='MAT_UAZ_Bushing_Rubber'):
    return [(lo + hi) / 2 for lo, hi in shell_boxes(O(name), mat)]


def anchors():
    bpy.context.view_layer.update()
    for end, axle, c in (('FrontAxle', 'Part_Axle_Front', 'F'), ('RearAxle', 'Part_Axle_Rear', 'R')):
        ps = [T.world(O(f'Socket_Bolt_M10_Diff{c}Pinion_0{i}')).translation for i in range(1, 5)]
        T.anchor('Anchor_Yoke_' + end, axle, sum(ps, Vector()) / 4)
    for c, sx in SIDE.items():
        front = c[0] == 'F'
        axle = 'Part_Axle_Front' if front else 'Part_Axle_Rear'
        y_axle = -1.15 if front else 1.15
        lo_eye, up_eye = sorted(eye_centres('Part_Susp_Shock_' + c), key=lambda p: p.z)
        T.anchor(f'Anchor_Shock_{c}_Top', 'Part_Frame_Ladder', up_eye)
        T.anchor(f'Anchor_Shock_{c}_Bot', axle, lo_eye)
        spring = 'Part_Susp_LeafSpring_' + c
        a, b = sorted(eye_centres(spring), key=lambda p: p.y)
        T.anchor(f'Anchor_Spring_{c}_Front', 'Part_Frame_Ladder', a)
        T.anchor(f'Anchor_Spring_{c}_Rear', 'Part_Frame_Ladder', b)
        leaves = shell_boxes(O(spring), 'MAT_UAZ_Spring_Steel')
        lo, hi = min(leaves, key=lambda q: q[0].z)
        T.anchor(f'Anchor_Spring_{c}_Axle', axle, ((lo.x + hi.x) / 2, y_axle, lo.z))
        # src/ lifts at |x| .519 on the axle line: the lowest surface there, of the axle or the spring plate under it
        hits = [t.ray_cast(Vector((sx * .519, y_axle, 0)), Vector((0, 0, 1)), 1)[0]
                for t in (T.bvh(O(axle))[0], T.bvh(O(spring))[0])]
        T.anchor(f'Anchor_Jack_{c}', axle, (sx * .519, y_axle, min(h.z for h in hits if h)))


def run():
    bpy.context.view_layer.update()
    rear_shocks()
    front_shocks()
    hangers()
    drag_link()
    diffs()
    tank_straps()
    rear_ubolts()
    bolts()
    hanger_holes()
    colliders()
    anchors()
    bpy.context.view_layer.update()
