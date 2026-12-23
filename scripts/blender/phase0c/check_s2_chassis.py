"""Acceptance checks for s2_chassis (PLAN 0C.2-0C.4, 0C.7, 0C.9): run after the step, prints PASS / FAIL lines."""
import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

import s2_chassis as S
import uaz_tools as T

CORNERS = ('FL', 'FR', 'RL', 'RR')
TRAVEL = [-.152, -.125, -.1, -.075, -.05, -.025, 0, .025, .05, .07, .088]
LOCK = [-.6 + .05 * i for i in range(25)]  # the game clamps the steer angle to 0.60 rad


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's2:', msg)


def O(n):
    return bpy.data.objects[n]


def shells(o, keep):
    """BVH (world) of the connected pieces of `o` for which keep(lo, hi, material) is true."""
    M = T.world(o)
    bm = bmesh.new()
    bm.from_mesh(o.data)
    V, F = [], []
    for s in S.islands(bm):
        lo, hi = S.bounds(M @ v.co for v in S.sverts(s))
        if keep(lo, hi, o.data.materials[s[0].material_index].name):
            for f in s:
                F.append(list(range(len(V), len(V) + len(f.verts))))
                V += [M @ v.co for v in f.verts]
    bm.free()
    return BVHTree.FromPolygons(V, F) if F else None


def posed(o, angle, dz):
    """World matrix of a wheel object steered by `angle` about its hub and lifted by `dz`."""
    M = T.world(o)
    c = M.translation.copy()
    return Matrix.Translation(c + Vector((0, 0, dz))) @ Matrix.Rotation(angle, 4, 'Z') @ Matrix.Translation(-c) @ M


def mine_meshes(part):
    """The part and the bolts in its sockets."""
    o = O(part)
    return [o] + [b for s in o.children if s.name.startswith('Socket') for b in s.children if b.type == 'MESH']


def wheel_clashes(objs, corner):
    """Poses (angle, travel) in which the tyre or rim of `corner` touches one of `objs`."""
    hit = []
    angles = LOCK if corner[0] == 'F' else [0]
    for w in ('Part_Wheel_Tire_' + corner, 'Part_Wheel_Rim_' + corner):
        for a in angles:
            for dz in TRAVEL:
                P = posed(O(w), a, dz)
                if any(T.overlaps(O(w), o, Ma=P)[0] for o in objs):
                    hit.append((w[-8:], round(a, 2), dz))
    return hit


def bolts_and_holes():
    socks = S.mine()
    holed = [s for s in socks if T.needs_hole(s)]
    bad = [(s.name, T.hole_test(s)[1].get('why')) for s in holed if not T.hole_test(s)[0]]
    say(len(holed) > 0 and not bad, f'chassis holes {len(holed) - len(bad)}/{len(holed)}; failing {bad[:6]}')
    gaps = {s.name: T.head_gap(s) for s in holed}
    off = {n: round(g * 1000, 2) for n, g in gaps.items() if g is None or abs(g) > .001}
    say(not off, f'{len(gaps)} chassis heads seated within 1 mm; off {dict(list(off.items())[:8])}')
    bad = []
    for c in CORNERS:  # the spring eye bolt also passes through the hanger plate
        s = O(f'Socket_Bolt_M12_SpringEye_{c}_01')
        s['hole_part'] = 'Part_Frame_Ladder'
        ok, info = T.hole_test(s)
        del s['hole_part']
        if not ok:
            bad.append((c, info.get('why')))
    say(not bad, f'4 spring eye bolts have a hole in the hanger plate too; failing {bad}')

    # no head stands inside anything: lifted just over the gap tolerance it touches no mesh of module 01
    meshes = [o for o in bpy.data.collections['01_Frame_Suspension'].all_objects
              if o.type == 'MESH' and not o.name.startswith('Col_')]
    trees = {o: T.bvh(o)[0] for o in meshes}
    buried = []
    for s in holed:
        for b in s.children:
            M, axis = T.world(b), T.world(s).to_3x3().col[2].normalized()
            co = [v.co for v in b.data.vertices]
            head = [p.vertices[:] for p in b.data.polygons if all(co[i].z > -1e-4 for i in p.vertices)]
            t = BVHTree.FromPolygons([M @ v + axis * .0011 for v in co], head)
            hit = [o.name for o in meshes if o != b and t.overlap(trees[o])]
            if hit:
                buried.append((b.name, hit))
    say(not buried, f'every chassis bolt head is clear of all module 01 meshes; buried {buried[:6]}')


