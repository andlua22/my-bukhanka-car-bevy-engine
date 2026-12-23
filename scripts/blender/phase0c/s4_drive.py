"""Phase 0C step s4: drivetrain (module 03). PLAN 0C.2-0C.5, 0C.7, 0C.9.

Shift linkage re-routed outboard of engine / starter / bellhousing, Gear_4th split off the input shaft, TP_Clamp renamed,
misplaced sockets moved onto real flanges (ears added where the flange is covered), bolts seated, holes cut, colliders,
TC yoke and exhaust tip anchors. Coordinates are Blender world, metres. Run once, on a file that has not had this step."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector

import uaz_tools as T
from phase0b import common as C
from uaz_body import Mesh

COLL = '03_Transmission_Drivetrain'
CHROME, BLACK = 'MAT_Body_Chrome', 'MAT_UAZ_Steel_BlackOxide'
ROD_R = .0085
FLOOR_BOLTS = ((.3205, -1.231), (.427, -1.215), (.427, -1.062))  # ShiftLink: through the cab floor into the base plate
LUG = .0025


def obj(n):
    return bpy.data.objects[n]


def shells(o):
    """[(vertex indices, world points)] per connected shell."""
    lab, M = T._shell_ids(o.data), T.world(o)
    out = {}
    for v in o.data.vertices:
        out.setdefault(int(lab[v.index]), ([], []))
        out[int(lab[v.index])][0].append(v.index)
        out[int(lab[v.index])][1].append(M @ v.co)
    return list(out.values())


# ---------------------------------------------------------------- 0C.2 shift linkage
def floor_top(x, y):
    """Top of the cab floor slab above the linkage."""
    shell = obj('Part_Body_MainShell')
    tree, z = T.bvh(shell)[0], .68
    top = None
    while True:
        h = tree.ray_cast(Vector((x, y, z)), Vector((0, 0, 1)), .76 - z)
        if not h[0]:
            break
        top, z = h[0].z, h[0].z + 2e-4
    assert top, 'no floor above the linkage plate'
    return top


def linkage():
    """Same pieces as before; the four rods run in a corridor between the starter (x <= .27) and the ladder (x >= .32),
    stacked under the lever pivots, and turn in only behind the bellhousing."""
    m = Mesh()
    m.box((.279, -1.345, .7035), (.440, -1.045, .7125), BLACK)  # base plate under the three boots
    m.box((.110, -1.135, .665), (.318, -1.085, .700), BLACK)  # arm to the block: 2 mm off its side and its pan rail
    piv = (-1.255, -1.165, -1.075)
    for y in piv:
        m.tube([(.300, y, .690), (.300, y, .705)], .0150, CHROME, seg=10)
        m.box((.279, y - .021, .657), (.321, y + .021, .693), BLACK)
    # drop arms: the first reaches the lower rod pair, the others stop above it
    m.box((.284, piv[0] - .008, .612), (.302, piv[0] + .008, .660), BLACK)
    m.box((.278, piv[1] - .007, .632), (.290, piv[1] + .007, .660), BLACK)
    m.box((.297, piv[2] - .007, .632), (.309, piv[2] + .007, .660), BLACK)
    rods = [[(.283, piv[0], .619), (.283, -.560, .619), (.118, -.500, .700)],
            [(.303, piv[0], .619), (.303, -.500, .619), (.118, -.390, .700)],
            [(.283, piv[1], .640), (.283, -.500, .640), (.160, -.280, .695)],
            [(.303, piv[2], .640), (.303, -.420, .640), (.165, -.190, .682)]]
    for r in rods:
        m.tube(r, ROD_R, CHROME, seg=8)
    # selector stubs on the gearbox (beside the case ribs, x > .107) and on the transfer case (above its ribs)
    m.box((.109, -.509, .675), (.125, -.491, .765), BLACK)
    m.box((.109, -.399, .675), (.125, -.381, .755), BLACK)
    m.box((.145, -.288, .663), (.175, -.272, .735), BLACK)
    m.box((.150, -.198, .645), (.180, -.182, .725), BLACK)
    # lugs on the floor top: the plate is under the 21 mm floor slab, a head seated on it would be inside the floor
    for x, y in FLOOR_BOLTS:
        z = floor_top(x, y)
        m.tube([(x, y, z + .0002), (x, y, z + .0002 + LUG)], .0130, BLACK, seg=12)
    bpy.context.view_layer.update()
    m.write(obj('Part_Drive_ShiftLinkage'))


# ---------------------------------------------------------------- 0C.2 driveshaft clearance
def slim_sleeve():
    """The slip-joint sleeve of the front shaft passes the removable crossmember at 14.7 mm at full bump: 1.2 mm off."""
    o = obj('Part_Drive_FrontDriveshaft')
    n = 0
    lab = T._shell_ids(o.data)
    groups = {}
    for v in o.data.vertices:
        groups.setdefault(int(lab[v.index]), []).append(v)
    for vs in groups.values():
        r = max(math.hypot(v.co.x, v.co.z) for v in vs)
        y0, y1 = min(v.co.y for v in vs), max(v.co.y for v in vs)
        if .033 < r < .037 and y0 > .04 and y1 < .19:
            for v in vs:
                v.co.x *= .965
                v.co.z *= .965
            n += 1
    o.data.update()
    assert n, 'sleeve shells not found'


# ---------------------------------------------------------------- 0C.5 4th gear
def gear_4th():
    """The constant-mesh gear already modelled on the input shaft becomes its own part (no new triangles)."""
    src = obj('Part_Drive_InputShaft')
    pick = [(ix, P) for ix, P in shells(src)
            if max(math.hypot(p.x, p.z - .72) for p in P) > .02 and -.56 < min(p.y for p in P) and max(p.y for p in P) < -.50]
    assert len(pick) == 1, 'constant-mesh gear not found on the input shaft'
    ix, P = pick[0]
    keep = set(ix)
    centre = Vector((0, (min(p.y for p in P) + max(p.y for p in P)) / 2, .72))
    g = bpy.data.objects.new('Part_Drive_Gear_4th', src.data.copy())
    g.data.name = g.name
    bpy.data.collections[COLL].objects.link(g)
    g.matrix_world = T.world(src)
    for o, drop_inside in ((g, False), (src, True)):
        bm = bmesh.new()
        bm.from_mesh(o.data)
        bm.verts.ensure_lookup_table()
        bmesh.ops.delete(bm, geom=[v for v in bm.verts if (v.index in keep) == drop_inside], context='VERTS')
        bm.to_mesh(o.data)
        bm.free()
        o.data.update()
    bpy.context.view_layer.update()
    bm = bmesh.new()  # the toothed shell came inside out from the input shaft
    bm.from_mesh(g.data)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(g.data)
    bm.free()
    T.set_origin(g, centre)


def rename_tp():
    for a, b in (('Socket_Bolt_M8_TP_Clamp', 'Socket_Bolt_M8_TP_Band'), ('Bolt_M8_TP_Clamp', 'Bolt_M8_TP_Band')):
        o = obj(a)
        o.name = b
        if o.type == 'MESH' and o.data.name == a:  # not the fasteners.glb prototype mesh that bolts share
            o.data.name = b


# ---------------------------------------------------------------- flange ears
def ear(part, centre, base, depth, flat=False, radius=.0145):
    """Add a lug to `part`: a convex plate round about `centre`, joined to the two `base` points, between the two
    `depth` values. Its plane is X-Z (depth along Y), or X-Y (depth along Z) with `flat`. A closed shell of its own,
    like the other flange pieces."""
    o = obj(part)
    inv = T.world(o).inverted()
    a0 = math.atan2(centre[1] - (base[0][1] + base[1][1]) / 2, centre[0] - (base[0][0] + base[1][0]) / 2)
    pts = [(centre[0] + radius * math.cos(a0 + d), centre[1] + radius * math.sin(a0 + d))
           for d in [math.radians(k) for k in (-100, -60, -20, 20, 60, 100)]] + list(base)
    c = (sum(p[0] for p in pts) / len(pts), sum(p[1] for p in pts) / len(pts))
    pts.sort(key=lambda p: math.atan2(p[1] - c[1], p[0] - c[0]))
    bm = bmesh.new()
    bm.from_mesh(o.data)
    uv = bm.loops.layers.uv.active
    A, B = ([bm.verts.new(inv @ Vector((u, v, d) if flat else (u, d, v))) for u, v in pts] for d in depth)
    n = len(pts)
    faces = [bm.faces.new((A[i], A[(i + 1) % n], B[(i + 1) % n], B[i])) for i in range(n)]
    for ring in (A, B):
        faces += [bm.faces.new((ring[0], ring[i], ring[i + 1])) for i in range(1, n - 1)]
    bmesh.ops.recalc_face_normals(bm, faces=faces)
    bm.normal_update()
    for f in faces:
        f.material_index, f.smooth = 0, True
        k = max(range(3), key=lambda i: abs(f.normal[i]))
        a, b = [(1, 2), (0, 2), (0, 1)][k]
        for l in f.loops:
            l[uv].uv = (l.vert.co[a], l.vert.co[b])
    for e in {e for f in faces for e in f.edges}:
        e.smooth = e.calc_face_angle(0) <= math.radians(35)
    bm.to_mesh(o.data)
    bm.free()
    o.data.update()


def hanger_strap():
    """The tail pipe hanger strap was a sheet pinched to nothing at both ends: a solid 7 mm strap on the same line,
    so that the bolt has something to go through. Returns (centre of the outer face, its normal)."""
    o = obj('Part_Drive_Tailpipe')
    old = [ix for ix, P in shells(o) if min(p.y for p in P) > 1.58 and max(p.z for p in P) > .57]
    assert len(old) == 1, 'hanger strap not found'
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.verts.ensure_lookup_table()
    drop = [bm.verts[i] for i in old[0]]
    mat = drop[0].link_faces[0].material_index
    bmesh.ops.delete(bm, geom=drop, context='VERTS')
    lo, hi = Vector((-.4625, 1.610, .508)), Vector((-.4420, 1.610, .586))
    up = (hi - lo).normalized()
    out = Vector((-up.z, 0, up.x))
    M = Matrix((out, up.cross(out), up)).transposed().to_4x4()
    M.translation = (lo + hi) / 2
    inv = T.world(o).inverted()
    new = bmesh.ops.create_cube(bm, size=1, matrix=inv @ M @ Matrix.Diagonal((.007, .036, (hi - lo).length, 1)))['verts']
    uv = bm.loops.layers.uv.active
    bm.normal_update()
    for f in {f for v in new for f in v.link_faces}:
        f.material_index, f.smooth = mat, True
        k = max(range(3), key=lambda i: abs(f.normal[i]))
        a, b = [(1, 2), (0, 2), (0, 1)][k]
        for l in f.loops:
            l[uv].uv = (l.vert.co[a], l.vert.co[b])
        for e in f.edges:
            e.smooth = False
    bm.to_mesh(o.data)
    bm.free()
    o.data.update()
    return (lo + hi) / 2 + out * .0035, out


def place(socket, p, axis):
    """Socket (with its bolt) at world `p`, outward `axis`."""
    s = obj(socket)
    s.matrix_basis = (T.world(s.parent) @ s.matrix_parent_inverse).inverted() @ C.frame(p, axis)
    bpy.context.view_layer.update()


def sockets():
    # bellhousing: the bolt circle (r .172) is inside the flange ring (r .178-.205) and under the cone: ears at r .213
    angles = {1: 17.2, 2: 54.4, 3: 125.8, 4: 162.8, 5: 206.3, 6: -40.0}
    for i, a in angles.items():
        ca, sa = math.cos(math.radians(a)), math.sin(math.radians(a))
        at = lambda r, t: (r * ca - t * sa, .72 + r * sa + t * ca)
        ear('Part_Drive_Bellhousing', at(.213, 0), [at(.190, -.017), at(.190, .017)], (-.7778, -.7605))
        x, z = at(.213, 0)
        place(f'Socket_Bolt_M10_Bell_0{i}', (x, -.7605, z), (0, 1, 0))
    # transfer case join: 04 and 06 were inside the housing, they get ears beside the flange plate
    for i, (x, z), zb in ((4, (.134, .696), (.678, .714)), (6, (.148, .600), (.586, .620))):
        ear('Part_Drive_TransferCase_RK', (x, z), [(.102, zb[0]), (.102, zb[1])], (-.3245, -.3035))
        place(f'Socket_Bolt_M10_RKJoin_0{i}', (x, -.3035, z), (0, 1, 0))
    # gearbox mount: the crossmember bolts sat inside the case's bottom rail (|x| < .098): ears on the plate
    for i, (sx, y) in enumerate(((-1, -.484), (1, -.484), (-1, -.416), (1, -.416)), 1):
        # each ear is a foot down to the crossmember, which is 16 mm below the plate outboard of its centre pad
        foot = T.bvh(obj('Part_Frame_Crossmember_3_Removable'))[0].ray_cast(Vector((sx * .119, y, .597)), Vector((0, 0, -1)), .03)
        bottom = foot[0].z + .0002 if foot[0] else .5972
        ear('Part_Drive_GearboxMount', (sx * .119, y), [(sx * .102, y - .017), (sx * .102, y + .017)], (bottom, .6074), flat=True)
        place(f'Socket_Bolt_M10_GBM_CM3_0{i}', (sx * .119, y, .6074), (0, 0, 1))
    # gearbox front retainer: face forward, on the retainer disc (r .062), bolt circle .050
    k = 1
    for z in (.72 + .0354, .72 - .0354):
        for x in (-.0354, .0354):
            s = f'Socket_Bolt_M8_GBRet_0{k}'
            obj(s)['hole_part'] = 'Part_Drive_Gearbox_FrontRetainer'
            place(s, (x, -.592, z), (0, -1, 0))
            k += 1
    for i in range(1, 7):
        obj(f'Socket_Bolt_M8_GBTop_0{i}')['hole_part'] = 'Part_Drive_Gearbox_TopCover'
    for s, p in (('GearLeverBoot', 'Boot_GearLever'), ('TFLever4WD', 'Boot_TransferLever_4WD'),
                 ('TFLeverLow', 'Boot_TransferLever_LowRange')):
        obj('Socket_Bolt_M6_' + s)['hole_part'] = p
    for i, (x, y) in enumerate(FLOOR_BOLTS, 1):
        place(f'Socket_Bolt_M8_ShiftLink_0{i}', (x, y, floor_top(x, y) + .0002 + LUG), (0, 0, 1))
    # muffler: on the two hanger tabs (the front bolt floated 95 mm off, 110 mm ahead of its tab)
    for n, y in (('F', .410), ('R', .590)):
        place(f'Socket_Bolt_M8_MufHang_{n}', (-.447, y, .520), (-1, 0, 0))
    # tailpipe hanger: through the slanted strap
    place('Socket_Bolt_M8_TP_Hanger', *hanger_strap())
    clear_rib()
    downpipe()


def clear_rib():
    """The bellhousing's lowest rib ran through the pressure plate bolt 05: its front end 15 mm down."""
    o = obj('Part_Drive_Bellhousing')
    inv = T.world(o).inverted()
    n = 0
    for ix, P in shells(o):
        if max(abs(p.x) for p in P) < .007 and max(p.z for p in P) < .60:
            for i, p in zip(ix, P):
                if p.y < -.74:
                    o.data.vertices[i].co = inv @ (p - Vector((0, 0, .015)))
                    n += 1
    o.data.update()
    assert n, 'bottom rib not found'


