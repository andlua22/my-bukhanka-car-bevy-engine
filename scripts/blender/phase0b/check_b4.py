"""Acceptance of b4_steer: steering box and drag link on +X, column, wheel, levers and boots, module 04 bolts."""
import math
import os
import re

import bpy
from mathutils import Matrix, Vector

from b1_dash import GAUGES, Y_DIAL
from mathutils.bvhtree import BVHTree
from uaz_tools import ROOT, bvh, mesh_health, overlaps, tris, world

EYE = Vector((.615, -1.05, 1.62))



def game_poses():
    """Lever poses read from animate_vehicle_mechanisms, as (Bevy x, Bevy z) Euler XYZ; in Blender Rx(x) @ Ry(-z)."""
    with open(os.path.join(ROOT, 'src', 'bukhanka', 'engine_sim.rs')) as f:
        src = f.read()
    arm = lambda k: src[src.index(f'LeverKind::{k} => '):].split('LeverKind::', 2)[1]
    num = r'(-?\d+\.\d+)'
    gear = {('R' if g == '-1' else g): (float(x), float(z)) for g, x, z in
            re.findall(r'(-1|\d) => Quat::from_euler\(EulerRot::XYZ, ' + num + r', 0\.0, ' + num, arm('MainGear'))}
    t4, low = (float(re.search(r'from_rotation_x\(' + num, arm(k)).group(1)) for k in ('Transfer4wd', 'TransferLowRange'))
    return {'Part_Drive_GearLever': {'N': (0, 0), **gear},
            'Part_Drive_TransferLever_4WD': {'2wd': (0, 0), '4wd': (t4, 0)},
            'Part_Drive_TransferLever_LowRange': {'hi': (0, 0), 'low': (low, 0)}}


POSES = game_poses()
# shifts the game can make: one gear up or down, and into neutral from any gear (refused shift, clutch parts)
SHIFTS = {'Part_Drive_GearLever': [('R', 'N'), ('N', '1'), ('1', '2'), ('2', '3'), ('3', '4'), ('2', 'N'), ('3', 'N'), ('4', 'N')],
          'Part_Drive_TransferLever_4WD': [('2wd', '4wd')], 'Part_Drive_TransferLever_LowRange': [('hi', 'low')]}
LOCK = [-.56, -.42, -.28, -.14, 0, .14, .28, .42, .56]
TRAVEL = [-.152, -.1, -.05, 0, .05, .088]
TYRE_BASELINE = 43  # clashing tyre + rim poses of the Phase 0A drag link against its (FL) wheel


def line(ok, t):
    print('PASS' if ok else 'FAIL', 'b4:', t)


def clean(o):
    h = mesh_health(o)
    return not (h['ngon'] or h['loose'] or h['nonman'] or h['zero'] or h['inverted']) and h['uv'], h


def turn(name, key):
    x, z = POSES[name][key]
    return (Matrix.Rotation(x, 4, 'X') @ Matrix.Rotation(-z, 4, 'Y')).to_quaternion()


def posed(name, key):
    return world(bpy.data.objects[name]) @ turn(name, key).to_matrix().to_4x4()


def path(name, steps=12):
    """(label, world matrix) at every pose of a lever and along the slerp of every shift."""
    M = world(bpy.data.objects[name])
    out = [(k, posed(name, k)) for k in POSES[name]]
    for a, b in SHIFTS[name]:
        out += [(f'{a}>{b}', M @ turn(name, a).slerp(turn(name, b), i / steps).to_matrix().to_4x4()) for i in range(1, steps)]
    return out


def union(items):
    """One BVH over (object, world matrix) pairs."""
    V, P = [], []
    for o, M in items:
        n = len(V)
        V += [M @ v.co for v in o.data.vertices]
        P += [[n + i for i in p.vertices] for p in o.data.polygons]
    return BVHTree.FromPolygons(V, P)


