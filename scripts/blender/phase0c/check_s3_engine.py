"""Acceptance checks for step s3 (module 02)."""
import math

import bpy
from mathutils import Matrix, Vector

import uaz_tools as T

COLL = '02_Engine_UMZ417'
P = 'Part_UMZ417_'


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's3', msg)


def inside(o, p):
    """Is the world point inside a closed shell of `o` (parity per shell along +Z)?"""
    bm_hits = {}
    M = T.world(o)
    V = [M @ v.co for v in o.data.vertices]
    lab = T._shell_ids(o.data)
    for poly in o.data.polygons:
        vs = poly.vertices
        for i in range(1, len(vs) - 1):
            a, b, c = V[vs[0]], V[vs[i]], V[vs[i + 1]]
            x, y = p.x + 1.3e-6, p.y + .7e-6
            den = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)
            if abs(den) < 1e-13:
                continue
            u = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) / den
            v = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) / den
            if u < 0 or v < 0 or u + v > 1:
                continue
            if a.z + u * (b.z - a.z) + v * (c.z - a.z) > p.z:
                s = int(lab[vs[0]])
                bm_hits[s] = bm_hits.get(s, 0) + 1
    return any(n % 2 for n in bm_hits.values())


def run():
    bpy.context.view_layer.update()
    objs = list(bpy.data.collections[COLL].all_objects)
    parts = [o for o in objs if o.type == 'MESH' and o.name.startswith('Part_')]
    socks = [o for o in objs if o.name.startswith('Socket_Bolt_')]
    holed = [s for s in socks if T.needs_hole(s)]
    bad = [s.name for s in holed if not T.hole_test(s)[0]]
    say(not bad and len(holed) == 106, f'holes {len(holed) - len(bad)}/{len(holed)} (expected 106) {bad[:8]}')
    gaps = {s.name[12:]: round(g * 1000, 2) for s in holed for g in [T.head_gap(s)] if g is not None}
    off = {k: v for k, v in gaps.items() if abs(v) > 1}
    say(not off, f'head-seat gap <= 1 mm for {len(gaps)} bolts, worst {max(map(abs, gaps.values()))} mm {off}')

    # nothing of any engine part stands where a bolt head is.  Left out: the rod cap and rocker bolts (they live
    # inside the block, pan and valve cover) and the block's six bellhousing bolts, which share their axis with the
    # bellhousing's own Socket_Bolt_M10_Bell_* (module 03) and lie under its flange.
    clash, graze = [], []
    for s in [s for s in holed if not any(k in s.name for k in ('ConRod', 'Rocker', '_Bellhousing_'))]:
        head = T._bolt_head(s)
        if head is None:
            continue
        z0 = head[0]
        top = max((b.matrix_basis @ v.co).z for b in s.children if b.type == 'MESH' for v in b.data.vertices)
        r = head[1] * .93
        pts = [(0, 0)] + T._circle(r, 8) + T._circle(r * .55, 6)
        S = T.world(s).translation
        for o in parts:
            M = T.world(o)
            c = [M @ Vector(q) for q in o.bound_box]
            if any(min(q[i] for q in c) > S[i] + .03 or max(q[i] for q in c) < S[i] - .03 for i in range(3)):
                continue
            geo = T._Geo(o, s, 2 * r)
            n = sum(any(b > z0 + .0015 and a < top - .0005 and b - a > 1e-5 for a, b in geo.solid(x, y)) for x, y in pts)
            if n:
                (clash if n > 2 else graze).append((s.name[12:], o.name[len(P):], f'{n}/{len(pts)}'))
    say(not clash, f'bolt heads free of engine material (over 2 of 15 sample points): {clash}; grazed at an edge: {graze}')

    pan = [s for s in socks if '_OilPan_' in s.name]
    block = bpy.data.objects[P + 'Block']
    dry = []
    for s in pan:
        axis = (T.world(s).to_3x3() @ Vector((0, 0, 1))).normalized()
        if not inside(block, T.world(s).translation - axis * .017):
            dry.append(s.name[12:])
    say(len(pan) == 20 and not dry, f'{len(pan) - len(dry)}/{len(pan)} oil pan screws reach into the block (point 17 mm up the shank) {dry}')

    for h in ('Upper', 'Lower'):
        hose = bpy.data.objects[P + 'RadiatorHose_' + h]
        M = T.world(hose)
        # the first 27 / 21 rings are the tube; the flanges come after them
        n = {'Upper': 21, 'Lower': 27}[h]
        V = [M @ v.co for v in hose.data.vertices]
        C = [sum(V[i * 18:i * 18 + 18], Vector()) / 18 for i in range(n)]
        for k in ('01', '02'):
            name = f'Socket_Bolt_M6_HoseClamp_{h}_{k}'
            s = bpy.data.objects.get(name)
            kids = list(s.children) if s else []
            ok = bool(s) and s.parent == hose and len(kids) == 1 and kids[0].name == f'Hose_Clamp_{h}Hose_{k}'
            why = 'missing or wrong parent / child'
            if ok:
                p = T.world(s).translation
                z = (T.world(s).to_3x3() @ Vector((0, 0, 1))).normalized()
                cz = (T.world(kids[0]).to_3x3() @ Vector((0, 0, 1))).normalized()
                i = min(range(n - 1), key=lambda i: ((C[i] + C[i + 1]) / 2 - p).length)
                t = (C[i + 1] - C[i]).normalized()
                a, ab = C[i], C[i + 1] - C[i]
                off_line = min((p - (C[j] + (C[j + 1] - C[j]) * max(0, min(1, (p - C[j]).dot(C[j + 1] - C[j]) /
                                                                              (C[j + 1] - C[j]).length_squared)))).length
                               for j in range(n - 1))
                end = C[0] if (p - C[0]).length < (p - C[-1]).length else C[-1]
                inward = (C[1] - C[0]) if end == C[0] else (C[-2] - C[-1])
                ang = math.degrees(math.acos(min(1, abs(z.dot(t)))))
                ok = ang < 8 and z.dot(inward) > 0 and abs(z.dot(cz)) > .999 and off_line < .002 and \
                    (kids[0].matrix_basis.translation.length < 1e-6)
                why = f'axis {ang:.1f} deg off the hose, {off_line * 1000:.1f} mm off its centre line, end distance {(p - end).length * 1000:.1f} mm'
            say(ok, f'{name}: {why}')

    for name, parent in (('DrainPlug', None), ('Dipstick', None)):
        o = bpy.data.objects.get(P + name)
        say(bool(o) and o.users_collection[0].name == COLL, f'{P + name} exists in module 02')
    plug = bpy.data.objects[P + 'DrainPlug']
    s = bpy.data.objects.get('Socket_Bolt_M10_DrainPlug')
    say(bool(s) and s.parent == plug and [c.name for c in s.children] == ['Bolt_M10_DrainPlug'], 'drain plug socket under the plug')
    say(not inside(bpy.data.objects[P + 'OilPan'], Vector((.045, -.88, .530))), 'the sump has a hole behind the plug')
    stick = T.world(bpy.data.objects[P + 'Dipstick']).translation
    a = bpy.data.objects.get('Anchor_Dipstick')
    say(bool(a) and (T.world(a).translation - stick).length < .001, f'dipstick origin at its handle {tuple(round(v, 3) for v in stick)}')
    # the dipstick tube and ring keep clear of the other parts of the van
    d = bpy.data.objects[P + 'Dipstick']
    hit = []
    for o in bpy.context.scene.objects:
        if o.type == 'MESH' and o.name.startswith('Part_') and o not in (d, bpy.data.objects[P + 'Block']):
            n = T.overlaps(d, o)[0]
            if n:
                hit.append((o.name, n))
    say(not hit, f'dipstick crosses no other part {hit[:6]}')

    # front driveshaft at full bump (+0.088 at the hub), tilted about its own origin as the game does
    shaft = bpy.data.objects['Part_Drive_FrontDriveshaft']
    W = T.world(shaft)
    org = W.translation
    fl = bpy.data.objects.get('Anchor_Yoke_FrontAxle')
    rest = T.world(fl).translation if fl else Vector((.110, -.904, .388))
    q = (rest - org).normalized().rotation_difference((rest + Vector((0, 0, .088)) - org).normalized())
    R = Matrix.Translation(org) @ q.to_matrix().to_4x4() @ Matrix.Translation(-org)
    shaft.data.calc_loop_triangles()
    V = [R @ W @ v.co for v in shaft.data.vertices]
    pts = list(V)
    for t in shaft.data.loop_triangles:
        a, b, c = (V[i] for i in t.vertices)
        k = max(1, int(max((a - b).length, (b - c).length, (c - a).length) / .006))
        pts += [a + (b - a) * (i / k) + (c - a) * (j / k) for i in range(k + 1) for j in range(k + 1 - i)]
    for name in ('OilPan', 'DrainPlug'):
        o = bpy.data.objects[P + name]
        tree = T.bvh(o)[0]
        d = min((h[3] for h in (tree.find_nearest(p, .1) for p in pts) if h[0]), default=.1)
        crossing = T.overlaps(shaft, o, Ma=R @ W)[0]
        say(d >= .015 and not crossing, f'front shaft at +0.088 is {d * 1000:.1f} mm from {name} ({crossing} crossing faces)')

    want = {'Anchor_DrainPlug': None, 'Anchor_Dipstick': None, 'Anchor_RadiatorCap': (.125, -1.81, 1.185),
            'Anchor_OilFiller': (0, -1.265, 1.226)}
    for n, p in want.items():
        a = bpy.data.objects.get(n)
        ok = bool(a) and a.users_collection[0].name == COLL and (p is None or (T.world(a).translation - Vector(p)).length < .002)
        say(ok, f'{n} at {a and tuple(round(v, 3) for v in T.world(a).translation)}')

    nocol, badcol = [], []
    for o in parts:
        cols = [c for c in o.children if c.name == 'Col_' + o.name[5:]]
        if not cols:
            nocol.append(o.name)
            continue
        c = cols[0]
        h = T.mesh_health(c)
        if h['loose'] or h['open'] or h['nonman'] or not c.matrix_basis.is_identity or not c.matrix_parent_inverse.is_identity \
                or 'COL_Colliders' not in [k.name for k in c.users_collection] or not c.data.name.startswith(c.name):
            badcol.append(c.name)
    say(not nocol and not badcol, f'{len(parts)} parts, colliders missing {nocol} bad {badcol}')
    f = bpy.data.objects['Col_UMZ417_Flywheel']
    V = [T.world(f) @ v.co for v in f.data.vertices]
    dim = [round(max(v[i] for v in V) - min(v[i] for v in V), 3) for i in range(3)]
    say(dim == [.34, .03, .34], f'flywheel collider {dim} (axis Y, r 0.17 x 0.03)')

    for name in ('DrainPlug', 'Dipstick'):
        h = T.mesh_health(bpy.data.objects[P + name])
        say(not any(h[k] for k in ('ngon', 'loose', 'nonman', 'open', 'zero', 'inverted')), f'{name} mesh clean {h}')
    bad = [o.name for o in parts if not o.data.name.startswith(o.name)]
    say(not bad, f'mesh data named after the part {bad}')
    pan = bpy.data.objects[P + 'OilPan']
    axle = bpy.data.objects['Part_Axle_Front']
    up = Matrix.Translation((0, 0, .088))  # both hubs at full bump
    hit = [o.name for o in [axle, *axle.children_recursive]
           if o.type == 'MESH' and not o.name.startswith('Col_') and T.overlaps(o, pan, Ma=up @ T.world(o))[0]]
    say(not hit, f'front axle at full bump clear of the oil pan {hit}')
    floor = min(p.z for p in (T.world(pan) @ v.co for v in pan.data.vertices) if p.y < -1.0)
    under = [o.name for o in bpy.data.collections[COLL].all_objects
             if o.type == 'MESH' and o != pan and not o.name.startswith('Col_')
             and any(-.099 < p.x < .099 and -1.34 < p.y < -1.01 and .55 < p.z < floor for p in (T.world(o) @ v.co for v in o.data.vertices))]
    say(not under, f'nothing inside the engine pokes through the shallow pan floor (z {floor:.3f}) {under}')
    n, budget, _ = T.tri_report()['02']
    say(n <= budget, f'02 triangles {n} / {budget}')
