"""Acceptance checks of b3_body: shell additions, partition and lining clearances, table, rear lamp, doghouse, seats."""
import os
import shutil
import tempfile

import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from mathutils.geometry import closest_point_on_tri

from b3_body import HINGE, HOLE_R, PART_Y1, RING_R, TABLE_W, TUNNEL_BOX, circle, hole_centre, cover_faces, relieve
from uaz_body import S, s_of_x, s_of_y
from uaz_tools import ROOT, world, mesh_health, overlaps, bvh, tris

BASE = os.path.join(ROOT, 'assets', 'models', 'uaz452_master_pre0B.blend')   # the finished Phase 0A file
BASE_POLYS = 'b3_base_polys'


def line(ok, t):
    print('PASS' if ok else 'FAIL', 'b3:', t)


def base_shell():
    path = BASE
    if bpy.data.filepath and os.path.samefile(bpy.data.filepath, BASE):
        # Blender cannot append from the file that is open, so read a copy of it.
        path = shutil.copy(BASE, os.path.join(tempfile.mkdtemp(), 'base.blend'))
    with bpy.data.libraries.load(path) as (src, dst):
        dst.meshes = ['Part_Body_MainShell']
    return dst.meshes[0]


def faces(me, M, keep):
    v = [M @ p.co for p in me.vertices]
    f = [p.vertices[:] for p in me.polygons if keep(p, v)]
    return BVHTree.FromPolygons(v, f) if f else None


def hits(o, tree, M=None):
    return len(bvh(o, M or world(o))[0].overlap(tree))


def about(o, axis, angle):
    """World matrix of `o` turned about its own origin."""
    M = world(o)
    p = M.translation
    return Matrix.Translation(p) @ Matrix.Rotation(angle, 4, axis) @ Matrix.Translation(-p) @ M


def table_fold(tb, leg):
    """The game's own transforms: table -1.57 p about +X at its origin, leg a further -1.57 p about its own X."""
    O = bpy.data.objects
    T = world(tb)
    rel = T.inverted() @ world(leg)
    mine = {tb, leg, *tb.children_recursive}
    near = [o for o in O if o.type == 'MESH' and o not in mine and o.name.startswith(('Part_', 'Boot_', 'Bolt_', 'Leg_'))]
    trees = [(o.name, bvh(o)[0]) for o in near]
    bad, ys, low = [], [], []
    for i in range(41):                     # 11 game steps (every 4th) and three in between each
        p = i / 40
        Mt = T @ Matrix.Rotation(-1.57 * p, 4, 'X')
        Ml = Mt @ rel @ Matrix.Rotation(-1.57 * p, 4, 'X')
        for o, M in ((tb, Mt), (leg, Ml)):
            t = bvh(o, M)[0]
            bad += [(round(p, 3), o.name, n, k) for n, u in trees if (k := len(t.overlap(u)))]
            v = [M @ q.co for q in o.data.vertices]
            ys.append(min(q.y for q in v))
            if i == 40:
                low.append((min(q.z for q in v), max(q.z for q in v), max(q.y for q in v)))
    line(not bad, f'table (-1.57 p about X) and leg (another -1.57 p) touch none of {len(near)} meshes in 41 poses '
                  f'(partition, tunnel, battery, benches, floor, stanchion): {bad[:5]} ({len(bad)})')
    (tz0, tz1, ty), (lz0, lz1, ly) = low
    line(tz0 > .945 and tz1 < HINGE.z + .02 and lz1 < 1.312 and min(ys) > PART_Y1 + .003,
         f'folded it hangs down behind the partition: table z {tz0:.3f}..{tz1:.3f}, leg z {lz0:.3f}..{lz1:.3f}, never '
         f'forward of y {min(ys):.3f} (partition rear {PART_Y1})')
    foot = min((world(leg) @ v.co).z for v in leg.data.vertices)
    tree = bvh(O['Part_Body_MainShell'])[0]
    y = world(leg).translation.y
    fork = [tree.ray_cast(Vector((0, y, foot + .005)), Vector((s, 0, 0)), .02)[3] for s in (1, -1)]
    under = foot - tree.ray_cast(Vector((0, y + .015, foot)), Vector((0, 0, -1)), .4)[0].z
    line(all(d and .0096 < d < .012 for d in fork),
         f'deployed, the foot (z {foot:.3f}) sits in the fork of the stanchion, {under * 1000:.0f} mm over its base plate')


