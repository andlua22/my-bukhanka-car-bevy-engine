"""Acceptance checks of the b1 step: dials, needles, visibility from the driver's eye, glovebox, controls, ignition."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

from b1_dash import DASH, GAUGES, GX0, GX1, GZ0, GZ1, NEEDLE, Y_DIAL, Y_FACE
from uaz_tools import bvh, mesh_health, overlaps, tris, world

EYE = Vector((.615, -1.05, 1.62))
LID_OPEN = -1.42  # about Blender +X = Bevy +X: the top swings towards the seats


def line(ok, t):
    print('PASS' if ok else 'FAIL', t)


def tree(o, skip=()):
    """World BVH of `o` without the faces whose material name starts with one of `skip`."""
    M = world(o)
    mats = [m.name if m else '' for m in o.data.materials]
    polys = [p.vertices[:] for p in o.data.polygons
             if not (mats and skip and mats[p.material_index].startswith(skip))]
    return BVHTree.FromPolygons([M @ v.co for v in o.data.vertices], polys)


def dial_points(name, n=28):
    cx, cz, _, ri = GAUGES[name]
    r = ri * .98
    return [Vector((cx + x, Y_DIAL + .0002, cz + z)) for x in (r * (2 * (i + .5) / n - 1) for i in range(n))
            for z in (r * (2 * (j + .5) / n - 1) for j in range(n)) if x * x + z * z <= r * r]


def ink_points(name, step=5):
    """3D points of the white scale and numerals, read from the packed texture through the dial's UV rule."""
    img = bpy.data.images['TEX_Gauge_' + name]
    w, h = img.size
    px = img.pixels[:]
    cx, cz, _, ri = GAUGES[name]
    R = ri + .001
    out = []
    for j in range(0, h, step):
        for i in range(0, w, step):
            k = 4 * (j * w + i)
            if min(px[k:k + 3]) > .7:
                u, v = (i + .5) / w, (j + .5) / h
                x, z = (.5 - u) * 2 * R, (v - .5) * 2 * R
                if x * x + z * z <= ri * ri:
                    out.append(Vector((cx + x, Y_DIAL + .0002, cz + z)))
    return out


def blocked(trees, pts, eye=EYE):
    hit = {k: 0 for k in trees}
    total = 0
    for p in pts:
        d = p - eye
        L = d.length
        d.normalize()
        first = None
        for k, t in trees.items():
            h = t.ray_cast(eye, d, L - .0004)
            if h[0] is not None and (first is None or h[3] < first[0]):
                first = (h[3], k)
        if first:
            hit[first[1]] += 1
            total += 1
    return total / len(pts), {k: round(v / len(pts), 3) for k, v in hit.items() if v}


def split_bezels(o):
    """(dash without glass and bezels, bezels only): a dial's own rim shading its edge is how a gauge looks."""
    M = world(o)
    co = [M @ v.co for v in o.data.vertices]
    rest, rims = [], []
    for p in o.data.polygons:
        if o.data.materials[p.material_index].name == 'MAT_Gauge_Glass':
            continue
        q = [co[i] for i in p.vertices]
        rim = any(all(-1.7556 < v.y < -1.7429 and ri - .001 < math.hypot(v.x - cx, v.z - cz) < ro + .0001 for v in q)
                  for cx, cz, ro, ri in GAUGES.values())
        (rims if rim else rest).append(p.vertices[:])
    return BVHTree.FromPolygons(co, rest), BVHTree.FromPolygons(co, rims)


def visibility():
    """Rays from the eye to many points of each dial. Glass and needles do not count."""
    O = bpy.data.objects
    dash, rims = split_bezels(O['Part_Body_Dashboard'])
    trees = {'dash': dash, 'own bezel': rims}
    for n in ('Part_Body_SteeringWheel', 'Part_Body_SteeringColumn'):
        trees[n[10:]] = tree(O[n])
    for n in ('Part_Body_MainShell', 'Part_Body_Door_FR', 'Part_Body_SunVisor_R', 'Part_Body_RearViewMirror'):
        if n in O:
            trees[n[10:]] = tree(O[n])
    for name in GAUGES:
        share, by = blocked(trees, dial_points(name))
        ink, iby = blocked(trees, ink_points(name))
        other = blocked({'dash': dash}, dial_points(name))[0]
        line(other < .005 and ink <= .10, f'{name} dial from the eye: face blocked {share:.1%} {by}; '
             f'white scale and numerals blocked {ink:.1%} {iby}')