def downpipe():
    """The manifold flange is tilted 14 degrees: nuts square to its lower face, fore and aft of the two pipes."""
    o = obj('Part_Drive_ExhaustDownpipe')
    M = T.world(o)
    faces = [((M.to_3x3() @ p.normal).normalized(), M @ p.center, p.area) for p in o.data.polygons]
    # the lowest of the broad downward faces (the gasket above it has one too)
    _, n, c = max(((n.dot(c), n, c) for n, c, a in faces if n.z < -.8 and .85 < c.z < .90 and a > 2e-4), key=lambda f: f[0])
    for name, y in (('01', -.9975), ('02', -1.0685)):
        x = -.242
        z = c.z - (n.x * (x - c.x) + n.y * (y - c.y)) / n.z
        place('Socket_Bolt_M10_DP_Man_' + name, (x, y, z), n)


# ---------------------------------------------------------------- holes
def bolts():
    socks = sorted((o for o in bpy.data.collections[COLL].all_objects if o.name.startswith('Socket_Bolt_')), key=lambda o: o.name)
    for s in socks:
        T.seat_bolt(s)
    bpy.context.view_layer.update()
    res = {}
    for s in socks:
        res.setdefault(T.cut_hole(s), []).append(s.name[len('Socket_Bolt_'):])
        bpy.context.view_layer.update()
    print('s4 holes:', {k: len(v) for k, v in res.items()}, 'boss', res.get('boss'), 'kept', res.get('kept'))