def table_bolts(tb):
    """The shank of each pivot bolt that passes the bracket ends inside the table's ear."""
    t = bvh(tb)[0]

    def enclosed(p):
        hits, d, o = 0, Vector((0, 0, 1)), p.copy()
        while (h := t.ray_cast(o, d, 1)[0]) is not None:
            hits, o = hits + 1, h + d * 1e-6
        return hits % 2 == 1
    for s in 'LR':
        b = bpy.data.objects['Bolt_M6_FoldTable_' + s]
        pts = [world(b) @ v.co for v in b.data.vertices]
        inner = [p for p in pts if abs(p.x) < TABLE_W - .0005]
        room = min([min(t.ray_cast(p, Vector((0, 0, k)), .1)[3] for k in (1, -1)) for p in inner if enclosed(p)], default=0)
        line(bool(inner) and all(enclosed(p) for p in inner) and room >= .006,
             f'table bolt {s}: {len(inner)} shank tip verts inside the ear, {room * 1000:.1f} mm of material above and below')


def lid_lift(dog):
    """The doghouse lifts straight up past the shroud and the levers at rest."""
    O = bpy.data.objects
    others = [O[n] for n in ('Part_Body_RadiatorShroud', 'Part_Drive_GearLever', 'Part_Drive_TransferLever_4WD',
                             'Part_Drive_TransferLever_LowRange', 'Part_Body_Dashboard') if n in O]
    bad = {}
    for o in others:
        k = sum(len(bvh(dog, Matrix.Translation((0, 0, .01 * i)) @ world(dog))[0].overlap(bvh(o)[0])) for i in range(41))
        if k:
            bad[o.name] = k
    knob = max((world(O['Part_Drive_TransferLever_4WD']) @ v.co).y for v in O['Part_Drive_TransferLever_4WD'].data.vertices)
    line(not bad and knob <= -1.05, f'doghouse lifts 0.40 in 41 steps past shroud, levers and dash: {bad}; '
                                    f'4WD knob ends at y {knob:.3f}')


def glovebox_recess():
    O = bpy.data.objects
    sh, lid = O['Part_Body_RadiatorShroud'], O['Part_Body_GloveboxLid']
    u = bvh(sh)[0]
    M = world(lid)
    bad = sum(bool(bvh(lid, M @ Matrix.Rotation(-1.42 * i / 28, 4, 'X'))[0].overlap(u)) for i in range(29))
    h = mesh_health(sh)
    fan = overlaps(sh, O['Part_UMZ417_CoolingFan'])[0] + overlaps(sh, O['Part_UMZ417_Radiator'])[0]
    top = max(u.ray_cast(Vector((-.40 + .015 * i, -1.73 + .0135 * j, 1.30)), Vector((0, 0, -1)), .3)[0].z
              for i in range(10) for j in range(10))
    line(not bad and not fan and top <= 1.138 and not (h['ngon'] or h['loose'] or h['nonman'] or h['open']),
         f'shroud recess: open lid clear ({bad} of 29 poses hit), top z {top:.4f} <= 1.138 over x -.40..-.265, clear of '
         f'fan and radiator ({fan}), closed and clean, {h["tris"]} tris')


