"""Acceptance checks of step s4 (module 03). Run through accept.py; prints PASS / FAIL lines."""
import math
import re

import bpy
from mathutils import Matrix, Vector

import uaz_tools as T

COLL = '03_Transmission_Drivetrain'
# pinion flange centres when the axle step has not placed its anchors (Blender coordinates)
FLANGE = {'Front': (.110, -.904, .388), 'Rear': (.060, .905, .390)}


# these bolt through two flanges at one joint: the head is inside the mating shaft flange by design (as before 0C)
MATING = {'RKFrontFl': 'Part_Drive_FrontDriveshaft', 'HBRearFl': 'Part_Drive_RearDriveshaft'}


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's4:', msg)


def obj(n):
    return bpy.data.objects.get(n)


def samples(o, step=.008):
    """Vertices plus a grid over every triangle, world space."""
    M, me = T.world(o), o.data
    me.calc_loop_triangles()
    V = [M @ v.co for v in me.vertices]
    out = list(V)
    for t in me.loop_triangles:
        a, b, c = (V[i] for i in t.vertices)
        n = max(1, int(max((a - b).length, (b - c).length, (c - a).length) / step))
        out += [a + (b - a) * (i / n) + (c - a) * (j / n) for i in range(n + 1) for j in range(n + 1 - i)]
    return out


def clearance(end, off):
    """{other part: mm} closer than 15 mm to the shaft tilted to the hub offset `off` (the game's driveshaft_tilt).
    The mating flanges (transfer case and handbrake drum within 90 mm of the yoke) and what moves with the axle are not counted."""
    o = obj(f'Part_Drive_{end}Driveshaft')
    W = T.world(o)
    org = W.translation
    a = obj(f'Anchor_Yoke_{end}Axle')
    rest = T.world(a).translation if a else Vector(FLANGE[end])
    q = (rest - org).normalized().rotation_difference((rest + Vector((0, 0, off)) - org).normalized())
    R = Matrix.Translation(org) @ q.to_matrix().to_4x4() @ Matrix.Translation(-org)
    P = [R @ p for p in samples(o)]
    near = {}
    for other in bpy.data.objects:
        if other.type != 'MESH' or not other.name.startswith('Part_') or re.search(r'Driveshaft|_Axle_|Part_Axle|Wheel', other.name):
            continue
        tree = T.bvh(other)[0]
        joint = .09 if re.search(r'TransferCase|HandbrakeDrum', other.name) else 0
        best = 1.0
        for p in P:
            if (p - org).length >= joint:
                hit = tree.find_nearest(p, .015)
                if hit[0]:
                    best = min(best, hit[3])
        if not joint and T.overlaps(o, other, Ma=R @ W)[0]:
            best = 0.0
        if best < .015:
            near[other.name] = round(best * 1000, 1)
    return near


