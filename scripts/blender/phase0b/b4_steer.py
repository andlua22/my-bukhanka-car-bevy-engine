"""Phase 0B step 4 (0B.7, 0B.8, 0B.11): steering box / drag link to +X, column, wheel, levers with boots, cab bolts, starter relay on the shroud.

Runs last: the column bracket is cast onto whatever dashboard b1 left, and every module 04 bolt is replaced."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector

from common import add_socket, bolt_mesh, box_points, collider, give_bolt_mesh
from uaz_tools import bvh, set_origin, world

# ------------------------------------------------------------------ steering box and drag link (module 01)
BOX_D = Vector((.085, 0, .092))  # above the front spring eye; input clear of the shroud tab, tank selector and gas pedal
PITMAN_DX = .013                    # hangs between the spring and the tyre
LINK_F = Vector((.462, -1.615, .435))   # mirrored link joints before the move
LINK_R = Vector((.615, -1.320, .424))
LINK_F1 = LINK_F + Vector((PITMAN_DX, BOX_D.y, 0))
LINK_R1 = Vector((.555, -1.320, .424))  # 60 mm inboard: half the baseline tyre clashes
INPUT_TOP = Vector((.370, -1.640, .7215)) + BOX_D
INPUT_AXIS = Vector((0, .371, .928)).normalized()

# wheel: outer radius as in 0A (within 1.5 mm), but a 20 mm rim as in photo 01, so that it hides no dial face from the eye
RIM_R, RIM_T, HUB_R = .214, .010, .0406

# ------------------------------------------------------------------ levers (module 03): origin x, stem path, knob, boot top
LEVERS = {
    # the stem rises at x .395 beside doghouse latch 1, dips under the driver's seat cushion (x >= .40 from z .87)
    # going forward and comes back up to a knob that stays clear of the wheel, the doghouse and the 4WD lever in every
    # gear and on the way between gears (check_b4 sweeps it with the angles of engine_sim.rs)
    'Part_Drive_GearLever': (.375, [(.02, 0, .03), (.02, 0, .085), (.011, -.025, .115), (-.009, -.115, .138),
                                    (-.009, -.175, .165), (-.010, -.185, .250), (.013, .025, .474)],
                             (.013, .025, .4935), 1.65),
    # short enough to pass under the gear knob when thrown; its knob ends at y -1.054: the doghouse's oil filter bulge
    # (b3) starts in front of -1.05
    'Part_Drive_TransferLever_4WD': (.336, [(0, 0, .03), (0, 0, .110), (0, .012, .19), (0, .056, .29), (0, .090, .352)],
                                     (0, .098, .370), 1.8),
    'Part_Drive_TransferLever_LowRange': (.381, [(0, 0, .03), (0, 0, .110), (-.002, .022, .18), (-.004, .082, .25), (-.004, .122, .300)],
                                          (-.004, .130, .318), 1.8)}


# gear boot: (width scale, x of its axis at the floor, at the neck). Narrowed and moved off latch 1, which swings
# out to x .38 just above the floor
GEAR_BOOT = (.58, .0335, .016)


def shells(bm):
    seen, out = set(), []
    for f0 in bm.faces:
        if f0 in seen:
            continue
        stack, sh = [f0], []
        seen.add(f0)
        while stack:
            f = stack.pop()
            sh.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g not in seen:
                        seen.add(g)
                        stack.append(g)
        out.append(sh)
    return out


def verts(faces):
    return list({v for f in faces for v in f.verts})


def span(faces, M):
    p = [M @ v.co for v in verts(faces)]
    return [(min(q[k] for q in p), max(q[k] for q in p)) for k in range(3)]


def box_uv(bm, faces, scale=.25):
    uv = bm.loops.layers.uv.get('UVMap') or bm.loops.layers.uv.new('UVMap')
    for f in faces:
        f.normal_update()
        a = max(range(3), key=lambda i: abs(f.normal[i]))
        i, j = [k for k in range(3) if k != a]
        for lp in f.loops:
            lp[uv].uv = (lp.vert.co[i] / scale + .5, lp.vert.co[j] / scale + .5)


def tube(bm, M, path, radii, n, mat, smooth=True):
    """Closed tube through the world points `path`; M maps world into the mesh. Caps are triangle fans."""
    path = [Vector(p) for p in path]
    radii = radii if isinstance(radii, (list, tuple)) else [radii] * len(path)
    rings, side = [], None
    for k, p in enumerate(path):
        a = (path[k] - path[k - 1]).normalized() if k else None
        b = (path[k + 1] - path[k]).normalized() if k < len(path) - 1 else None
        t = ((a or b) + (b or a)).normalized()
        if side is None:
            side = t.orthogonal()
        side = (side - t * side.dot(t)).normalized()
        up = t.cross(side)
        rings.append([bm.verts.new(M @ (p + (side * math.cos(2 * math.pi * i / n) + up * math.sin(2 * math.pi * i / n)) * radii[k]))
                      for i in range(n)])
    new = []
    for a, b in zip(rings, rings[1:]):
        for i in range(n):
            new.append(bm.faces.new((a[i], a[(i + 1) % n], b[(i + 1) % n], b[i])))
            new[-1].smooth = smooth
    for loop in (rings[0][::-1], rings[-1]):
        for i in range(1, n - 1):
            new.append(bm.faces.new((loop[0], loop[i], loop[i + 1])))
    for f in new:
        f.material_index = mat
    box_uv(bm, new)
    return new


def cuboid(bm, M, lo, hi, mat):
    v = [bm.verts.new(M @ p) for p in box_points(lo, hi)]  # order: x, then y, then z
    new = [bm.faces.new([v[i] for i in q]) for q in
           ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))]
    for f in new:
        f.material_index = mat
    box_uv(bm, new)
    return new


def commit(bm, o):
    bm.to_mesh(o.data)
    bm.free()
    o.data.update()


# ------------------------------------------------------------------ steering box, drag link
def mirror(name):
    """Reflect a part and its children across x = 0; transforms stay proper, normals stay outward."""
    o = bpy.data.objects[name]
    S = Matrix.Diagonal((-1, 1, 1, 1))
    objs = [o, *o.children_recursive]
    old = {k: world(k).copy() for k in objs}  # world() hands out a live matrix_basis for roots
    for k in objs:
        if k.type == 'MESH' and not k.name.startswith('Bolt_'):
            k.data.transform(S)
            k.data.flip_normals()
    for k in objs:  # parents come first
        k.matrix_parent_inverse = Matrix()
        M = S @ old[k] @ S
        k.matrix_basis = (S @ old[k.parent] @ S).inverted() @ M if k.parent else M
    bpy.context.view_layer.update()


def steering_box():
    o = bpy.data.objects['Part_Susp_SteeringBox']
    M = world(o)
    inv = M.inverted()
    bm = bmesh.new()
    bm.from_mesh(o.data)
    for sh in shells(bm):
        (x0, x1), _, (z0, z1) = span(sh, M)
        if x0 > .44 and z1 < .58:          # pitman arm: its upper end follows the box, the joint stays at link height
            for v in verts(sh):
                p = M @ v.co
                v.co = inv @ (p + Vector((PITMAN_DX, BOX_D.y, BOX_D.z if p.z > .48 else 0)))
        else:
            d = Vector((PITMAN_DX, BOX_D.y, BOX_D.z)) if x0 > .41 else BOX_D   # sector shaft stays with the arm
            for v in verts(sh):
                v.co = inv @ (M @ v.co + d)
    # mounting ear from the box to the web of the frame rail, behind the radiator tank
    cuboid(bm, inv, (.374, -1.668, .612), (.312 + BOX_D.x + .006, -1.608, .648), 1)
    commit(bm, o)
    set_origin(o, M.translation + BOX_D)
    bpy.context.view_layer.update()
    face = .428 + BOX_D.x
    for i, y, z in ((1, -1.725, .613), (2, -1.635, .613), (3, -1.725, .537)):
        y += BOX_D.y
        add_socket(f'Bolt_M10_SteerBox_0{i}', o.name, (face, y, z + BOX_D.z), (1, 0, 0), 'M10', bolt=False)
    bpy.context.view_layer.update()
    collider('Col_Susp_SteeringBox', o.name, [world(o) @ v.co for v in o.data.vertices])


def drag_link():
    o = bpy.data.objects['Part_Susp_DragLink']
    M = world(o)
    inv = M.inverted()
    dF, dR, a = LINK_F1 - LINK_F, LINK_R1 - LINK_R, LINK_R - LINK_F
    socks = {s: world(s) for s in o.children if s.name.startswith('Socket_')}
    bm = bmesh.new()
    bm.from_mesh(o.data)
    for sh in shells(bm):
        (y0, y1) = span(sh, M)[1]
        for v in verts(sh):
            p = M @ v.co
            if y1 - y0 > .15:  # the tube
                t = min(1, max(0, (p - LINK_F).dot(a) / a.length_squared))
            else:
                t = 0 if (y0 + y1) / 2 < -1.47 else 1
            v.co = inv @ (p + dF.lerp(dR, t))
    commit(bm, o)
    for s, m in socks.items():
        m.translation += dF if m.translation.y < -1.47 else dR
        s.matrix_basis = M.inverted() @ m
    bpy.context.view_layer.update()
    # oriented box along the link
    ax = (LINK_R1 - LINK_F1).normalized()
    R = ax.to_track_quat('Y', 'Z').to_matrix().to_4x4()
    R.translation = LINK_F1
    pts = [R.inverted() @ (M @ v.co) for v in o.data.vertices]
    lo, hi = [min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)]
    collider('Col_Susp_DragLink', o.name, box_points(lo, hi, R))


# ------------------------------------------------------------------ column and wheel
def column():
    o = bpy.data.objects['Part_Body_SteeringColumn']
    M = world(o)
    inv = M.inverted()
    bm = bmesh.new()
    bm.from_mesh(o.data)
    # keep only the two switch stalks under the hub
    drop = []
    for sh in shells(bm):
        p = [v.co for v in verts(sh)]
        if not (min(q.z for q in p) > -.09 and max(q.z for q in p) < -.05):
            drop += verts(sh)
    bmesh.ops.delete(bm, geom=drop, context='VERTS')
    BLK, DRK = 0, 2
    hub = M.translation
    d = -M.to_3x3().col[2].normalized()     # down the wheel axis, towards the nose
    at = lambda s: hub + d * s
    J = at(.172)
    K = INPUT_TOP + INPUT_AXIS * .022
    tube(bm, inv, [at(.036), at(.172)], .027, 12, BLK)
    tube(bm, inv, [at(.036), at(.056), at(.090)], [.034, .034, .030], 12, BLK)
    tube(bm, inv, [at(.155), at(.188)], .021, 8, DRK, False)            # upper joint
    low = (K - J).normalized()
    tube(bm, inv, [J, K], .0125, 8, DRK)
    tube(bm, inv, [K - low * .020, K + low * .014], .021, 8, DRK, False)  # lower joint
    tube(bm, inv, [INPUT_TOP - INPUT_AXIS * .030, K], .026, 10, DRK)     # coupling over the box input
    # rubber boot where the shaft goes through the floor
    zf = .737
    P = lambda z: INPUT_TOP + INPUT_AXIS * ((z - INPUT_TOP.z) / INPUT_AXIS.z)
    tube(bm, inv, [P(zf), P(zf + .008), P(zf + .038)], [.034, .032, .027], 12, BLK)
    # strap from the jacket to the dash, with a flange seated on its face
    dash = bpy.data.objects['Part_Body_Dashboard']
    tree, _ = bvh(dash)
    hits = [tree.ray_cast(Vector((hub.x + x, -1.45, z)), Vector((0, -1, 0)), .6)[0] for x in (-.030, 0, .030) for z in (1.182, 1.196, 1.210)]
    yf = max((h.y for h in hits if h), default=-1.758)     # the proudest point under the flange
    clamp = at(.130)
    tube(bm, inv, [at(.115), at(.145)], .033, 12, DRK)
    cuboid(bm, inv, (hub.x - .037, yf + .0006, 1.170), (hub.x + .037, yf + .012, 1.216), DRK)
    for sx in (-.032, .024):
        lo, hi = Vector((hub.x + sx, 0, 0)), Vector((hub.x + sx + .008, 0, 0))
        v = [bm.verts.new(inv @ Vector((x, y, z))) for x in (lo.x, hi.x)
             for y, z in ((yf + .010, 1.176), (yf + .010, 1.208), (clamp.y, clamp.z - .016), (clamp.y, clamp.z + .016))]
        new = [bm.faces.new([v[i] for i in q]) for q in
               ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))]
        bmesh.ops.recalc_face_normals(bm, faces=new)
        for f in new:
            f.material_index = DRK
        box_uv(bm, new)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 4])
    commit(bm, o)
    add_socket('Bolt_M8_SteerCol_Dash', o.name, (hub.x, yf + .012, 1.193), (0, 1, 0), 'M8')
    bpy.context.view_layer.update()
    # click volume: jacket and shaft only, behind the pedals
    pts = []
    for p, r in ((at(.036), .034), (J, .030), (K, .026)):
        pts += [p + Vector((sx * r, sy * r, sz * r)) for sx in (-1, 1) for sy in (-1, 1) for sz in (-.7, .7)]
    collider('Col_Body_SteeringColumn', o.name, pts)


def slim_rim(o):
    """Thin the rim tube to RIM_T about a circle of radius RIM_R - RIM_T and run the spokes out to it."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    all_shells = shells(bm)
    rim = max(all_shells, key=len)
    r = [math.hypot(v.co.x, v.co.y) for v in verts(rim)]
    z = [v.co.z for v in verts(rim)]
    R0, t0, zc = (max(r) + min(r)) / 2, (max(r) - min(r)) / 2, (max(z) + min(z)) / 2
    R1, k = RIM_R - RIM_T, RIM_T / t0
    for v in verts(rim):
        rv = math.hypot(v.co.x, v.co.y)
        s = (R1 + (rv - R0) * k) / rv
        v.co = Vector((v.co.x * s, v.co.y * s, zc + (v.co.z - zc) * k))
    spokes = [sh for sh in all_shells if sh is not rim and max(math.hypot(v.co.x, v.co.y) for v in verts(sh)) > .1]
    for sh in spokes:  # stretched along their own direction, so the cross section stays
        u = sum((v.co for v in verts(sh)), Vector()).to_2d().normalized().to_3d()
        for v in verts(sh):
            v.co += u * (R1 - .004 - .191) * min(1, max(0, (v.co.dot(u) - HUB_R) / (.191 - HUB_R)))
    commit(bm, o)
    col = bpy.data.objects['Col_Body_SteeringWheel']  # the click volume keeps enclosing the rim
    for v in col.data.vertices:
        if math.hypot(v.co.x, v.co.y) > .1:
            v.co.x *= RIM_R / .2125
            v.co.y *= RIM_R / .2125
    return zc