def shells(o):
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.transform(world(o))
    mats = [m.name for m in o.data.materials]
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
        p = [v.co.copy() for f in sh for v in f.verts]
        out.append((len(sh), {mats[f.material_index] for f in sh},
                    [min(v[k] for v in p) for k in range(3)], [max(v[k] for v in p) for k in range(3)], p))
    bm.free()
    return out


def dials():
    o = bpy.data.objects['Part_Body_Dashboard']
    me = o.data
    M = world(o)
    uv = me.uv_layers['UVMap'].data
    sh = shells(o)
    for name, (cx, cz, ro, ri) in GAUGES.items():
        img = bpy.data.images.get('TEX_Gauge_' + name)
        mat = bpy.data.materials.get('MAT_Gauge_' + name)
        linked = bool(mat) and any(n.type == 'TEX_IMAGE' and n.image == img and n.outputs['Color'].is_linked
                                   for n in mat.node_tree.nodes)
        err, loops = 0.0, 0
        for p in me.polygons:
            if me.materials[p.material_index] == mat:
                for li in p.loop_indices:
                    q = M @ me.vertices[me.loops[li].vertex_index].co
                    want = Vector((.5 - (q.x - cx) / (2 * (ri + .001)), .5 + (q.z - cz) / (2 * (ri + .001))))
                    err = max(err, (Vector(uv[li].uv) - want).length)
                    loops += 1
        line(linked and img.packed_file is not None and tuple(img.size) == (512, 512) and loops > 0 and err < 1e-3,
             f'{name}: packed 512 px face on Base Color, UVs map the disc, u towards the driver\'s right (err {err:.1e})')
        ring = [s for s in sh if 'MAT_Body_Chrome' in s[1] and abs((s[3][0] - s[2][0]) - 2 * ro) < .002
                and abs((s[2][0] + s[3][0]) / 2 - cx) < .002]
        hole = ring and min(math.hypot(v.x - cx, v.z - cz) for v in ring[0][4]) > ri - .001
        line(len(ring) == 1 and ring[0][0] <= 64 and hole, f'{name}: hollow bezel, {ring[0][0] if ring else None} faces')
        chrome = [[math.hypot(q.x - cx, q.z - cz) for q in (M @ me.vertices[i].co for i in p.vertices)]
                  for p in me.polygons if me.materials[p.material_index].name == 'MAT_Body_Chrome'
                  and all(-1.7556 < (M @ me.vertices[i].co).y < -1.7429 and ri - .001
                          < math.hypot((M @ me.vertices[i].co).x - cx, (M @ me.vertices[i].co).z - cz) < ro + .0001
                          for i in p.vertices)]
        wide = max((max(r) - min(r) for r in chrome), default=9.0)
        line(len(chrome) == 16 and wide < .002, f'{name}: black rim with a chrome edge {wide * 1000:.1f} mm wide (< 2 mm)')
        glass = [s for s in sh if 'MAT_Gauge_Glass' in s[1] and abs((s[2][0] + s[3][0]) / 2 - cx) < .002]
        line(len(glass) == 1, f'{name}: one glass disc')
    g = bpy.data.materials['MAT_Gauge_Glass']
    a = next(n for n in g.node_tree.nodes if n.type == 'BSDF_PRINCIPLED').inputs['Alpha'].default_value
    line(g.surface_render_method == 'BLENDED' and a < .5, f'glass material blends, alpha {a:.2f}')
    lip = min(v.co.z for v in me.vertices if (M @ v.co).y > -1.737 + .0001 - .001 and .34 < (M @ v.co).x < .73
              and (M @ v.co).z > 1.34) + M.translation.z
    front = max((M @ v.co).y for v in me.vertices if .34 < (M @ v.co).x < .73 and 1.349 < (M @ v.co).z < 1.37)
    line(abs(lip - 1.350) < .0015, f'visor lower edge z {lip:.4f} (want 1.350), reaches y {front:.4f}')