def rear_shocks():
    for c in ('RL', 'RR'):
        o, sx = O('Part_Susp_Shock_' + c), S.SIDE[c]
        eyes = sorted(S.shell_boxes(o, 'MAT_UAZ_Bushing_Rubber'), key=lambda b: b[0].z)
        lo, hi = S.bounds(T.world(o) @ v.co for v in o.data.vertices)
        near, far = sorted((abs(lo.x), abs(hi.x)))
        mid = sum((abs(b.x) for b in eyes[0]), 0) / 2
        say(len(eyes) == 2 and eyes[0][0].z >= .51 and near >= .535 and far <= .592 and abs(mid - .563) < .002
            and (lo.x + hi.x) * sx > 0,
            f'{o.name}: lower eye from z {eyes[0][0].z:.3f} (>= .51), |x| {near:.3f}..{far:.3f} (.535..592), centre {mid:.3f}')
        def is_mount(a, b, m):  # the upright from the axle tube to the lower eye
            return .536 < min(abs(a.x), abs(b.x)) < .540 and .54 < b.z < .56 and (a.x + b.x) * sx > 0
        upright = shells(O('Part_Axle_Rear'), is_mount)
        body = shells(o, lambda a, b, m: m != 'MAT_UAZ_Bushing_Rubber')
        top = max(hi.z for lo, hi in S.shell_boxes(O('Part_Axle_Rear')) if is_mount(lo, hi, ''))
        say(not body.overlap(upright) and top + .088 <= .640,
            f'{o.name} lower mount clear of the shock body; its top {top:.3f} + .088 bump stays under the upper tube (.640)')
        ladder = O('Part_Frame_Ladder')
        lt, M = T.bvh(ladder)[0], T.world(ladder)
        hit = [dz for dz in TRAVEL if upright.overlap(BVHTree.FromPolygons(  # the ladder moved down = the axle up
            [M @ v.co - Vector((0, 0, dz)) for v in ladder.data.vertices], [p.vertices[:] for p in ladder.data.polygons]))]
        say(not upright.overlap(lt) and not hit, f'{o.name} lower mount clear of the ladder over the travel: {hit}')


def shocks():
    for c in CORNERS:
        o = O('Part_Susp_Shock_' + c)
        # the eyes and the short neck into the upper one are the joint
        body = shells(o, lambda a, b, m: m != 'MAT_UAZ_Bushing_Rubber' and b.z - a.z > .03)
        env = ['Part_Frame_Ladder', 'Part_Susp_LeafSpring_' + c, 'Part_Axle_' + ('Front' if c[0] == 'F' else 'Rear')]
        hit = [n for n in env if body.overlap(T.bvh(O(n))[0])]
        say(not hit, f'{o.name} tubes clear of ladder, spring and axle at rest; touching {hit}')
        ubolts = [b.name for b in bpy.data.objects if b.name.startswith('Bolt_UBolt')
                  and any(T.overlaps(a, b)[0] for a in mine_meshes(o.name))]
        say(not ubolts, f'{o.name} clear of the U-bolts {ubolts}')
        spring = T.bvh(O('Part_Susp_LeafSpring_' + c))[0]
        say(not T.bvh(o)[0].overlap(spring), f'{o.name} (eyes included) clear of its leaf spring')
        hit = wheel_clashes(mine_meshes(o.name), c)
        say(not hit, f'{o.name} clear of tyre and rim over travel{" and lock" if c[0] == "F" else ""}: {len(hit)} poses {hit[:3]}')


def rear_ubolts():
    """The wheel at full droop against the U-bolts, which stay on the spring."""
    for c in ('RL', 'RR'):
        bolts = [O(f'Bolt_UBolt_Leaf_{c}_{i:02d}') for i in (1, 2)]
        hit = wheel_clashes(bolts, c)
        say(not hit, f'rear U-bolts {c} clear of tyre and rim over travel: {hit[:4]}')