def wheel():
    o = bpy.data.objects['Part_Body_SteeringWheel']
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 4])
    commit(bm, o)
    z = slim_rim(o)
    r = RIM_R - RIM_T
    M = world(o)
    # ten to two; the driver's left is +X, and local -Y is the top of the rim
    for side, sx in (('L', 1), ('R', -1)):
        loc = M @ Vector((sx * r * math.cos(math.radians(25)), -r * math.sin(math.radians(25)), z))
        name = 'Anchor_SteeringWheel_Grip_' + side
        e = bpy.data.objects.get(name) or bpy.data.objects.new(name, None)
        if not e.users_collection:
            o.users_collection[0].objects.link(e)
        e.empty_display_size = .03
        e.parent, e.matrix_parent_inverse = o, Matrix()
        e.matrix_basis = M.inverted() @ Matrix.Translation(loc) @ M.to_3x3().to_4x4()


# ------------------------------------------------------------------ levers and their boots
def lever(name):
    x, path, knob, flare = LEVERS[name]
    o = bpy.data.objects[name]
    boot_name = name.replace('Part_Drive_', 'Boot_')
    # move lever and boot bolt sideways together
    M = world(o)
    T = M.translation.copy()
    T.x = x
    o.matrix_world = Matrix.Translation(T)
    bpy.context.view_layer.update()

    mats = [m.name for m in o.data.materials]
    bm = bmesh.new()
    bm.from_mesh(o.data)
    rubber, metal, knobs = [], [], []
    for sh in shells(bm):
        mat = mats[sh[0].material_index]
        z0 = min(v.co.z for v in verts(sh))
        if mat == 'MAT_Body_Chrome':
            metal.append(sh)
        elif z0 > .2:
            knobs.append(sh)
        else:
            rubber.append(sh)
    # the boot is a static mesh of its own
    boot = bm.copy()
    keep = {v.index for sh in rubber for v in verts(sh)}
    boot.verts.ensure_lookup_table()
    boot.verts.index_update()
    bmesh.ops.delete(boot, geom=[v for v in boot.verts if v.index not in keep], context='VERTS')
    for v in boot.verts:
        if v.co.z > .006 and math.hypot(v.co.x, v.co.y) > 1e-6:  # widen the neck so the stem stays inside while it tilts
            k = 1 + (flare - 1) * min(1, v.co.z / .104)
            v.co.x *= k
            v.co.y *= k
    if 'Gear' in name:
        s, low, neck = GEAR_BOOT
        for v in boot.verts:
            v.co.x = v.co.x * s + low + (neck - low) * min(1, max(0, (v.co.z - .030) / .074))
    b = bpy.data.objects.get(boot_name)
    if b is None:
        me = o.data.copy()
        me.name = boot_name
        b = bpy.data.objects.new(boot_name, me)
        o.users_collection[0].objects.link(b)
    b.matrix_world = Matrix.Translation(T)
    commit(boot, b)

    cur = Vector()
    pts = verts([f for sh in knobs for f in sh])
    for k in range(3):
        cur[k] = (min(v.co[k] for v in pts) + max(v.co[k] for v in pts)) / 2
    for v in pts:
        v.co += Vector(knob) - cur
    bmesh.ops.delete(bm, geom=verts([f for sh in rubber + metal for f in sh]), context='VERTS')
    chrome = mats.index('MAT_Body_Chrome')
    tube(bm, Matrix(), path, [.0105 if 'Gear' in name else .0085] * len(path), 10, chrome)
    commit(bm, o)
    bpy.context.view_layer.update()
    # click volume along the stem
    pts = []
    # gear lever: upper stem and knob only, or the hull would fill the bend and take clicks meant for what is behind it
    stem = [(p, .016) for p in path[-2:]] if 'Gear' in name else [(path[1], .022)] + [(p, .016) for p in path[2:]]
    for p, r in stem + [(knob, .028)]:
        pts += [T + Vector(p) + Vector((sx * r, sy * r, sz * r)) for sx in (-1, 1) for sy in (-1, 1) for sz in (-1, 1)]
    collider(name.replace('Part_', 'Col_'), name, pts)


