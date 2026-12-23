"""Acceptance checks for s1_wheels (PLAN 0C.6, 0C.7): run after the step, prints PASS / FAIL lines."""
import math

import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

import uaz_tools as T

CORNERS = ('FL', 'FR', 'RL', 'RR')


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's1:', msg)


def local(o):
    """World-space vertex positions relative to the object origin."""
    M = T.world(o)
    return [M @ v.co - M.translation for v in o.data.vertices]


def run():
    O = bpy.data.objects
    bpy.context.view_layer.update()
    rims = ['Part_Wheel_Rim_' + c for c in CORNERS] + ['Part_Wheel_Spare']
    tyres = ['Part_Wheel_Tire_' + c for c in CORNERS] + ['Part_Wheel_Tire_Spare']
    missing = [n for n in rims + tyres if n not in O]
    say(not missing, f'5 rims and 5 tyres exist; missing {missing}')
    if missing:
        return
    say(all(O[t].parent == O[r] for r, t in zip(rims, tyres)), 'every tyre is a child of its rim')
    say(all((T.world(O[t]).translation - T.world(O[r]).translation).length < 1e-5 for r, t in zip(rims, tyres)),
        'tyre and rim share an origin')

    for n in rims + tyres:
        o = O[n]
        h = T.mesh_health(o)
        limit = 2800 if n in rims else 4100
        bad = {k: h[k] for k in ('ngon', 'loose', 'nonman', 'open', 'zero', 'inverted') if h[k]}
        say(h['tris'] <= limit and not bad and h['uv'], f'{n} {h["tris"]} / {limit} triangles, defects {bad}')
        say(o.data.name == n, f'{n} mesh data name {o.data.name}')
    total = sum(T.tris(O[n]) for n in rims + tyres)
    total += sum(T.tris(o) for o in O if o.name.startswith('Bolt_M14_Lug'))
    say(total <= 34500, f'wheels with lug nuts {total} / 34500 triangles')

    for r, t in zip(rims, tyres):
        ax = 2 if r.endswith('Spare') else 0
        other = [i for i in range(3) if i != ax]
        for n, radius, width in ((t, .3725, .229), (r, .2205, None)):
            p = local(O[n])
            rmax = max(math.hypot(v[other[0]], v[other[1]]) for v in p)
            w = max(v[ax] for v in p) - min(v[ax] for v in p)
            ok = abs(rmax - radius) < .001 and (width is None or abs(w - width) < .001)
            say(ok, f'{n} radius {rmax:.4f} (want {radius}), width {w:.4f}' + (f' (want {width})' if width else ''))

    # lug seats: a 60 degree included cone under the nut, and a through hole
    bad_cone, bad_hole, gaps = [], [], []
    for c in CORNERS:
        rim = O['Part_Wheel_Rim_' + c]
        tree = T.bvh(rim)[0]
        for i in range(1, 6):
            s = O['Socket_Bolt_M14_Lug_%s_0%d' % (c, i)]
            F = T.world(s)
            axis = (F.to_3x3() @ Vector((0, 0, 1))).normalized()
            x = (F.to_3x3() @ Vector((1, 0, 0))).normalized()
            y = axis.cross(x)
            angles = []
            for k in range(8):
                q = math.radians(45 * k + 7)
                start = F.translation + (x * math.cos(q) + y * math.sin(q)) * .0098 + axis * .03
                hit = tree.ray_cast(start, -axis, .06)
                if hit[0] is not None:
                    angles.append(math.degrees(math.acos(min(1, abs(hit[1].dot(axis))))))
            if len(angles) < 8 or any(abs(a - 60) > 2 for a in angles):
                bad_cone.append((s.name, sorted({round(a) for a in angles})))
            if not T.hole_test(s)[0] or tree.ray_cast(F.translation + axis * .03, -axis, .06)[0] is not None:
                bad_hole.append(s.name)
            g = T.head_gap(s)
            gaps.append(9 if g is None else abs(g))
    say(not bad_cone, f'20 lug seats are 60 degree cones (face 60 degrees to the axis); off {bad_cone[:4]}')
    say(not bad_hole, f'20 lug holes pass hole_test and go through; failing {bad_hole[:6]}')
    say(max(gaps) <= .001, f'20 lug nuts seated, worst gap {max(gaps) * 1000:.3f} mm')

    for i in (1, 2):
        s = O['Socket_Bolt_M12_Spare_0%d' % i]
        ok, info = T.hole_test(s)
        tree = T.bvh(O['Part_Wheel_Spare'])[0]
        p = T.world(s).translation
        hit = tree.ray_cast(p - Vector((0, 0, .01)), Vector((0, 0, 1)), .02)
        through = hit[0] is None
        near = tree.find_nearest(p)[3]
        say(ok and through and near < .0075, f'{s.name} through hole {ok} {info}, socket {near * 1000:.1f} mm from the hole edge')

    # five vent slots per rim: a ray along the axle goes through at each of them, and not between them
    for n in rims:
        o = O[n]
        tree = T.bvh(o)[0]
        P = T.world(o).translation

        def open_at(deg):
            q = math.radians(deg)
            u, v = .137 * math.cos(q), .137 * math.sin(q)
            off, d = (Vector((u, -v, -.3)), Vector((0, 0, 1))) if n.endswith('Spare') else (Vector((-.3, u, v)), Vector((1, 0, 0)))
            return tree.ray_cast(P + off, d, .6)[0] is None
        slots = [open_at(36 + 72 * k) for k in range(5)]
        solid = [not open_at(72 * k + 14) for k in range(5)]
        say(all(slots) and all(solid), f'{n} 5 vent slots open {sum(slots)}, disc solid between {sum(solid)}')

    # nothing of the axles may show through or cross the disc
    for n in rims[:4]:
        o = O[n]
        front = T.world(o).translation.y < 0
        axle = O['Part_Axle_Front' if front else 'Part_Axle_Rear']
        k, box = T.overlaps(o, axle)
        inner = 0
        if k:  # only the hub cap may enclose the axle end
            cx = abs(T.world(o).translation.x)
            inner = min(abs(box[0][0]), abs(box[0][1])) - cx
        say(not k or inner > .05, f'{n} clear of {axle.name} apart from the hub cap ({k} face pairs, {inner * 1000:.0f} mm out)')

    for r, t in zip(rims, tyres):
        ax = 2 if r.endswith('Spare') else 0
        other = [i for i in range(3) if i != ax]
        for n, radius, width in ((r, .2205, .177), (t, .3725, .229)):
            name = 'Col_' + n[len('Part_'):]
            c = O.get(name)
            if c is None:
                say(False, f'{name} missing')
                continue
            identity = c.parent == O[n] and c.matrix_basis.is_identity and c.matrix_parent_inverse.is_identity
            p = local(c)
            rr = max(math.hypot(v[other[0]], v[other[1]]) for v in p)
            w = max(v[ax] for v in p) - min(v[ax] for v in p)
            say(identity and c.data.name == name and len(p) == 24 and abs(rr - radius) < 1e-4 and abs(w - width) < 1e-4,
                f'{name} 12-gon r {rr:.4f} x {w:.4f} axis {"XYZ"[ax]}, identity {identity}, {len(p)} verts')