def steering():
    link, box, axle = O('Part_Susp_DragLink'), O('Part_Susp_SteeringBox'), O('Part_Axle_Front')
    say(min((T.world(link) @ v.co).x for v in link.data.vertices) > .3, 'drag link on +X')
    hit = wheel_clashes(mine_meshes(link.name), 'FR')
    say(not hit, f'drag link clear of FR tyre and rim at any lock to 0.60 and travel: {len(hit)} of {25 * 11 * 2} {hit[:4]}')
    hit = wheel_clashes(mine_meshes(box.name), 'FR')
    say(not hit, f'steering box clear of FR tyre and rim: {len(hit)} poses')

    def is_arm(a, b, m):
        return a.x > .44 and b.x < .57 and a.y < S.LINK_R.y and b.y < -1.13 and a.z > .39 and b.z < .46
    arm = shells(axle, is_arm)
    rest = shells(axle, lambda a, b, m: not is_arm(a, b, m))
    lt = T.bvh(link)[0]
    say(arm is not None and bool(arm.overlap(lt)) and bool(arm.overlap(rest)),
        'a steering arm joins the drag link rear joint to the knuckle')
    hit = []
    for w in ('Part_Wheel_Tire_FR', 'Part_Wheel_Rim_FR'):
        for a in LOCK:
            for dz in TRAVEL:
                P = posed(O(w), a, dz)
                t = BVHTree.FromPolygons([P @ v.co - Vector((0, 0, dz)) for v in O(w).data.vertices],
                                         [p.vertices[:] for p in O(w).data.polygons])  # arm and wheel travel together
                if arm.overlap(t):
                    hit.append((round(a, 2), dz))
    say(not hit, f'steering arm clear of the FR wheel at any lock: {hit[:4]}')
    for n in ('Part_Susp_LeafSpring_FR', 'Part_Frame_Ladder'):
        say(not T.overlaps(link, O(n))[0], f'drag link clear of {n}')
    say(not T.overlaps(box, O('Part_Susp_LeafSpring_FR'))[0], 'steering box clear of LeafSpring_FR')
    k, b = T.overlaps(box, O('Part_Frame_Ladder'))
    say(k <= 8 and (not b or (b[0][1] < .40 and b[2][0] > .59)),
        f'steering box meets the ladder only on its mounting face ({k} pairs, x {b and b[0]}, z {b and b[2]})')
    tie = O('Part_Susp_TieRod')
    hit = [dz for dz in TRAVEL if T.overlaps(tie, link, Ma=Matrix.Translation((0, 0, dz)) @ T.world(tie))[0]]
    hit += [dz for dz in TRAVEL if rest.overlap(BVHTree.FromPolygons(
        [T.world(link) @ v.co - Vector((0, 0, dz)) for v in link.data.vertices], [p.vertices[:] for p in link.data.polygons]))]
    say(not hit, f'drag link clear of the tie rod and of the axle apart from its arm over travel: {sorted(set(hit))}')


def band_x(o, y0, y1):
    """Greatest |x| of the surface of `o` between two planes across the van."""
    M = T.world(o)
    V = [M @ v.co for v in o.data.vertices]
    best = 0
    for p in o.data.polygons:
        poly = [V[i] for i in p.vertices]
        for lim, sg in ((y0, 1), (y1, -1)):
            out = []
            for a, b in zip(poly, poly[1:] + poly[:1]):
                da, db = sg * (a.y - lim), sg * (b.y - lim)
                if da >= 0:
                    out.append(a)
                if da * db < 0:
                    out.append(a.lerp(b, da / (da - db)))
            poly = out
        best = max([best] + [abs(q.x) for q in poly])
    return best


def colliders_and_meshes():
    col = bpy.data.collections['01_Frame_Suspension'].all_objects
    parts = [o for o in col if o.type == 'MESH' and o.name.startswith('Part_') and not o.name.startswith('Part_Wheel')]
    bad = []
    for o in parts:
        cs = [c for c in o.children if c.name.startswith('Col_')]
        if len(cs) != 1 or cs[0].name != 'Col_' + o.name[5:]:
            bad.append((o.name, 'no single Col_'))
            continue
        c = cs[0]
        a = S.bounds(T.world(o) @ v.co for v in o.data.vertices)
        b = S.bounds(T.world(c) @ v.co for v in c.data.vertices)
        d = max(abs(a[i][k] - b[i][k]) for i in (0, 1) for k in range(3))
        used = {i for p in c.data.polygons for i in p.vertices}
        if not (c.matrix_basis.is_identity and c.matrix_parent_inverse.is_identity and c.data.name.startswith(c.name)
                and len(used) == len(c.data.vertices) and d < .003):
            bad.append((o.name, f'{d * 1000:.1f} mm off', len(c.data.vertices) - len(used)))
    say(not bad, f'{len(parts)} chassis parts have a sized Col_ (identity, no loose verts); bad {bad}')
    bad = {}
    own = [b for o in parts for s in o.children if s.name.startswith('Socket') for b in s.children
           if b.data.name == b.name]  # the shared fastener library meshes are s6's and unchanged
    for o in parts + own:
        h = T.mesh_health(o)
        d = {k: h[k] for k in ('ngon', 'loose', 'nonman', 'zero', 'inverted') if h[k]}
        if d or not h['uv'] or not o.data.name.startswith(('Part_', 'Bolt_', 'U_Bolt')):
            bad[o.name] = d
    say(not bad, f'chassis meshes: no ngons, loose, non-manifold, zero or inside-out; bad {dict(list(bad.items())[:6])}')
    x = band_x(O('Part_Frame_Ladder'), .98, 1.06)
    say(x <= .59, f'ladder within |x| {x:.3f} (<= .59) at y .98..1.06')