# ------------------------------------------------------------------ starter relay (module 05)
RELAY_X, RELAY_Z = .368, .950   # on the shroud's rear face, under the voltage regulator


def relay():
    """The 0A relay hung in the air under the dash: bolt its back plate to the radiator shroud."""
    o = bpy.data.objects['Part_Elec_StarterRelay']
    tree, _ = bvh(bpy.data.objects['Part_Body_RadiatorShroud'])
    face = tree.ray_cast(Vector((RELAY_X, -1.45, RELAY_Z)), Vector((0, -1, 0)), .5)[0].y
    M = world(o)
    inv = M.inverted()
    back = min((M @ v.co).y - M.translation.y for v in o.data.vertices)
    o.matrix_world = Matrix.Translation((RELAY_X, face + .0001 - back, RELAY_Z))
    bpy.context.view_layer.update()
    # a tab above the back plate, so that the bolt head has a seat clear of the can
    mats = [m.name for m in o.data.materials]
    bm = bmesh.new()
    bm.from_mesh(o.data)
    cuboid(bm, Matrix(), (-.010, back, .027), (.010, back + .008, .045), mats.index('MAT_Elec_Steel_Bracket'))
    commit(bm, o)
    bpy.context.view_layer.update()
    at = world(o) @ Vector((0, back + .008, .037))
    add_socket('Bolt_M6_StarterRelay', o.name, at, (0, 1, 0), 'M6', bolt=False)