# ---------------------------------------------------------------- colliders
def support(P):
    """The extreme points of P in 42 directions: a small hull of the real size."""
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=2, radius=1)
    dirs = [v.co.normalized() for v in bm.verts]
    bm.free()
    dirs += [Vector(a) for a in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1))]
    return list({max(P, key=lambda p: p.dot(d)).copy().freeze() for d in dirs})


def cylinder_y(P, cx, cz, n=12):
    """Prism about the world Y line (cx, cz) that holds P."""
    r = max(math.hypot(p.x - cx, p.z - cz) for p in P) / math.cos(math.pi / n) ** .5
    ys = (min(p.y for p in P), max(p.y for p in P))
    return [Vector((cx + r * math.cos(2 * math.pi * i / n), y, cz + r * math.sin(2 * math.pi * i / n))) for y in ys for i in range(n)]


def points(n):
    o = obj(n)
    M = T.world(o)
    return [M @ v.co for v in o.data.vertices]


def colliders():
    for part in ('Bearing_Front', 'Bearing_Rear', 'CounterShaft', 'Gear_1st', 'Gear_2nd', 'Gear_3rd', 'Gear_4th',
                 'Gear_Reverse', 'InputShaft', 'OutputShaft', 'Synchro_1_2', 'Synchro_3_4', 'ThrowoutBearing'):
        P = points('Part_Drive_' + part)
        cx = (min(p.x for p in P) + max(p.x for p in P)) / 2
        cz = (min(p.z for p in P) + max(p.z for p in P)) / 2
        C.collider('Col_Drive_' + part, 'Part_Drive_' + part, cylinder_y(P, cx, cz))
    for part in ('ClutchFork', 'Muffler', 'Bellhousing', 'TransferCase_RK', 'GearboxMount'):  # the last three got ears
        C.collider('Col_Drive_' + part, 'Part_Drive_' + part, support(points('Part_Drive_' + part)))
    # linkage: the outboard run only, so the proxy does not wrap the gearbox
    C.collider('Col_Drive_ShiftLinkage', 'Part_Drive_ShiftLinkage',
               support([p for p in points('Part_Drive_ShiftLinkage') if p.x > .27 and p.y < -.45]))
    for part, length in (('FrontDriveshaft', .566), ('RearDriveshaft', .938)):
        M = T.world(obj('Part_Drive_' + part))  # the shaft runs along its local +Y from the transfer case yoke
        C.collider('Col_Drive_' + part, 'Part_Drive_' + part,
                   [M @ Vector((.055 * math.cos(math.pi * i / 6), t, .055 * math.sin(math.pi * i / 6)))
                    for t in (0, length) for i in range(12)])


# ---------------------------------------------------------------- anchors
def anchors():
    for end in ('Front', 'Rear'):
        T.anchor(f'Anchor_Yoke_TC_{end}', 'Part_Drive_TransferCase_RK', T.world(obj(f'Part_Drive_{end}Driveshaft')).translation)
    P = points('Part_Drive_Tailpipe')
    end = max(p.y for p in P)
    ring = [p for p in P if p.y > end - .004]
    tip = Vector([(min(p[k] for p in ring) + max(p[k] for p in ring)) / 2 for k in range(3)])
    tip.y = end
    T.anchor('Anchor_Exhaust_Tip', 'Part_Drive_Tailpipe', tip)


def run():
    bpy.context.view_layer.update()
    rename_tp()
    linkage()
    slim_sleeve()
    gear_4th()
    sockets()
    bpy.context.view_layer.update()
    bolts()
    colliders()
    anchors()
    bpy.context.view_layer.update()
