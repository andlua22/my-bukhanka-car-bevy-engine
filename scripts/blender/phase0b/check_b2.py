"""Acceptance of b2_doors: trim cards, drop glass over its whole travel, window cranks, door swing."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

from uaz_contours import DOOR_GLASS, DOOR_VENT_Y
from uaz_tools import mesh_health, overlaps, tris, world

DOORS = {'Door_FL': 1.22, 'Door_FR': -1.22, 'CargoDoor_R': 1.40, 'RearDoor_L': 1.85, 'RearDoor_R': -1.85}  # assets.rs, about Z
CAB = {'FL': -1, 'FR': 1}
BLK = 'MAT_Body_BlackTrim'
W_Y1, W_Z0, W_Z1 = DOOR_GLASS[1][0], DOOR_GLASS[0][1], DOOR_GLASS[2][1]
AROUND = ('Part_Body_MainShell', 'Part_Body_Seat_Driver', 'Part_Body_Seat_Passenger', 'Part_Body_Seat_RearBench_L',
          'Part_Body_Seat_RearBench_R', 'Part_Body_SteeringWheel', 'Part_Body_SteeringColumn', 'Part_Body_Dashboard',
          'Part_Body_EngineDoghouse', 'Part_Body_RadiatorShroud', 'Part_Body_FoldingTable', 'Part_Lever_Handbrake')


def line(ok, t):
    print('PASS' if ok else 'FAIL', t)


def tree(o, M, keep=lambda mat: True):
    """BVH of the faces of `o` whose material name passes `keep`, placed by M."""
    mats = [m.name for m in o.data.materials] or ['']
    return BVHTree.FromPolygons([M @ v.co for v in o.data.vertices],
                                [p.vertices[:] for p in o.data.polygons if keep(mats[p.material_index])])


def samples(o, M):
    """Vertices, edge midpoints and face centres."""
    v = [M @ q.co for q in o.data.vertices]
    out = list(v)
    out += [(v[a] + v[b]) / 2 for a, b in (e.vertices for e in o.data.edges)]
    out += [M @ p.center for p in o.data.polygons]
    return out


def rim(o, M):
    """Points on the open border of the pane."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    pts = []
    for e in bm.edges:
        if len(e.link_faces) == 1:
            a, b = (M @ v.co for v in e.verts)
            pts += [a.lerp(b, f) for f in (0, .25, .5, .75)]
    bm.free()
    return pts


def travel(k):
    """(glass, closed matrix, travel vector) of a cab door."""
    g, a = bpy.data.objects['Part_Door_Glass_' + k], bpy.data.objects['Anchor_GlassDown_' + k]
    return g, world(g), world(a).translation - world(g).translation


def outward(T, sg, y, z, inside=False):
    """First hit of a ray along X at (y, z) through the door at side `sg`, from outside or from the cab."""
    return T.ray_cast(Vector((sg * (.3 if inside else 2.0), y, z)), Vector((sg if inside else -sg, 0, 0)), 1.5)


def edge(D, G, sg, at, a, b, inside):
    """Where going from a (clear glass) to b (frame) the door comes in front of the glass."""
    for _ in range(16):
        m = (a + b) / 2
        d, g = outward(D, sg, *at(m), inside), outward(G[0] if at(m)[0] > DOOR_VENT_Y else G[1], sg, *at(m), inside)
        covered = d[0] is not None and (g[0] is None or d[3] < g[3])
        a, b = (a, m) if covered else (m, b)
    return b