def lever_sweeps():
    O = bpy.data.objects
    mods = ('01_Frame_Suspension', '02_Engine_UMZ417', '03_Transmission_Drivetrain', '04_Body_Bukhanka', '05_Wiring_Electrical')
    meshes = [o for c in mods for o in bpy.data.collections[c].all_objects if o.type == 'MESH' and not o.name.startswith('Col_')]
    wheel, house, latch = O['Part_Body_SteeringWheel'], O['Part_Body_EngineDoghouse'], O['Part_Doghouse_Latch_1']
    lid = [o for o in [house, *house.children_recursive] if o.type == 'MESH' and not o.name.startswith('Col_')]
    W = world(wheel)
    # latch 1 turns +-1.15 about its Bevy Z, which is Blender Y
    swing = [(latch, world(latch) @ Matrix.Rotation(-1.15 + 2.3 * i / 40, 4, 'Y')) for i in range(41)]
    for name in POSES:
        lever = O[name]
        own = {lever, *lever.children_recursive, O[name.replace('Part_Drive_', 'Boot_')]}
        skip = own | set(lid) | {wheel, latch} | {O[n] for n in POSES}
        env = [(o, world(o)) for o in meshes if o not in skip]
        env += [(O[n], M) for n in POSES if n != name for _, M in path(n, 6)]
        groups = {
            'wheel at any steer': union([(wheel, W @ Matrix.Rotation(-2.52 + 5.04 * i / 200, 4, 'Z')) for i in range(201)]),
            'engine cover closed to lifted 0.40': union([(o, Matrix.Translation((0, 0, .4 * i / 40)) @ world(o))
                                                         for i in range(41) for o in lid]),
            'latch 1 swinging': union(swing),
            'cab, wiring and the other levers': union(env)}
        poses = path(name)
        hit = {}
        for k, M in poses:
            t, _ = bvh(lever, M)
            for g, tree in groups.items():
                if t.overlap(tree):
                    hit.setdefault(g, []).append(k)
        line(not hit, f'{name} clear of wheel, engine cover, latch and cab in {len(poses)} poses of all shifts: '
             + str({g: sorted(set(v))[:4] for g, v in hit.items()}))
    n = overlaps(O['Boot_GearLever'], latch)[0] + len(bvh(O['Boot_GearLever'])[0].overlap(union(swing)))
    line(not n, f'doghouse latch 1 swings +-1.15 rad clear of Boot_GearLever ({n} pairs)')
    # the knob stays in sight in every gear
    gear = O['Part_Drive_GearLever']
    c = knob(gear)
    others = [bvh(o)[0] for o in meshes if o != gear]
    share = {k: 1 - hidden(others, ball(M @ c)) for k, M in [(k, posed(gear.name, k)) for k in POSES[gear.name]]}
    line(min(share.values()) > .9, 'gear knob seen from the eye in every gear: '
         + ', '.join(f'{k} {v:.0%}' for k, v in share.items()))


def knob(gear):
    pts = [v.co for v in gear.data.vertices if v.co.z > .462]
    return Vector([(min(p[k] for p in pts) + max(p[k] for p in pts)) / 2 for k in range(3)])


def relay():
    O = bpy.data.objects
    r = O['Part_Elec_StarterRelay']
    shroud, _ = bvh(O['Part_Body_RadiatorShroud'])
    M = world(r)
    back = min((M @ v.co).y for v in r.data.vertices)
    on = [M @ v.co for v in r.data.vertices if (M @ v.co).y < back + 1e-5]
    gap = max(shroud.find_nearest(p)[3] for p in on)
    line(len(on) >= 4 and gap < .002, f'starter relay back plate lies on the radiator shroud (gap {gap * 1000:.1f} mm, '
         f'origin {tuple(round(v, 4) for v in M.translation)})')
    s = O['Socket_Bolt_M6_StarterRelay']
    S = world(s)
    axis = S.to_3x3().col[2].normalized()
    seat = bvh(r)[0].find_nearest(S.translation)[3]
    head = S.translation + axis * .006
    blocked = [o.name for o in bpy.data.objects if o.type == 'MESH' and o.name.startswith(('Part_', 'Boot_'))
               and bvh(o)[0].ray_cast(head, axis, .12)[0] is not None]
    line(s.parent == r and seat < .0005 and any(c.name == 'Bolt_M6_StarterRelay' for c in s.children) and not blocked,
         f'relay bolt sits on its tab ({seat * 1000:.1f} mm) with 12 cm free along the axis; in the way: {blocked}')