def needles():
    d = bpy.data.objects['Part_Body_Dashboard']
    for name, (cx, cz, ro, ri) in GAUGES.items():
        o = bpy.data.objects['Part_Needle_' + NEEDLE[name]]
        M = world(o)
        rest = M.to_quaternion().angle < 1e-4
        at = (M.translation - Vector((cx, -1.750, cz))).length < 1e-4
        up = max(v.co.z for v in o.data.vertices) > .7 * ri and -min(v.co.z for v in o.data.vertices) < .4 * ri
        k = sum(overlaps(o, d, Ma=M @ Matrix.Rotation(math.radians(a), 4, 'Y'))[0] for a in range(-135, 136, 15))
        line(rest and at and up and k == 0,
             f'{o.name}: identity rest {rest}, origin on the dial centre {at}, points up {up}, sweep clear ({k} pairs)')


def glovebox():
    O = bpy.data.objects
    d, lid = O['Part_Body_Dashboard'], O['Part_Body_GloveboxLid']
    t = tree(d)
    a = world(O['Anchor_Glovebox']).translation
    dist = lambda o, v: (t.ray_cast(o, Vector(v))[3] or 9.0)
    w = dist(a, (1, 0, 0)) + dist(a, (-1, 0, 0))
    h = dist(a, (0, 0, 1)) + dist(a, (0, 0, -1))
    inside = w < .5 and h < .15 and dist(a, (0, -1, 0)) < .2
    depth = [Y_FACE - t.ray_cast(Vector((GX0 + .005 + (GX1 - GX0 - .01) * i / 8, Y_FACE, GZ0 + .005 + (GZ1 - GZ0 - .01) * j / 6)),
                                 Vector((0, -1, 0)))[0].y for i in range(9) for j in range(7)]
    floor = depth[0::7]
    line(inside and abs(w - .46) < .002 and abs(h - .13) < .002 and min(floor) > .175,
         f'glovebox cavity {w:.3f} x {h:.3f}, depth {min(floor):.3f}-{max(floor):.3f} along the floor, '
         f'{min(depth):.3f} at the top outboard corner under the cowl; anchor inside {inside}')
    lt = tree(lid)
    miss = n = 0
    for i in range(24):
        for j in range(10):
            p = Vector((GX0 + .001 + (GX1 - GX0 - .002) * i / 23, Y_FACE, GZ0 + .003 + (GZ1 - GZ0 - .004) * j / 9))
            n += 1
            miss += lt.ray_cast(p + Vector((0, .2, 0)), Vector((0, -1, 0)), .21)[0] is None
    line(miss == 0, f'closed lid covers the opening ({miss}/{n} rays pass it)')
    others = [d] + [O[x] for x in ('Part_Body_MainShell', 'Part_Body_GrabHandle', 'Part_Body_Door_FL', 'Part_Body_Seat_Passenger',
                                   'Part_Body_Seat_Driver', 'Part_Body_EngineDoghouse') if x in O]
    M = world(lid)

    def swing(objs):
        bad = []
        for i in range(29):
            X = M @ Matrix.Rotation(LID_OPEN * i / 28, 4, 'X')
            bad += [(round(LID_OPEN * i / 28, 2), x.name, k) for x in objs if (k := overlaps(lid, x, Ma=X)[0])]
        return bad
    bad = swing(others)
    line(not bad, f'lid swings 0 .. {LID_OPEN} rad clear of dash, shell, grab handle, door, seats, doghouse: {bad[:6]}')
    bad = swing([O['Part_Body_RadiatorShroud']])
    line(not bad, f'lid swings clear of the fixed radiator shroud: {len(bad)} poses hit, first {bad[:2]}')
    top = (M @ Matrix.Rotation(LID_OPEN, 4, 'X') @ Vector((0, 0, .148)))
    line(top.y - M.translation.y > .14, f'open lid lies towards the seats (top at y {top.y:.3f})')
    socks = [O.get('Socket_Bolt_M6_Glovebox_' + s) for s in 'LR']
    line(all(s and s.parent == lid for s in socks), 'glovebox sockets hang on the lid')
    if all(socks):
        glovebox_bolts(lid, d, socks, lt, swing)