def steering_hole(sh, matched):
    O = bpy.data.objects
    c = hole_centre()
    t = bvh(sh)[0]
    through = [p for r in (0, .015, .027) for p in circle(c, r, 12) if t.ray_cast(Vector((p.x, p.y, .76)), Vector((0, 0, -1)), .06)[0] is not None]
    ring = [t.ray_cast(Vector((p.x, p.y, .80)), Vector((0, 0, -1)), .1)[0] for p in circle(c, .040, 16)]
    line(not through and all(p is not None and .744 < p.z < .747 for p in ring),
         f'round hole through the floor at ({c.x:.3f}, {c.y:.3f}) with a grommet ring: {len(through)} rays stopped')
    mat = O['Part_Body_FloorMat_R']
    h = mesh_health(mat)
    u = bvh(mat)[0]
    in_mat = [p for r in (0, .025, .040) for p in circle(c, r, 16) if u.ray_cast(Vector((p.x, p.y, .80)), Vector((0, 0, -1)), .1)[0] is not None]
    line(not in_mat and not (h['ngon'] or h['loose'] or h['nonman'] or h['open']),
         f'right floor mat notched around the grommet ({len(in_mat)} rays hit it inside the ring), closed, {h["tris"]} tris')
    sock, bolt = world(O['Socket_Bolt_M6_Doghouse_06']).translation, O['Bolt_M6_Doghouse_06']
    lug = bvh(O['Part_Body_RadiatorShroud'])[0].ray_cast(sock + Vector((0, 0, .02)), Vector((0, 0, -1)), .03)[0]
    gap = (Vector((sock.x, sock.y)) - c).length
    line(lug is not None and abs(lug.z - sock.z) < .002 and gap > RING_R + .02 and bolt.parent.name == 'Socket_Bolt_M6_Doghouse_06',
         f'shroud +X screw moved with its lug off the hole: socket y {sock.y:.3f}, {gap * 1000:.0f} mm from the axis')
    low = lambda p, v: min(v[i].z for i in p.vertices) > .729 and max(v[i].z for i in p.vertices) < .76
    top = faces(sh.data, world(sh), low)
    # the thin seal is meant to close round the boot; the sleeve and the raised ring are not to be touched
    ring_only = faces(sh.data, world(sh), lambda p, v: low(p, v)
                      and all((Vector((v[i].x, v[i].y)) - c).length > HOLE_R - .0015 for i in p.vertices))
    hit = {n: k for n in ('Part_Body_SteeringColumn', 'Part_Susp_SteeringBox', 'Part_Pedal_Gas', 'Part_Pedal_Brake')
           if (k := len(bvh(O[n])[0].overlap(ring_only if n == 'Part_Body_SteeringColumn' else top)))}
    k = sum(overlaps(O[n], mat)[0] for n in ('Part_Body_SteeringColumn', 'Part_Susp_SteeringBox'))
    k += overlaps(O['Part_Body_RadiatorShroud'], sh)[0] and len(bvh(O['Part_Body_RadiatorShroud'])[0].overlap(
        faces(sh.data, world(sh), lambda p, v: p.index not in matched and min(v[i].z for i in p.vertices) > .729)))
    line(not hit and not k, f'column and box input pass the floor, ring and mat cleanly (the seal closes round the boot): {hit}, mat and shroud {k}')


def tunnel_cover(sh, gone, kept):
    """One cover: from the partition back, its top line only falls, it stays under stanchion and folded table, and it
    holds the transfer case, gearbox and floor hole."""
    t = bvh(sh)[0]

    def top(x, y):
        h = t.ray_cast(Vector((x, y, .9445)), Vector((0, 0, -1)), .3)[0]
        return h.z if h else 0
    line(gone and not kept, f'the two 0A tunnel covers are gone ({gone} faces, {kept} left)')
    ys = [PART_Y1 + .006 + .005 * i for i in range(int((-.05 - PART_Y1 - .006) / .005) + 1)]
    z = [top(.06, y) for y in ys]
    step = max(a - b for a, b in zip(z, z[1:]))
    line(min(z) > .80 and max(z) < .9425 and step < .012 and all(b <= a + 1e-5 for a, b in zip(z, z[1:])),
         f'one tunnel cover from the partition to y -.04: top {z[0]:.3f} -> {z[-1]:.3f}, never rises, largest fall in '
         f'5 mm {step * 1000:.1f} mm')
    bad = {}
    for o in bpy.data.objects:
        if o.type != 'MESH' or not o.name.startswith(('Part_Drive_', 'Bolt_M8_GB', 'Bolt_M10_RK')):
            continue
        for v in o.data.vertices:
            p = world(o) @ v.co
            if abs(p.x) < TUNNEL_BOX[1].x and PART_Y1 < p.y < -.05 and p.z > .736 and p.z > top(p.x, p.y) - .009:
                bad[o.name] = round(p.z, 3)
    line(not bad, f'gearbox and transfer case stay 3 mm or more inside the cover: {bad}')