def hidden(trees, pts):
    """Share of `pts` with something of `trees` between them and the eye."""
    n = 0
    for p in pts:
        d = p - EYE
        n += any(t.ray_cast(EYE, d.normalized(), d.length - .0004)[0] is not None for t in trees)
    return n / len(pts)


def face(name, n=44):
    """Points over the whole dial face, its edge included."""
    cx, cz, _, ri = GAUGES[name]
    g = [ri * (2 * (i + .5) / n - 1) for i in range(n)]
    xz = [(x, z) for x in g for z in g if x * x + z * z <= ri * ri]
    xz += [(ri * math.cos(math.radians(2 * i)), ri * math.sin(math.radians(2 * i))) for i in range(180)]
    return [Vector((cx + x, Y_DIAL + .0002, cz + z)) for x, z in xz]


def ball(c, r=.028, n=200):
    """Points on the half of a knob that faces the eye."""
    d = (c - EYE).normalized()
    u = d.orthogonal().normalized()
    out = []
    for i in range(n):
        s, a = r * .97 * math.sqrt((i + .5) / n), i * 2.399963
        out.append(c + (u * math.cos(a) + d.cross(u) * math.sin(a)) * s - d * math.sqrt(r * r - s * s))
    return out


def view():
    """What the driver sees past the wheel and levers, and the knobs' places."""
    O = bpy.data.objects
    w, gear = O['Part_Body_SteeringWheel'], O['Part_Drive_GearLever']
    W = world(w)
    hub, axis = W.translation, W.to_3x3().col[2].normalized()
    radius = max(math.hypot(v.co.x, v.co.y) for v in w.data.vertices)
    line(radius >= .20 and (hub - Vector((.6, -1.52, 1.278))).length < 1e-4,
         f'wheel outer diameter {2 * radius:.3f} m (>= .40), origin kept at {tuple(round(c, 3) for c in hub)}')
    trees = [bvh(w)[0], bvh(O['Part_Body_SteeringColumn'])[0]]
    trees += [bvh(O[n], posed(n, k))[0] for n, p in POSES.items() for k in p]
    share = {n: hidden(trees, face(n)) for n in GAUGES}
    line(not any(share.values()), 'wheel, column and levers (every pose) hide none of the dial faces from the eye: '
         + ', '.join(f'{n} {v:.1%}' for n, v in share.items()))
    turned = [bvh(w, W @ Matrix.Rotation(math.radians(2.5 * i), 4, 'Z'))[0] for i in range(144)]
    worst = 0
    for n in GAUGES:  # the rim alone: the spokes pass across the dials when the wheel turns, as in any car
        cx, cz, _, ri = GAUGES[n]
        for p in face(n, 10):
            d = (p - EYE).normalized()
            for t in turned[::6]:
                h = t.ray_cast(EYE, d, (p - EYE).length - .0004)[0]
                if h is not None:
                    q = W.inverted() @ h
                    worst += math.hypot(q.x, q.y) > .19
    line(not worst, f'the rim stays off the dials at every wheel angle ({worst} rays hit it)')
    y4 = world(O['Part_Drive_TransferLever_4WD'])
    rear = max((y4 @ v.co).y for v in O['Part_Drive_TransferLever_4WD'].data.vertices if v.co.z > .34)
    line(rear <= -1.05, f'4WD knob rear edge at y {rear:.4f} (<= -1.05, ahead of the oil filter bulge)')
    c = world(gear) @ knob(gear)
    d = c - EYE
    t = (hub + axis * .028 - EYE).dot(axis) / d.dot(axis)
    out = (EYE + d * t - hub - axis * .028).length - .028 * t - radius
    others = [bvh(o)[0] for o in bpy.data.objects
              if o.type == 'MESH' and o != gear and o.name.startswith(('Part_', 'Boot_', 'Bolt_'))]
    seen = 1 - hidden(others, ball(c))
    line(c.z >= 1.20 and seen > .99 and out > .005 and c.x < hub.x,
         f'gear knob at {tuple(round(v, 3) for v in c)}: {seen:.0%} in sight from the eye, '
         f'{out * 1000:.0f} mm outside the wheel outline on its right')