def run():
    bpy.context.view_layer.update()
    col = bpy.data.collections[COLL]

    link = obj('Part_Drive_ShiftLinkage')
    hits = {}
    for n in ('Part_Frame_Ladder', 'Part_UMZ417_Starter', 'Part_UMZ417_Block', 'Part_UMZ417_OilPan', 'Part_Drive_Bellhousing',
              'Part_Drive_Gearbox_4Spd', 'Part_Drive_TransferCase_RK', 'Part_Drive_GearboxMount', 'Part_Body_MainShell',
              'Part_Drive_FrontDriveshaft', 'Part_Drive_ExhaustDownpipe', 'Part_Drive_ClutchSlaveCylinder'):
        c = T.overlaps(link, obj(n))[0]
        if c:
            hits[n] = c
    say(not hits, f'shift linkage clear of ladder, starter, block and drivetrain; overlaps {hits}')

    for end in ('Front', 'Rear'):
        for off in (-.152, 0, .088):
            near = clearance(end, off)
            say(not near, f'{end} shaft clearance >= 15 mm at hub {off:+.3f}; closer (mm) {near}')

    g, inp = obj('Part_Drive_Gear_4th'), obj('Part_Drive_InputShaft')
    ok = bool(g) and g.data.name.startswith(g.name)
    if ok:
        M = T.world(g)
        P = [M @ v.co for v in g.data.vertices]
        c = M.translation
        case = [T.world(obj('Part_Drive_Gearbox_4Spd')) @ v.co for v in obj('Part_Drive_Gearbox_4Spd').data.vertices]
        inside = all(min(q[k] for q in case) <= min(p[k] for p in P) and max(p[k] for p in P) <= max(q[k] for q in case)
                     for k in range(3))
        ok = inside and abs(c.x) < 1e-4 and abs(c.z - .72) < 1e-4 and abs(c.y - sum(p.y for p in P) / len(P)) < .002 \
            and not any(math.hypot(v.co.x, v.co.z) > .02 and v.co.y > 0 for v in inp.data.vertices)
    say(ok, 'Part_Drive_Gear_4th on the input shaft axis inside the case, split off Part_Drive_InputShaft')

    say(not obj('Socket_Bolt_M8_TP_Clamp') and not obj('Bolt_M8_TP_Clamp') and bool(obj('Socket_Bolt_M8_TP_Band'))
        and obj('Bolt_M8_TP_Band').parent == obj('Socket_Bolt_M8_TP_Band'), 'TP_Clamp renamed to TP_Band with its bolt')
    bolt = obj('Bolt_M8_TP_Band')
    say(bool(bolt) and (bolt.data.users == 1 and bolt.data.name.startswith(bolt.name) or bolt.data.name == 'Bolt_M8_13mm'),
        f'TP_Band bolt keeps the shared prototype mesh name; mesh {bolt and bolt.data.name}')

    axes = [(T.world(obj(f'Socket_Bolt_M8_GBRet_0{i}')).to_3x3() @ Vector((0, 0, 1))).normalized() for i in range(1, 5)]
    say(all(a.y < -.9999 for a in axes), 'GBRet_01..04 face Blender -Y')

    socks = [o for o in col.all_objects if o.name.startswith('Socket_Bolt_')]
    bad = {s.name[12:]: T.hole_test(s)[1].get('why') for s in socks if not T.hole_test(s)[0]}
    say(not bad, f'holes {len(socks) - len(bad)}/{len(socks)}; missing {bad}')
    gaps = {s.name[12:]: round(g_ * 1000, 2) for s in socks for g_ in [T.head_gap(s)] if g_ is None or abs(g_) > .001}
    say(not gaps, f'head-seat gap <= 1 mm; off {gaps}')

    # no bolt head stuck in another part, the body and lever boots included (the hole part itself aside)
    others = [o for o in bpy.data.objects if o.type == 'MESH' and re.match(r'(Part|Boot)_', o.name)]
    stuck = []
    for s in socks:
        b = next((c for c in s.children if c.type == 'MESH'), None)
        if not b:
            continue
        F = T.world(s).inverted()
        W = F @ T.world(b)
        head = [Vector((v.co.x, v.co.y, v.co.z)) for v in b.data.vertices if (W @ v.co).z > .001]
        for o in others:
            if o.name in (s.parent.name, s.get('hole_part')) or not head or MATING.get(s.name.split('_')[3]) == o.name:
                continue
            tree = T.bvh(o)[0]
            B = T.world(b)
            faces = [p.vertices[:] for p in b.data.polygons if all((W @ b.data.vertices[i].co).z > .001 for i in p.vertices)]
            from mathutils.bvhtree import BVHTree
            if faces and tree.overlap(BVHTree.FromPolygons([B @ v.co for v in b.data.vertices], faces)):
                stuck.append((s.name[12:], o.name))
    say(not stuck, f'bolt heads clear of other parts; stuck {stuck}')

    parts = [o for o in col.all_objects if o.type == 'MESH' and o.name.startswith('Part_')]
    missing, bent = [], []
    for p in parts:
        c = obj('Col_' + p.name[5:])
        if not c or c.parent != p:
            missing.append(p.name)
            continue
        m = c.matrix_parent_inverse @ c.matrix_basis
        loose = T.mesh_health(c)
        if any(abs(m[i][j] - (i == j)) > 1e-6 for i in range(4) for j in range(4)) or loose['loose'] or loose['open'] \
                or not c.data.name.startswith(c.name):
            bent.append(c.name)
    say(not missing, f'every Part_ has a Col_ ({len(parts)}); missing {missing}')
    say(not bent, f'Col_ closed, identity local transform, no loose vertices; bad {bent}')

    for n, length in (('FrontDriveshaft', .566), ('RearDriveshaft', .938)):
        V = [v.co for v in obj('Col_Drive_' + n).data.vertices]
        r = max(math.hypot(v.x, v.z) for v in V)
        ln = max(v.y for v in V) - min(v.y for v in V)
        say(abs(r - .055) < .001 and abs(ln - length) < .001, f'Col_Drive_{n} r {r:.4f} length {ln:.4f} (0.055 x {length})')

    for end in ('Front', 'Rear'):
        a, s = obj(f'Anchor_Yoke_TC_{end}'), obj(f'Part_Drive_{end}Driveshaft')
        say(bool(a) and a.parent.name == 'Part_Drive_TransferCase_RK' and (T.world(a).translation - T.world(s).translation).length < .005,
            f'Anchor_Yoke_TC_{end} under the transfer case at the shaft origin')
    a = obj('Anchor_Exhaust_Tip')
    tail = obj('Part_Drive_Tailpipe')
    end = max((T.world(tail) @ v.co).y for v in tail.data.vertices)
    say(bool(a) and a.parent == tail and abs(T.world(a).translation.y - end) < .002, 'Anchor_Exhaust_Tip at the tail pipe end')

    n, budget, _ = T.tri_report()['03']
    say(n <= budget, f'module 03 triangles {n} / {budget}')
    ng = {o.name: h for o in col.all_objects if o.type == 'MESH' and o.name in
          ('Part_Drive_ShiftLinkage', 'Part_Drive_Gear_4th') for h in [T.mesh_health(o)] if h['ngon'] or h['nonman'] or h['open'] or h['inverted']}
    say(not ng, f'new meshes closed, no n-gons; bad {ng}')