# ------------------------------------------------------------------ bolts
def bolts():
    coll = bpy.data.collections['04_Body_Bukhanka']
    for s in [o for o in coll.all_objects if o.name.startswith('Socket_Bolt_')]:
        if not any(c.name.startswith('Bolt_') for c in s.children):
            name = s.name[len('Socket_'):]
            b = bpy.data.objects.new(name, bolt_mesh(name, name.split('_')[1]))
            s.users_collection[0].objects.link(b)
            b.parent, b.matrix_parent_inverse, b.matrix_basis = s, Matrix(), Matrix()
    for b in [o for o in coll.all_objects if o.type == 'MESH' and o.name.startswith('Bolt_')]:
        mats = [m.name for m in b.data.materials if m]
        mat = mats[0] if mats else 'MAT_UAZ_Steel_Zinc'
        give_bolt_mesh(b, b.name.split('_')[1], mat)
    for me in [m for m in bpy.data.meshes if not m.users and ('_Cab' in m.name or m.name.endswith('_stale'))]:
        bpy.data.meshes.remove(me)


def run():
    mirror('Part_Susp_SteeringBox')
    mirror('Part_Susp_DragLink')
    steering_box()
    drag_link()
    column()
    wheel()
    relay()
    for n in LEVERS:
        lever(n)
    bpy.context.view_layer.update()
    bolts()
    bpy.context.view_layer.update()