def run():
    view()
    O = bpy.data.objects
    body = bpy.data.collections['04_Body_Bukhanka'].all_objects

    # ---------------- bolts
    bolts = [o for o in body if o.type == 'MESH' and o.name.startswith('Bolt_')]
    bad = [o.name for o in bolts if not clean(o)[0] or tris(o) > 44]
    total = sum(tris(o) for o in bolts)
    line(not bad and total <= 3400, f'{len(bolts)} module 04 bolts closed, at most 44 tris each, {total} <= 3400; bad: {bad[:5]}')
    bare = [s.name for s in body if s.name.startswith('Socket_Bolt_') and not any(c.name.startswith('Bolt_') for c in s.children)]
    miss = [n for n in ('Bolt_M6_Glovebox_L', 'Bolt_M6_Glovebox_R', 'Bolt_M6_CabinLamp') if n not in O]
    line(not bare and not miss, f'every module 04 bolt socket has its bolt; bare {bare}, missing {miss}')
    shell, _ = bvh(O['Part_Body_MainShell'])
    out = []
    for o in bolts:
        if '_Seat_' not in o.name:
            continue
        M = world(o)
        n = M.to_3x3().col[2].normalized()
        tip = M.translation + n * min(v.co.z for v in o.data.vertices)
        seat, _ = bvh(o.parent.parent)
        d = [t.ray_cast(tip - n * .15, n, .4)[3] for t in (shell, seat)]
        if min((x for x in d if x is not None), default=1) > .1505:
            out.append(o.name)
    line(not out, f'no seat bolt shank shows under its mounting: {out}')

    # ---------------- column and wheel
    col = O['Part_Body_SteeringColumn']
    ok, h = clean(col)
    line(ok and h['open'] == 0 and h['tris'] <= 500, f'column closed and clean within 500 tris {h}')
    hit = {n: overlaps(col, O[n])[0] for n in ('Part_Pedal_Brake', 'Part_Pedal_Gas', 'Part_Pedal_Clutch', 'Part_UMZ417_Radiator',
                                               'Part_Body_RadiatorShroud', 'Part_Lever_FuelTankSelector',
                                               'Part_Elec_VoltageRegulator', 'Part_Elec_StarterRelay', 'Part_Body_SteeringWheel')}
    line(not any(hit.values()), f'column clear of pedals, radiator and cab parts: {({k: v for k, v in hit.items() if v})}')
    n, box = overlaps(col, O['Part_Body_Dashboard'])
    line(not n or box[2][0] > 1.15, f'column meets the dash only at its bracket ({n} pairs, z {box and box[2]})')
    line(overlaps(col, O['Part_Susp_SteeringBox'])[0] > 0, 'column lower end joins the steering box')
    s = world(O['Socket_Bolt_M8_SteerCol_Dash']).translation
    dash, _ = bvh(O['Part_Body_Dashboard'])
    d = dash.find_nearest(s)[3]
    line(d <= .016, f'Socket_Bolt_M8_SteerCol_Dash sits on the bracket flange, {d * 1000:.1f} mm from the dash')

    w = O['Part_Body_SteeringWheel']
    ok, h = clean(w)
    line(ok and h['tris'] <= 1404, f'wheel has no n-gons, {h["tris"]} tris')
    for side, sx in (('L', 1), ('R', -1)):
        a = O.get('Anchor_SteeringWheel_Grip_' + side)
        t, _ = bvh(w)
        d = t.find_nearest(world(a).translation)[3] if a else 9
        line(bool(a) and a.parent == w and d < .02 and (world(a).translation.x - world(w).translation.x) * sx > .1,
             f'grip anchor {side} on the rim ({d * 1000:.0f} mm from its surface)')

    # ---------------- steering box and drag link
    box, link = O['Part_Susp_SteeringBox'], O['Part_Susp_DragLink']
    for o in (box, link):
        ok, h = clean(o)
        line(ok and h['open'] == 0 and min((world(o) @ v.co).x for v in o.data.vertices) > 0, f'{o.name} on +X, normals outward {h}')
    far = []
    for o in (box, link):
        t, _ = bvh(o)
        for s in o.children:
            if s.name.startswith('Socket_'):
                d = t.find_nearest(world(s).translation)[3]
                if d > .03 or not any(c.name == s.name[7:] for c in s.children):
                    far.append((s.name, round(d, 3)))
    line(not far, f'box and drag link sockets moved with their parts, bolts attached: {far}')
    hit = {n: overlaps(box, O[n])[0] for n in ('Part_Susp_LeafSpring_FR', 'Part_UMZ417_Radiator', 'Part_Body_RadiatorShroud',
                                               'Part_Pedal_Gas', 'Part_Lever_FuelTankSelector', 'Part_Susp_TieRod',
                                               'Part_Axle_Front')}
    line(not any(hit.values()), f'steering box clear (ladder = its mounting ear): {({k: v for k, v in hit.items() if v})}')
    hit = [n for n in ('Part_Susp_LeafSpring_FR', 'Part_Frame_Ladder') if overlaps(link, O[n])[0]]
    for dz in TRAVEL:
        hit += [f'{n} {dz}' for n in ('Part_Axle_Front', 'Part_Susp_TieRod')
                if overlaps(O[n], link, Ma=Matrix.Translation((0, 0, dz)) @ world(O[n]))[0]]
    line(not hit, f'drag link clear of spring, frame, axle and tie rod over the travel: {hit}')
    count = {box.name: 0, link.name: 0}
    for wn in ('Part_Wheel_Tire_FR', 'Part_Wheel_Rim_FR'):
        M = world(O[wn])
        c = M.translation
        for a in LOCK:
            for dz in TRAVEL:
                P = Matrix.Translation(c + Vector((0, 0, dz))) @ Matrix.Rotation(a, 4, 'Z') @ Matrix.Translation(-c) @ M
                for p in (box, link):
                    count[p.name] += bool(overlaps(O[wn], p, Ma=P)[0])
    line(count[box.name] == 0, f'FR wheel never reaches the box at lock and travel ({count[box.name]} poses)')
    line(count[link.name] < TYRE_BASELINE,
         f'drag link clashes with tyre or rim in {count[link.name]} of 108 poses (0A link: {TYRE_BASELINE}); rest is for 0C')

    # ---------------- levers
    xs = [world(O['Part_Drive_TransferLever_' + k]).translation.x for k in ('4WD', 'LowRange')]
    line(abs(xs[1] - xs[0]) >= .04, f'transfer levers {abs(xs[1] - xs[0]) * 1000:.0f} mm apart in x')
    for n in POSES:
        b = O.get(n.replace('Part_Drive_', 'Boot_'))
        line(bool(b) and b.parent is None and clean(b)[0], f'{n} has its own static boot')
    lever_sweeps()
    relay()