def glovebox_bolts(lid, dash, socks, lid_tree, swing):
    """A boss holds each M6 shank, and the open lid offers both bolts to the player."""
    M = world(lid)
    X = M @ Matrix.Rotation(LID_OPEN, 4, 'X') @ M.inverted()  # closed -> open, in world space
    open_lid = BVHTree.FromPolygons([X @ M @ v.co for v in lid.data.vertices], [p.vertices[:] for p in lid.data.polygons])
    dt = tree(dash)
    for s in socks:
        S = world(s)
        at, axis = S.translation, S.col[2].to_3d().normalized()
        bolt = next(c for c in s.children if c.name.startswith('Bolt_'))
        co = [world(bolt) @ v.co for v in bolt.data.vertices]
        shank = -min(v.co.z for v in bolt.data.vertices)
        # material behind the seat, measured on the axis and on the shank surface
        deep = []
        for off in ((0, 0), (.0029, 0), (-.0029, 0), (0, .0029), (0, -.0029)):
            h = lid_tree.ray_cast(S @ Vector((*off, -.0002)), -axis, .05)
            deep.append(h[3] + .0002 if h[0] is not None else 0.0)
        line(min(deep) >= max(.010, shank), f'{s.name}: {min(deep) * 1000:.1f} mm boss behind the seat '
             f'(>= 10 mm, shank {shank * 1000:.1f} mm)')
        a, v = X @ at, (X.to_3x3() @ axis).normalized()
        hit = [n for n, t in (('lid', open_lid), ('dash', dt)) if t.ray_cast(a + v * .2, -v, .2 - .006)[0] is not None]
        line(not hit and v.y > .9, f'{s.name}: with the lid open the axis points to the seats and is free; in the way: {hit}')
        line(min(p.z for p in co) > GZ0, f'{bolt.name}: nothing under the tub floor (lowest z {min(p.z for p in co):.4f})')
        head = [p for p, v in zip(co, bolt.data.vertices) if v.co.z >= 0]
        head_in_lid = max(p.y for p in head) - min((M @ q.co).y for q in lid.data.vertices if (M @ q.co).z > 1.19)
        line(head_in_lid < 0, f'{bolt.name}: head stays behind the lid face')
        bad = [(round(LID_OPEN * i / 28, 2), k) for i in range(29) if (k := overlaps(
            bolt, dash, Ma=M @ Matrix.Rotation(LID_OPEN * i / 28, 4, 'X') @ M.inverted() @ world(bolt))[0])]
        line(not bad, f'{bolt.name}: swings with the lid clear of the dash {bad[:3]}')


def clashes():
    O = bpy.data.objects
    d = O['Part_Body_Dashboard']
    rad = overlaps(d, O['Part_UMZ417_Radiator'])
    line(rad[0] == 0, f'dash clear of the radiator ({rad[0]} pairs) {rad[1] or ""}')
    bad = []
    for o in O:
        if o.type == 'MESH' and o.name.startswith(('Part_UMZ417', 'Part_Pedal', 'Part_Body_', 'Part_Drive', 'Part_Elec', 'Hose_')) \
                and o.name not in ('Part_Body_Dashboard', 'Part_Body_GrabHandle'):
            k, box = overlaps(d, o)
            if k:
                bad.append((o.name, k, box))
    line(not bad, f'dash clear of engine, pedals, shell, doors, column, wheel, wiring: {bad[:5]}')