def window(k, sg, door, g, M, d):
    """The raised window from both sides: rubber width, no gap round the pane, pane behind the divider on the way down."""
    D = tree(door, world(door), lambda m: m != 'MAT_Body_Glass')
    G = tree(g, M)
    V = tree(door, world(door), lambda m: m == 'MAT_Body_Glass')     # the fixed vent pane
    for inside in (False, True):
        top, bot = [], []
        for y in (-1.33, -1.30, -1.18, -1.07, -.98):        # two over the vent pane, three over the drop pane
            top.append(W_Z1 - edge(D, (G, V), sg, lambda z: (y, z), 1.70, W_Z1 - .001, inside))
            bot.append(edge(D, (G, V), sg, lambda z: (y, z), 1.45, W_Z0 + .001, inside) - W_Z0)
        rear = W_Y1 - edge(D, (G, V), sg, lambda y: (y, 1.57), -1.0, W_Y1 - .001, inside)
        lo, hi = (.015, .021) if inside else (.013, .019)      # Phase 0A measures 18..20.6 inside, 14.3..17.6 outside
        ok = all(lo < w < hi for w in (*top, *bot, rear)) and all(
            max(l) - min(l) < .004 and max(l[2:]) - min(l[2:]) < .0015 for l in (top, bot))
        mm = lambda l: ' '.join(f'{w * 1000:.1f}' for w in l)
        line(ok, f'glass {k}: rubber seen from {"inside" if inside else "outside"} is even, mm: top {mm(top)}, '
             f'bottom {mm(bot)}, rear {mm([rear])}')
        gap = []
        for i in range(int((W_Y1 - DOOR_VENT_Y) / .004)):
            y = DOOR_VENT_Y + .011 + i * .004
            for j in range(int((W_Z1 - W_Z0) / .003)):
                z = W_Z0 + .001 + j * .003
                if y < W_Y1 - .002 and outward(D, sg, y, z, inside)[0] is None and outward(G, sg, y, z, inside)[0] is None:
                    gap.append((round(y, 3), round(z, 3)))
        line(not gap, f'glass {k}: raised, nothing to see through round the pane from {"inside" if inside else "outside"} '
             f'({len(gap)} open rays {gap[:3]})')

    bad, margin = [], 1.0
    for i in range(9):
        T = tree(g, Matrix.Translation(d * i / 8) @ M)
        for j in range(20):
            y = DOOR_VENT_Y - .0095 + j * .001
            for n in range(196):
                z = 1.374 + n * .002
                h = outward(T, sg, y, z)
                if h[0] is None:
                    continue
                f = outward(D, sg, y, z)
                c = -1.0 if f[0] is None else h[3] - f[3]
                margin = min(margin, c)
                if c < .0005:
                    bad.append((i, round(y, 4), round(z, 3)))
    line(not bad, f'glass {k}: 9 steps stay behind the face of the divider, by {margin * 1000:.1f} mm ({len(bad)} rays {bad[:3]})')

    mats = [m.name for m in g.data.materials]
    z = {m: [(M @ g.data.vertices[v].co).z for p in g.data.polygons if mats[p.material_index] == m for v in p.vertices]
         for m in mats}
    ok = BLK in z and len(z) == 2 and min(z[BLK]) > W_Z1 - .025 and max(z[BLK]) >= max(max(v) for v in z.values()) - 1e-4
    line(ok, f'glass {k}: black strip along the top of the pane, z {min(z.get(BLK, [0])):.3f}..{max(z.get(BLK, [0])):.3f}')


def glass():
    O = bpy.data.objects
    for k, sg in CAB.items():
        door = O['Part_Body_Door_' + k]
        g = O.get('Part_Door_Glass_' + k)
        a = O.get('Anchor_GlassDown_' + k)
        if not (g and a):
            line(False, f'Part_Door_Glass_{k} and its anchor exist')
            continue
        g, M, d = travel(k)
        line(g.parent == door and a.parent == g and abs(d.length - .36) < 1e-4 and d.z < -.35 and d.x * sg > 0,
             f'glass {k}: on its door, travel {d.length:.4f} m = ({d.x:+.4f}, {d.y:+.4f}, {d.z:+.4f})')
        solid = tree(door, world(door), lambda m: m != BLK)
        full = tree(door, world(door))
        worst, out_c, in_c, open_rays = 0, 1.0, 1.0, 0
        for i in range(9):
            X = Matrix.Translation(d * i / 8) @ M
            worst = max(worst, len(tree(g, X).overlap(solid)))
            for p in samples(g, X):
                if p.z > 1.355:     # still in the window opening
                    continue
                o, n = solid.ray_cast(p, Vector((sg, 0, 0)), .2), solid.ray_cast(p, Vector((-sg, 0, 0)), .2)
                if o[0] is None or n[0] is None:
                    # just under the sill the slot and the reveal are above the point; the rubber closes them
                    o, n = full.ray_cast(p, Vector((sg, 0, 0)), .2), full.ray_cast(p, Vector((-sg, 0, 0)), .2)
                    open_rays += o[0] is None or n[0] is None
                    continue
                out_c, in_c = min(out_c, o[3]), min(in_c, n[3])
        line(worst == 0, f'glass {k}: 9 steps cut no skin, inner sheet, card or reveal ({worst} pairs)')
        line(open_rays == 0, f'glass {k}: below the sill both skins cover it at every step ({open_rays} open rays); '
             f'clearance to the outer skin {out_c * 1000:.1f} mm, to the inner sheet {in_c * 1000:.1f} mm')

        X = Matrix.Translation(d) @ M
        seen = 0
        for p in samples(g, X):
            if p.z > W_Z0 + .008:       # above the sill rubber's edge the top of the pane may show
                continue
            for x, s in ((sg * 2.0, -sg), (sg * .3, sg)):   # from outside, from inside
                h = full.ray_cast(Vector((x, p.y, p.z)), Vector((s, 0, 0)))
                seen += h[0] is None or (h[0].x - p.x) * s > 0
        top = max(p.z for p in samples(g, X))
        show = top - (W_Z0 + .018)
        line(seen == 0 and show < .027, f'glass {k}: lowered it is inside the door but for the top edge ({seen} rays reach it '
             f'below the sill, {show * 1000:.0f} mm stand above the sill rubber)')

        bare = []
        for p in rim(g, M):
            nrm = Vector((sg, 0, .09)).normalized()
            h = full.ray_cast(p + nrm * .12, -nrm, .16)
            if h[0] is None:
                bare.append(tuple(round(c, 3) for c in p))
        line(not bare, f'glass {k}: raised, the rubber covers the whole edge (bare points {len(bare)} {bare[:3]})')
        window(k, sg, door, g, M, travel(k)[2])
        h = mesh_health(g)
        line(not (h['ngon'] or h['loose'] or h['nonman'] or h['zero']) and h['uv'], f'{g.name} {h}')