def ammeter(sh):
    """MainShell hides nothing of the ammeter face from the driver's eye."""
    c = world(bpy.data.objects['Part_Needle_Amp']).translation
    eye, r, n = Vector((.615, -1.05, 1.62)), .0305, 60
    t = bvh(sh)[0]
    pts = [Vector((c.x + r * i / n, -1.7528, c.z + r * j / n)) for i in range(-n, n + 1) for j in range(-n, n + 1)
           if i * i + j * j <= n * n]
    k = sum(t.ray_cast(eye, (p - eye).normalized(), (p - eye).length - .0004)[0] is not None for p in pts)
    line(k == 0, f'MainShell hides none of the ammeter face from the eye ({k} of {len(pts)} rays)')


def run():
    O = bpy.data.objects
    sh = O['Part_Body_MainShell']
    me = sh.data

    h = mesh_health(sh)
    ok = not (h['ngon'] or h['loose'] or h['nonman'] or h['open'] or h['zero'] or h['inverted']) and h['uv']
    line(ok and h['tris'] <= 23500, f'MainShell healthy and within 23500 tris {h}')

    old = base_shell()
    gone = cover_faces(old)                 # the two 0A tunnel covers, replaced by one
    moved = set(relieve(old))               # the flange face that clipped the ammeter
    np_ = len(old.polygons)
    name = lambda m, p: m.materials[p.material_index].name.split('.')[0]    # the loaded copy gets .001 names
    key = lambda m, p: tuple(sorted(tuple(round(c, 6) for c in m.vertices[i].co) for i in p.vertices))
    cn, on = me.corner_normals, old.corner_normals
    normals = lambda m, c, p: {tuple(round(x, 6) for x in m.vertices[m.loops[i].vertex_index].co): Vector(c[i].vector)
                               for i in p.loop_indices}
    now = {key(me, p): p for p in me.polygons}
    hc = hole_centre()
    matched, holed, lost, dn = set(), 0, 0, 0.0
    kept = 0
    for a in old.polygons:
        if a.index in gone:
            kept += key(old, a) in now
            continue
        b = now.get(key(old, a))
        if b is None:
            flat = all(min(abs(old.vertices[i].co.z - z) for z in (.736, .715)) < .002 for i in a.vertices)
            v = [old.vertices[i].co for i in a.vertices]
            p = Vector((hc.x, hc.y, v[0].z))
            close = flat and any((closest_point_on_tri(p, v[0], v[i], v[i + 1]) - p).length < HOLE_R + .004
                                 for i in range(1, len(v) - 1))
            holed += bool(close)
            lost += not close
            continue
        matched.add(b.index)
        lost += name(old, a) != name(me, b)
        if not moved & set(a.vertices):
            x, y = normals(old, on, a), normals(me, cn, b)
            dn = max([dn] + [(x[k] - y[k]).length for k in x])
    line(not lost and holed <= 40 and dn < 1e-5,
         f'the 0A shell is untouched but for hole, tunnel covers and flange: {np_} faces, {holed} re-cut at the hole, '
         f'{lost} others changed, corner normals differ by {dn:.1e}')
    tunnel_cover(sh, len(gone), kept)
    ammeter(sh)
    added = lambda pred: faces(me, world(sh), lambda p, v: p.index not in matched and pred(p, v))

    # floor gaps: rays from above on the region inside the body, before and after
    def misses(tree):
        step = rear = 0
        for sg in (1, -1):
            for i in range(31):
                y = -1.787 + .0048 * i
                edge = S(s_of_y(y, .53), .53).x - .0025
                x = .80
                while x < edge:
                    step += tree.ray_cast(Vector((sg * x, y, 1.0)), Vector((0, 0, -1)), .7)[0] is None
                    x += .003
        for i in range(-150, 151):
            x = i * .005 + .0003
            end = S(s_of_x(x, .73, True), .73).y - .022       # inner face of the skin
            y = 1.940
            while y < end:
                rear += tree.ray_cast(Vector((x, y, 1.0)), Vector((0, 0, -1)), .4)[0] is None
                y += .003
        return step, rear
    b = misses(faces(old, Matrix(), lambda p, v: True))
    a = misses(faces(me, world(sh), lambda p, v: True))
    line(a == (0, 0), f'no floor gaps, rays through (cab steps x .80..skin y -1.79..-1.64, rear sill |x| <= .75, y 1.94..skin): before {b}, after {a}')

    # wheel tubs close against the plywood: nothing to see through around their footprint
    t = faces(me, world(sh), lambda p, v: True)
    n = 0
    for sg in (1, -1):
        ring = [(.455, .744 + .02 * i) for i in range(41)] + [(.455 + .02 * i, y) for i in range(3, 23) for y in (.693, 1.607)]
        n += sum(t.ray_cast(Vector((sg * x, y, .85)), Vector((0, 0, -1)), .15)[0] is None for x, y in ring)
    line(n == 0, f'plywood closes against the rear wheel tubs ({n} open rays)')

    # ---- clearances of everything added above the floor (plywood and the low rear threshold aside)
    high = added(lambda p, v: max(v[i].z for i in p.vertices) > .7385)
    every = added(lambda p, v: True)
    bad = {}
    for o in O:
        if o.type != 'MESH' or not o.name.startswith(('Part_', 'Leg_', 'Boot_', 'Bolt_')) or o == sh:
            continue
        if o.name.startswith(('Part_Body_Seat', 'Part_Lever', 'Part_Drive_GearLever', 'Part_Drive_TransferLever', 'Boot_',
                              'Part_Elec_Battery', 'Part_Body_EngineDoghouse', 'Part_Body_Radiator', 'Part_Doghouse')):
            k = hits(o, high)
            if k:
                bad[o.name] = k
    line(not bad, f'partition, lining and trim clear of seats, benches, levers, handbrake, battery, doghouse: {bad}')
    bad = {}
    for name, angles in (('Part_Lever_Handbrake', (-.42,)), ('Part_Drive_GearLever', (-.32, .32)),
                         ('Part_Drive_TransferLever_4WD', (-.32, .32)), ('Part_Drive_TransferLever_LowRange', (-.32, .32))):
        for g in angles:
            k = hits(O[name], high, about(O[name], 'X', g))
            if k:
                bad[name, g] = k
    line(not bad, f'and of the handbrake and levers in their thrown positions: {bad}')
    k = sum(hits(O['Part_Body_EngineDoghouse'], high, Matrix.Translation((0, 0, .02 * i)) @ world(O['Part_Body_EngineDoghouse']))
            for i in range(21))
    line(k == 0, f'doghouse lifts 0.40 past them ({k} pairs)')
    for name, a in (('Door_FL', 1.22), ('Door_FR', -1.22), ('CargoDoor_R', 1.40), ('RearDoor_L', 1.85), ('RearDoor_R', -1.85)):
        o = O['Part_Body_' + name]
        worst, closed_ = 0, hits(o, every)
        for sign in (1, -1):
            c = sum(hits(o, every, about(o, 'Z', sign * abs(a) * f / 20)) for f in range(21))
            worst = c if sign == 1 else min(worst, c)
        kids = sum(hits(c, every) for c in o.children_recursive if c.type == 'MESH' and not c.name.startswith('Col_'))
        line(closed_ == 0 and worst == 0 and kids == 0, f'{name} clear of the new geometry closed ({closed_}), swinging ({worst}), parts on it ({kids})')
    n = sum(1 for p in me.polygons if p.index not in matched and p.center.x < -.86 and -.343 < p.center.y < .588 and .74 < p.center.z < 1.83)
    line(n == 0, f'cargo doorway left open ({n} new faces in it)')

    # ---- folding table
    tb, leg = O['Part_Body_FoldingTable'], O.get('Leg_FoldingTable')
    p = world(tb).translation
    ok = leg is not None and leg.parent == tb and O.get('Col_Body_FoldingTable') is not None
    ok = ok and all(O.get(f'Socket_Bolt_M6_FoldTable_{s}') and O.get(f'Bolt_M6_FoldTable_{s}') for s in 'LR')
    line(ok, f'table has leg child, collider, two sockets and bolts; origin {tuple(round(c, 3) for c in p)}, '
             f'leg pivot {tuple(round(c, 3) for c in world(leg).translation)}')
    n = tris(tb) + tris(leg)
    ht, hl = mesh_health(tb), mesh_health(leg)
    ok = n <= 300 and not any(x[k] for x in (ht, hl) for k in ('ngon', 'loose', 'nonman', 'open', 'zero', 'inverted'))
    line(ok and ht['uv'] and hl['uv'], f'table + leg {n} tris <= 300, closed and clean')
    table_fold(tb, leg)
    table_bolts(tb)

    # ---- rear lamp
    lp = O['Part_Elec_CabinLamp_Rear']
    ok = all(O.get(n) for n in ('Socket_Bolt_M6_CabinLampRear', 'Bolt_M6_CabinLampRear', 'Col_Elec_CabinLamp_Rear'))
    top = max((world(lp) @ v.co).z for v in lp.data.vertices)
    roof = faces(me, world(sh), lambda p, v: True).ray_cast(Vector((0, world(lp).translation.y, 1.70)), Vector((0, 0, 1)), .6)[0].z
    line(ok and tris(lp) <= 150 and -.002 < top - roof < .012 and lp.data.name.startswith(lp.name),
         f'rear cabin lamp with socket, bolt, collider; {tris(lp)} tris, y {world(lp).translation.y:.2f}, rim {top - roof:+.4f} into the headliner')

    # ---- doghouse
    dog = O['Part_Body_EngineDoghouse']
    parts = [o for o in O if o.type == 'MESH' and o.name.startswith(('Part_UMZ417_', 'Part_Drive_'))]
    for dz, name in ((0, 'closed'), (.40, 'lifted 0.40')):
        bad = {o.name: k for o in parts if (k := overlaps(dog, o, Ma=Matrix.Translation((0, 0, dz)) @ world(dog))[0])}
        line(not bad, f'doghouse vs {len(parts)} UMZ417 and Drive parts {name}: {bad}')
    t = bvh(dog)[0]

    def skin(y, z):
        h = t.ray_cast(Vector((.6, y, z)), Vector((-1, 0, 0)), 1)[0]
        return 0 if h is None else h.x
    a = min(skin(-1.449 + .0207 * i, .822 + .0118 * j) for i in range(11) for j in range(10))
    b = min(skin(-1.0399 + .01798 * i, .7375 + .01461 * j) for i in range(11) for j in range(10))
    line(a >= .3058 and b >= .3498, f'bulges: outer skin at the alternator x {a:.4f} (>= .306), at the oil filter {b:.4f} '
         f'(>= .350 over the whole of y -1.04..-.86, z .737..869)')
    base_x = max(skin(y, z) for y in (-1.20, -1.12, -.80) for z in (.76, .80))
    line(base_x < .3045, f'+X wall base line kept: x {base_x:.4f}')
    want = [f'Part_Doghouse_Latch_{i}' for i in range(1, 5)] + [f'Socket_Bolt_M6_Doghouse_0{i}' for i in range(1, 7)] \
        + [f'Socket_Bolt_M6_DoghouseLatch_{i}' for i in range(1, 5)]
    miss = [n for n in want if n not in O]
    r = mesh_health(dog)
    line(not miss and r['tris'] <= 1700 and not (r['ngon'] or r['loose'] or r['nonman'] or r['open'] or r['inverted']),
         f'4 latches and all sockets kept (missing {miss}); doghouse clean, {r["tris"]} tris <= 1700')

    lid_lift(dog)
    glovebox_recess()
    steering_hole(sh, matched)

    # ---- seats and benches: unchanged from 0A, verified
    for n, z in (('Seat_Driver', .862), ('Seat_Passenger', .862), ('Seat_RearBench_L', .736), ('Seat_RearBench_R', .736)):
        o = O['Part_Body_' + n]
        low = min((world(o) @ v.co).z for v in o.data.vertices)
        r = mesh_health(o)
        line(abs(low - z) < .003 and not r['ngon'] and r['uv'],
             f'{n} rests at z {low:.3f} ({"front wheel tub" if z > .8 else "floor"} {z}), {r["ngon"]} n-gons, UVMap')
    mats = [m for m in old.materials if m]
    bpy.data.meshes.remove(old)
    for m in mats:
        if not m.users:
            bpy.data.materials.remove(m)