def anchors():
    def at(name, parent, p, tol=.001):
        a = bpy.data.objects.get(name)
        d = None if a is None else (T.world(a).translation - Vector(p)).length
        say(a is not None and a.parent is not None and a.parent.name == parent and d <= tol,
            f'{name} on {parent}, {"missing" if a is None else f"{d * 1000:.1f} mm from " + str(tuple(round(v, 3) for v in p))}')

    for end, c, plan in (('Front', 'F', (.110, -.904, .388)), ('Rear', 'R', (.060, .905, .390))):
        axle, name = 'Part_Axle_' + end, f'Anchor_Yoke_{end}Axle'
        ps = [T.world(O(f'Socket_Bolt_M10_Diff{c}Pinion_0{i}')).translation for i in range(1, 5)]
        mean = sum(ps, Vector()) / 4
        at(name, axle, mean)
        say((mean - Vector(plan)).length < .004, f'{name} {tuple(round(v, 4) for v in mean)} matches the plan {plan}')
    for c, sx in S.SIDE.items():
        axle = 'Part_Axle_' + ('Front' if c[0] == 'F' else 'Rear')
        y = -1.15 if c[0] == 'F' else 1.15
        lo, up = sorted(((a + b) / 2 for a, b in S.shell_boxes(O('Part_Susp_Shock_' + c), 'MAT_UAZ_Bushing_Rubber')),
                        key=lambda p: p.z)
        at(f'Anchor_Shock_{c}_Top', 'Part_Frame_Ladder', up)
        at(f'Anchor_Shock_{c}_Bot', axle, lo)
        eyes = sorted(((a + b) / 2 for a, b in S.shell_boxes(O('Part_Susp_LeafSpring_' + c), 'MAT_UAZ_Bushing_Rubber')),
                      key=lambda p: p.y)
        say(len(eyes) == 2, f'leaf spring {c} has 2 eyes ({len(eyes)})')
        at(f'Anchor_Spring_{c}_Front', 'Part_Frame_Ladder', eyes[0])
        at(f'Anchor_Spring_{c}_Rear', 'Part_Frame_Ladder', eyes[-1])
        for name in (f'Anchor_Spring_{c}_Axle', f'Anchor_Jack_{c}'):
            a = bpy.data.objects.get(name)
            p = T.world(a).translation if a else None
            jack = name.startswith('Anchor_Jack')
            say(a is not None and a.parent.name == axle and abs(p.y - y) < 1e-4 and p.x * sx > 0
                and (not jack or abs(abs(p.x) - .519) < 1e-4) and .2 < p.z < .5,
                f'{name} on {axle} at {a and tuple(round(v, 3) for v in p)}')


def triangles():
    col = bpy.data.collections['01_Frame_Suspension'].all_objects
    n = sum(T.tris(o) for o in col if o.type == 'MESH' and not o.name.startswith('Col_')
            and not o.name.startswith(('Part_Wheel', 'Bolt_M14')) and 'Spare' not in o.name)
    say(n <= 40500, f'module 01 without wheels {n} / 40500 triangles')
    if 'Part_Wheel_Tire_Spare' in bpy.data.objects:  # s1 has run: the module total counts
        total = T.tri_report()['01'][0]
        say(total <= 75000, f'module 01 total {total} / 75000 triangles')


def run():
    bpy.context.view_layer.update()
    bolts_and_holes()
    rear_shocks()
    shocks()
    steering()
    rear_ubolts()
    colliders_and_meshes()
    anchors()
    triangles()