def cranks():
    O = bpy.data.objects
    for n, k, sg in (('L', 'FR', 1), ('R', 'FL', -1)):
        c, d = O['Part_Door_WindowCrank_' + n], O['Part_Body_Door_' + k]
        M = world(c)
        p = M.translation
        h = tree(d, world(d)).ray_cast(p - Vector((sg * .02, 0, 0)), Vector((sg, 0, 0)), .06)
        gap = (h[0].x - p.x) * sg if h[0] else 1
        line(c.parent == d and 0 <= gap < .002, f'{c.name} on the card of {d.name}: {gap * 1000:.1f} mm in front of its face')
        poses = [M @ Matrix.Rotation(math.radians(15 * i), 4, 'X') for i in range(24)]
        hits = max(overlaps(c, d, Ma=X)[0] for X in poses)
        seat = max(overlaps(c, O[s], Ma=X)[0] for X in poses for s in ('Part_Body_Seat_Driver', 'Part_Body_Seat_Passenger'))
        line(hits == 0, f'{c.name}: a full turn cuts neither card nor armrest ({hits} pairs)')
        line(seat == 0, f'{c.name}: a full turn clears the front seats ({seat} pairs)')


def swing():
    O = bpy.data.objects
    others = [O[n] for n in AROUND if n in O]
    for k, a in DOORS.items():
        o = O['Part_Body_' + k]
        pivot = world(o).translation
        moving = [(o, [Matrix()])]
        for c in o.children:
            if c.name.startswith('Part_Door_WindowCrank'):
                moving.append((c, [Matrix()]))
            elif c.name.startswith('Part_Door_Glass'):
                d = travel(c.name[-2:])[2]
                moving.append((c, [Matrix.Translation(d * f) for f in (0, .5, 1)]))
        rest = others + [O['Part_Body_' + q] for q in DOORS if q != k]
        bad = {}
        for i in range(41):
            R = Matrix.Translation(pivot) @ Matrix.Rotation(a * i / 40, 4, 'Z') @ Matrix.Translation(-pivot)
            for m, offs in moving:
                for off in offs:
                    for q in rest:
                        n = overlaps(m, q, Ma=R @ off @ world(m))[0]
                        if n:
                            bad.setdefault((m.name, q.name), []).append(round(a * i / 40, 2))
        show = {f'{x} x {y}': (v[0], v[-1]) for (x, y), v in bad.items()}
        line(not bad, f'{k} swings {a:+.2f} rad clear of shell, seats, wheel, dash and the closed doors {show}')


def run():
    O = bpy.data.objects
    for k in DOORS:
        o = O['Part_Body_' + k]
        h = mesh_health(o)
        line(not (h['ngon'] or h['loose'] or h['nonman'] or h['zero'] or h['inverted']) and h['uv'], f'{o.name} {h}')
        line('MAT_Body_DoorCard' in [m.name for m in o.data.materials], f'{o.name} carries a trim card')
    n = sum(tris(O[x]) for x in [*('Part_Body_' + k for k in DOORS), 'Part_Door_Glass_FL', 'Part_Door_Glass_FR'] if x in O)
    line(n <= 6430, f'five doors, glass and cards: {n} triangles of 6430')
    glass()
    cranks()
    swing()