def radiator_hidden(step=.02):
    """The radiator under the cowl does not show in the cab: rays to points all over it from a grid of heads, seated
    and leaning forward. Only fixed things hide it here (no wheel, column or seats)."""
    O = bpy.data.objects
    occ = [tree(O[n]) for n in ('Part_Body_Dashboard', 'Part_Body_RadiatorShroud', 'Part_Body_MainShell',
                                'Part_Body_EngineDoghouse', 'Part_Body_GloveboxLid')]
    rad = O['Part_UMZ417_Radiator']
    M, me = world(rad), rad.data
    me.calc_loop_triangles()
    pts = []
    for t in me.loop_triangles:
        a, b, c = (M @ me.vertices[i].co for i in t.vertices)
        n = max(1, int(max((b - a).length, (c - a).length, (c - b).length) / step))
        pts += [a + (b - a) * ((i + 1 / 3) / n) + (c - a) * ((j + 1 / 3) / n) for i in range(n) for j in range(n - i)]
    eyes = [Vector((x, y, z)) for x in (-.615, -.4, -.2, 0, .2, .4, .615) for y in (-1.25, -1.05, -.8)
            for z in (1.45, 1.62, 1.85)]
    eyes += [Vector((x, -1.5, z)) for x in (-.4, -.2, 0, .2, .4) for z in (1.45, 1.62)]  # leaning over the dash
    eyes += [Vector((x, -1.25, 1.3)) for x in (-.615, .615)]  # ducked beside the doghouse
    seen = {}
    for e in eyes:
        k = 0
        for p in pts:
            d = p - e
            far = d.length - .0005
            d.normalize()
            k += all(t.ray_cast(e, d, far)[0] is None for t in occ)
        if k:
            seen[tuple(round(c, 3) for c in e)] = k
    line(not seen, f'radiator hidden under the dash from {len(eyes)} eye points ({len(pts)} points on it each); '
         f'seen: {sorted(seen.items(), key=lambda s: -s[1])[:4]} ({len(seen)} eyes)')


def controls():
    O = bpy.data.objects
    for n, p in (('Part_Switch_CabinLight', (.010, -1.765, 1.245)), ('Part_Lever_Choke', (.100, -1.765, 1.205))):
        at = world(O[n]).translation
        xmin = min((world(O[n]) @ v.co).x for v in O[n].data.vertices)
        line((at - Vector(p)).length < 1e-4 and xmin > -.01, f'{n} at {tuple(round(c, 3) for c in at)}, clear of the grille')
    line('Part_Elec_IgnitionSwitch' not in O, 'Part_Elec_IgnitionSwitch deleted')
    key, s, b = O['Part_Switch_IgnitionKey'], O.get('Socket_Bolt_M6_IgnSw'), O.get('Bolt_M6_IgnSw')
    d = world(s).translation - world(key).translation
    drop, away = -d.z, math.hypot(d.x, d.z)
    line(s.parent == key and b.parent == s and .035 < drop < .060 and abs(away - .055) < .002
         and abs(world(s).translation.y - Y_FACE) < 1e-4,
         f'ignition socket and bolt on the key part, {away * 1000:.0f} mm from it ({drop * 1000:.0f} mm below, '
         f'{d.x * 1000:.0f} mm to the side) on the dash face')
    ignition_bolt(key, s, b)


def ignition_bolt(key, sock, bolt):
    """The key's 45 mm pick sphere (Rust tag_cab_ctrl) leaves the bolt free, also from the driver's eye and with the
    key turned: the bolt is a child of the key, so it travels on the dash face with it."""
    O = bpy.data.objects
    ctrls = [world(o).translation for o in O if o.name.startswith(('Part_Switch_', 'Part_Lever_Choke'))]
    others = [o for o in O if o.type == 'MESH' and o.name.startswith('Part_') and o.name != 'Part_Body_Dashboard']
    dt = tree(O['Part_Body_Dashboard'])
    K = world(key)
    worst_gap, hits = 9.0, []
    for ang in (0.0, .78, 1.42):  # Off, Acc, Start: Bevy rotation_z(-ang) = Blender +Y
        T = K @ Matrix.Rotation(ang, 4, 'Y') @ K.inverted()
        at = T @ world(sock).translation
        top = at + Vector((0, .0045, 0))
        ray = (top - EYE).normalized()
        worst_gap = min([worst_gap] + [(c - at).length for c in ctrls] +
                        [(c - EYE - ray * (c - EYE).dot(ray)).length for c in ctrls])
        # nothing proud of the flat face under the head
        for dx, dz in ((0, 0), (.0068, 0), (-.0068, 0), (0, .0068), (0, -.0068)):
            h = dt.ray_cast(at + Vector((dx, .03, dz)), Vector((0, -1, 0)))[0]
            if h is None or abs(h.y - Y_FACE) > 1e-4:
                hits.append((ang, 'dash face', dx, dz))
        hits += [(ang, o.name) for o in others if o != key and overlaps(bolt, o, Ma=T @ world(bolt))[0]]
    line(worst_gap > .045, f'ignition bolt outside every cab control\'s 45 mm pick sphere, also along the eye ray: '
         f'{worst_gap * 1000:.1f} mm')
    line(not hits, f'ignition bolt sits on flat, free dash face at all three key positions: {hits[:4]}')
    at = world(sock).translation + Vector((0, .0046, 0))
    seen = [o.name for o in others + [O['Part_Body_Dashboard']]
            if tree(o).ray_cast(EYE, (at - EYE).normalized(), (at - EYE).length - .0004)[0] is not None]
    print('  ignition bolt head from the driver\'s eye, behind:', seen or 'nothing')


def sockets():
    """Nothing stands in front of a dash socket along its axis."""
    meshes = [o for o in bpy.data.objects if o.type == 'MESH' and o.name.startswith('Part_')]
    trees = {o.name: bvh(o)[0] for o in meshes}
    for n in ('Dash_L', 'Dash_C', 'Dash_R', 'IgnSw'):
        M = world(bpy.data.objects['Socket_Bolt_M6_' + n])
        axis, at = M.col[2].to_3d().normalized(), M.translation
        reach = .06 if n == 'Dash_C' else .2  # the windscreen is 20 cm above the pad
        hits = [k for k, t in trees.items() if t.ray_cast(at + axis * reach, -axis, reach - .006)[0] is not None]
        line(not hits, f'Socket_Bolt_M6_{n} reachable along its axis; in the way: {hits}')


def paint():
    O = bpy.data.objects
    value = lambda m, k: next(n for n in m.node_tree.nodes if n.type == 'BSDF_PRINCIPLED').inputs[k].default_value
    rgb = list(value(bpy.data.materials[DASH], 'Base Color'))[:3]
    old = list(value(bpy.data.materials['MAT_Body_DashGrey'], 'Base Color'))[:3]
    line(min(rgb) > .3 and max(rgb) - min(rgb) < .05, f'{DASH} is a light neutral grey {[round(c, 3) for c in rgb]}')
    line(max(abs(a - b) for a, b in zip(old, (.028, .042, .026))) < 1e-3, 'MAT_Body_DashGrey unchanged')
    for n in ('Part_Body_Dashboard', 'Part_Body_GloveboxLid'):
        me = O[n].data
        used = [me.materials[p.material_index].name for p in me.polygons]
        line(DASH in used and 'MAT_Body_DashGrey' not in used, f'{n} painted {DASH} ({used.count(DASH)} faces)')
    plate = [s for s in shells(O['Part_Body_Dashboard']) if s[2][0] < .38 and s[3][0] > .80 and s[3][1] < -1.75]
    line(any(s[1] == {'MAT_Body_BlackTrim'} for s in plate), 'gauge plate is black')


def meshes():
    O = bpy.data.objects
    names = ['Part_Body_Dashboard', 'Part_Body_GloveboxLid'] + ['Part_Needle_' + v for v in NEEDLE.values()]
    for n in names:
        h = mesh_health(O[n])
        ok = not (h['ngon'] or h['loose'] or h['nonman'] or h['open'] or h['zero'] or h['inverted']) and h['uv']
        line(ok, f'{n} {h}')
    k = tris(O['Part_Body_Dashboard'])
    line(k <= 4700, f'dashboard {k} tris (<= 4700)')
    c = O['Col_Body_Dashboard']
    h = mesh_health(c)
    me = c.data
    convex = all(p.normal.dot(v.co - me.vertices[p.vertices[0]].co) < 1e-4 for p in me.polygons for v in me.vertices)
    ident = all(abs((c.matrix_parent_inverse @ c.matrix_basis)[i][j] - (i == j)) < 1e-5 for i in range(4) for j in range(4))
    d = O['Part_Body_Dashboard']
    top = max((world(c) @ v.co).z for v in me.vertices) if me.vertices else 0
    line(tris(c) >= 12 and not (h['open'] or h['nonman'] or h['loose']) and convex and ident and c.parent == d
         and abs(top - max((world(d) @ v.co).z for v in d.data.vertices)) < .01,
         f'Col_Body_Dashboard closed, convex, identity ({tris(c)} tris)')


def run():
    dials()
    needles()
    visibility()
    glovebox()
    clashes()
    radiator_hidden()
    controls()
    sockets()
    paint()
    meshes()
