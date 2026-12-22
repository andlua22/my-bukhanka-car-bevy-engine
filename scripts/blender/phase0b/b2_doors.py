"""0B.6: trim cards on the five doors, drop glass in the two cab doors, window cranks on the new cards.

The Phase 0A leaves are edited, not rebuilt: the outer skin, hinges, handles and seam rings stay vertex for vertex.
Cab doors: inner sheet, window reveal, rubber and glass are made anew around a slot in the sill, the lower half is
6 mm thicker where the glass runs, and the card carries an armrest, a pull handle and a latch knob."""
import math

import bpy
from mathutils import Matrix, Vector

from common import collider
from uaz_contours import DOOR_GLASS, DOOR_VENT_Y
from uaz_body import Mesh, N, S, rounded, s_of_x, s_of_y, smooth, triangulate
from uaz_tools import anchor, new_part, world

K, BLK, GL, GREY = 'MAT_Body_KhakiGreen', 'MAT_Body_BlackTrim', 'MAT_Body_Glass', 'MAT_Body_DashGrey'
HARD, CARD = 'MAT_Body_Hardboard', 'MAT_Body_DoorCard'

# ------------------------------------------------------------------ measures
D = .0425                   # leaf thickness of Phase 0A
D_GLASS = .048              # inner sheet where the drop glass runs
TUB_X = .921                # front wheel tub (a3_doors)
BOARD = .0045               # cab card thickness
PLATE = .046                # face depth of the plain cards; the shell's rubber starts at .048
TRAVEL, TILT = .36, .040    # the glass goes down TRAVEL and TILT of it is outwards, after the lower body's swell
SLOT = .012                 # depth of the gap in the sill reveal
W_Y0, W_Y1, W_Z0, W_Z1 = DOOR_GLASS[0][0], DOOR_GLASS[1][0], DOOR_GLASS[0][1], DOOR_GLASS[2][1]
PANE_Y = (DOOR_VENT_Y + .005, W_Y1 - .012)
PANE_Z = (W_Z0 + .012, W_Z1 - .015)         # raised, the top edge sits under the rubber; lowered, 24 mm show above the sill's
EDGE = .003                                 # black strip along the top of the drop pane, hidden under the rubber when raised
LIP = .018                                  # how far the rubber reaches into the window, all round
SEAL = [(-.0055, -.0015), (.0045, .0048), (.0195, -.0075)]     # outer rubber of Phase 0A (a3_doors)
CARD_CAB = [(-1.700, .915), (-.893, .915), (-.893, 1.240), (-1.640, 1.240), (-1.695, 1.100)]
CRANK_YZ = (-1.428, 1.115)
ROSETTE = .0030              # how far the crank's rosette stands off the middle of its patch of card


def card_material():
    m = bpy.data.materials.get(CARD)
    if m is None:
        m = bpy.data.materials.new(CARD)
        m.use_nodes = True
        b = next(n for n in m.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
        b.inputs['Base Color'].default_value = (.016, .017, .019, 1)
        b.inputs['Roughness'].default_value = .62
        m.diffuse_color = (.016, .017, .019, 1)


# ------------------------------------------------------------------ the surface
def foot(p, rear=False):
    """(s, z, depth) of a point near the skin of a door."""
    q, sg = Vector(p), 1 if p.x > 0 else -1
    for _ in range(8):
        s = sg * (s_of_x(q.x, q.z, True) if rear else s_of_y(q.y, q.z))
        n = N(s, q.z)
        d = (S(s, q.z) - p).dot(n)
        q = p + n * d
    return s, q.z, d


def inward(s, z, d):
    return S(s, z) - N(s, z) * d


def dep_cab(s, z):
    """Inner sheet of a cab door: the Phase 0A function (step tray, wheel tub) plus the swell for the glass."""
    p = S(s, z)
    d = D - .010 * (1 - smooth(.74, .80, z))
    room = max(.005, min(d, abs(p.x) - TUB_X - .0080))
    t = (1 - smooth(.868, .892, z)) * smooth(-1.668, -1.640, p.y) * max(smooth(.735, .765, z), smooth(-1.47, -1.43, p.y))
    d -= (d - room) * t
    return d + (D_GLASS - D) * smooth(-1.340, -1.275, p.y) * (1 - smooth(-.905, -.868, p.y)) * smooth(.955, 1.005, z)


def lift(y):
    """Depth of the raised pane: the body twists, so it sits deeper at the back than at the divider."""
    return .0053 + .026 * (y + 1.082)


# ------------------------------------------------------------------ mesh helpers
def ccw(l):
    a = sum(l[i - 1][0] * l[i][1] - l[i][0] * l[i - 1][1] for i in range(len(l)))
    return list(l) if a > 0 else list(l)[::-1]


def yz_loop(sg, poly, r, seg=3, edge=.09):
    return ccw([Vector((sg * s_of_y(p.x, p.y), p.y)) for p in rounded(poly, r, seg, edge)])


def read(o):
    """The mesh of `o` as a uaz_body.Mesh in world space, corner normals kept."""
    M, me = world(o), o.data
    R = M.to_3x3()
    m = Mesh()
    for v in me.vertices:
        m.vert(M @ v.co)
    uv = me.uv_layers['UVMap'].data
    cn = [(R @ Vector(c.vector)).normalized() for c in me.corner_normals]
    for p in me.polygons:
        m.f.append(list(p.vertices))
        m.m.append(me.materials[p.material_index].name)
        m.uv.append([tuple(uv[i].uv) for i in p.loop_indices])
        m.fn.append([cn[i] for i in p.loop_indices])
    return m


def drop(m, pred):
    keep = [i for i in range(len(m.f)) if not pred(i)]
    m.f, m.m, m.uv, m.fn = ([l[i] for i in keep] for l in (m.f, m.m, m.uv, m.fn))


def boundary(m):
    """Open loops of the mesh as lists of vertex indices."""
    n = {}
    for f in m.f:
        for a, b in zip(f, f[1:] + f[:1]):
            n[frozenset((a, b))] = n.get(frozenset((a, b)), 0) + 1
    nb = {}
    for e, c in n.items():
        if c == 1:
            a, b = e
            nb.setdefault(a, []).append(b)
            nb.setdefault(b, []).append(a)
    loops, seen = [], set()
    for v0 in nb:
        if v0 in seen:
            continue
        loop, prev, v = [], None, v0
        while v not in seen:
            seen.add(v)
            loop.append(v)
            nxt = [w for w in nb[v] if w != prev and w not in seen]
            if not nxt:
                break
            prev, v = v, nxt[0]
        loops.append(loop)
    return loops


def sheet(m, outer, holes, pts, dep, mat, known=None, clear=.012, out=False, rows=()):
    """Fill loops of (s, z) at depth dep(s, z); `known` maps loop points to existing vertices.

    rows: heights that get an edge along the whole row, so no long diagonal cuts across the wheel tub."""
    P, T = triangulate(outer, holes, pts, clear, rows)
    known = known or {}
    v = [known.get((round(p.x, 4), round(p.y, 4))) for p in P]
    v = [m.vert(inward(p.x, p.y, dep(p.x, p.y))) if i is None else i for p, i in zip(P, v)]
    for t in T:
        t = t if out else (t[0], t[2], t[1])
        m.face([v[i] for i in t], mat, [tuple(P[i]) for i in t])


def wall(m, loop, da, db, mat, skip=()):
    """Quads along a loop from depth da to depth db; skip: indices of the segments to leave open.

    Vertices of a fully skipped stretch stay unused; Mesh.write() deletes them."""
    n, L = len(loop), 0
    a = [m.vert(inward(p[0], p[1], da(p[0], p[1]))) for p in loop]
    b = [m.vert(inward(p[0], p[1], db(p[0], p[1]))) for p in loop]
    for i in range(n):
        j = (i + 1) % n
        e, w = (m.v[a[j]] - m.v[a[i]]).length, (m.v[a[i]] - m.v[b[i]]).length
        if i not in skip:
            m.face([a[i], b[i], b[j], a[j]], mat, [(L, 0), (L, w), (L + e, w), (L + e, 0)])
        L += e


def button(m, s, z, d):
    """Low four-sided fastener on a card whose face is at depth d."""
    n, p = -N(s, z), inward(s, z, d)
    a = n.orthogonal().normalized()
    b = n.cross(a)
    v = [m.vert(p + u * .009) for u in (a, b, -a, -b)]
    top = m.vert(p + n * .0045)
    for i in range(4):
        m.face([v[i], v[(i + 1) % 4], top], BLK)


def solid(m, rings, mat):
    """Closed solid through equally long vertex rings, capped with quads and triangles."""
    st = len(m.f)
    k = len(rings[0])
    for a, b in zip(rings, rings[1:]):
        for i in range(k):
            j = (i + 1) % k
            m.face([a[i], a[j], b[j], b[i]], mat)
    m.fan(rings[0][::-1], mat)
    m.fan(rings[-1], mat)
    vol = sum(m.v[f[0]].dot(m.v[f[i]].cross(m.v[f[i + 1]])) for f in m.f[st:] for i in range(1, len(f) - 1))
    if vol < 0:
        for i in range(st, len(m.f)):
            m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]


# ------------------------------------------------------------------ cab doors
def rubber(m, win):
    """Outer and inner lip with the glass between them.

    The vent side keeps the Phase 0A ring. Behind the divider the edge of the outer lip stays just outside the sliding
    pane, which sits less deep there than the old single sheet did."""
    loop = []
    for a, b in zip(win, win[1:] + win[:1]):     # the lip changes behind the divider: points on both sides of it
        ya, yb = S(*a).y, S(*b).y
        cut = [(y - ya) / (yb - ya) for y in (DOOR_VENT_Y - .008, DOOR_VENT_Y + .004) if (ya - y) * (yb - y) < -1e-4]
        loop += [a, *(a.lerp(b, f) for f in sorted(cut))]
    win = loop
    P = [S(p[0], p[1]) for p in win]
    n = len(P)
    fr = []
    for i, p in enumerate(win):
        t = (P[(i + 1) % n] - P[i - 1]).normalized()
        nn = N(p[0], p[1])
        fr.append((nn.cross(t).normalized(), nn))        # into the window: the loop is ccw

    def outer(y):
        return SEAL if y < DOOR_VENT_Y else [*SEAL[:2], (LIP, -max(.0015, min(.0075, lift(y) - .0008)))]
    for prof in (outer, lambda y: [(-.0035, -.0115), (LIP, -.0115), (LIP * .55, -.0155)]):
        rings = [[m.vert(P[i] + fr[i][0] * a + fr[i][1] * c) for a, c in prof(P[i].y)] for i in range(n)]
        for i in range(n):
            a, b = rings[i], rings[(i + 1) % n]
            for j in range(3):
                k = (j + 1) % 3
                m.face([a[j], a[k], b[k], b[j]], BLK)
        st = len(m.f) - 3 * n
        vol = sum(m.v[f[0]].dot(m.v[f[i]].cross(m.v[f[i + 1]])) for f in m.f[st:] for i in range(1, len(f) - 1))
        if vol < 0:
            for i in range(st, len(m.f)):
                m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]


def divider(m, sg):
    """The fixed bar between the vent pane and the drop glass (a3_doors).

    Cut finer and a hair prouder than in 0A: the sliding pane runs less than 2 mm behind its face."""
    zs = [1.372 + (1.769 - 1.372) * i / 8 for i in range(9)]
    loop = [Vector((sg * s_of_y(DOOR_VENT_Y, z), z)) for z in zs]
    m.strip(loop, [(-.010, -.011), (.010, -.011), (.010, .0007), (-.010, .0007)], BLK, closed=False)


def pane(m, sg, y0, y1, z0, z1, r, depth):
    """The drop pane: one sheet, its top EDGE black."""
    poly = [(y0, z0), (y1, z0), (y1, z1), (y0, z1)]
    loop = yz_loop(sg, poly, r, 4, .10)
    zc = z1 - EDGE
    low, top, cut = [], [], []
    for a, b in zip(loop, loop[1:] + loop[:1]):
        (low if a.y < zc else top).append(a)
        if (a.y - zc) * (b.y - zc) < 0:
            c = a.lerp(b, (zc - a.y) / (b.y - a.y))
            low.append(c)
            top.append(c)
            cut.append(c)
    a, b = cut
    mid = [a.lerp(b, i / 4) for i in (1, 2, 3)]      # both halves share these; write() welds them
    for half in (low, top):
        i = next(i for i in range(len(half)) if {tuple(half[i - 1]), tuple(half[i])} == {tuple(a), tuple(b)})
        half[i:i] = mid if tuple(half[i - 1]) == tuple(a) else mid[::-1]
    pts = [(sg * s_of_y(y0 + (y1 - y0) * i / 3, z), z) for i in (1, 2) for z in (z0 + (z1 - z0) * j / 4 for j in (1, 2, 3))]
    sheet(m, low, [], pts, lambda s, z: depth(S(s, z).y), GL, clear=.03, out=True)
    sheet(m, top, [], [], lambda s, z: depth(S(s, z).y), BLK, clear=.03, out=True)


def vent(m, sg):
    y1 = DOOR_VENT_Y - .004
    poly = [Vector((W_Y0 + .016, W_Z0 + .012)), Vector((y1, W_Z0 + .012)), Vector((y1, W_Z1 - .012)), Vector((-1.370, W_Z1 - .012))]
    loop = yz_loop(sg, poly, [.048, 0, 0, .048], 4, .10)
    sheet(m, loop, [], [(sg * s_of_y(-1.34, 1.57), 1.57)], lambda s, z: .0043, GL, clear=.03, out=True)


def fittings(m, sg, face):
    """Armrest, pull handle and latch knob. face(s, z): depth of the card."""
    at = lambda y, z, w: inward(sg * s_of_y(y, z), z, face(sg * s_of_y(y, z), z) + w)
    # armrest: a padded bar that fades into the card at both ends
    prof = [(-.022, -.002), (-.019, .026), (-.006, .037), (.010, .037), (.021, .026), (.023, -.002)]
    rings = [[m.vert(at(y, 1.045 + u * (.6 + .4 * k), w * k)) for u, w in prof]
             for y, k in ((-1.285, .15), (-1.255, 1), (-1.140, 1), (-1.010, 1), (-.975, .15))]
    solid(m, rings, BLK)
    # pull handle: a bent bar standing off the card
    path = [at(-1.245, 1.165, -.003), at(-1.225, 1.168, .030), at(-1.085, 1.172, .030), at(-1.065, 1.170, -.003)]
    m.tube(path, .0085, BLK, 6)
    # latch knob near the outer handle
    s = sg * s_of_y(-.935, 1.200)
    M = Matrix.Translation(inward(s, 1.200, face(s, 1.200))) @ (-N(s, 1.200)).to_track_quat('Z', 'Y').to_matrix().to_4x4()
    m.revolve([(0, 0), (.0055, 0), (.0055, .012), (.0135, .016), (.0125, .026), (0, .029)], BLK, M, 8)


def card_x(sg, y, z):
    """x of the card face of a cab door."""
    s = sg * s_of_y(y, z)
    for _ in range(4):
        p = inward(s, z, dep_cab(s, z) + BOARD)
        s += sg * (y - p.y)
    return p.x


def rosette(m, sg):
    """A flat disc for the crank boss: the card itself is curved."""
    y, z = CRANK_YZ
    x = card_x(sg, y, z)
    M = Matrix.Translation((x + sg * .0030, y, z)) @ Vector((-sg, 0, 0)).to_track_quat('Z', 'Y').to_matrix().to_4x4()
    m.revolve([(.024, 0), (.022, .0030 + ROSETTE), (0, .0030 + ROSETTE)], BLK, M, 10)


def cab(sg):
    door = bpy.data.objects['Part_Body_Door_FR' if sg > 0 else 'Part_Body_Door_FL']
    m = read(door)

    def gone(i):
        if m.m[i] in (GL, GREY):
            return True
        return m.m[i] == BLK
    drop(m, gone)
    loops = boundary(m)
    sz = [[foot(m.v[i]) for i in l] for l in loops]
    iw = next(k for k, l in enumerate(sz) if all(abs(d) < .002 and z > 1.3 for _, z, d in l))
    ir = next(k for k, l in enumerate(sz) if k != iw and min(z for _, z, _ in l) < .9 and all(d > .004 for _, _, d in l))
    assert len(loops) == 2, [len(l) for l in loops]
    rim = [Vector((s, z)) for s, z, _ in sz[ir]]
    known = {(round(p.x, 4), round(p.y, 4)): i for p, i in zip(rim, loops[ir])}
    win = ccw([Vector((s, z)) for s, z, _ in sz[iw]])
    card = yz_loop(sg, CARD_CAB, [.035, .035, .035, .035, 0], 3, .085)
    face = lambda s, z: dep_cab(s, z) + BOARD
    at = lambda y, z: (sg * s_of_y(y, z), z)

    # inner sheet around window and card
    pts = [at(y, z) for z in (.800, .868, .892) for y in (-1.668, -1.640, -1.590, -1.44, -1.20, -.96)]     # as in 0A
    pts += [at(y, z) for z in (.735, .765) for y in (-1.72, -1.668, -1.640, -1.50)]
    pts += [at(y, z) for z in (1.262, 1.290, 1.320) for y in (-1.55, -1.34, -1.275, -1.15, -.99, -.905, -.868)]
    pts += [at(-.868, z) for z in (.96, 1.005, 1.10, 1.20, 1.36, 1.55, 1.75)]
    sheet(m, rim, [win, card], pts, dep_cab, GREY, known, .014, rows=(.735, .765, .800, .868, .892))
    # the card: a board on the sheet
    wall(m, card, dep_cab, face, CARD)
    cpts = [at(y, z) for y in (-1.62, -1.48, -1.340, -1.305, -1.275, -1.18, -1.07, -.97, -.920)
            for z in (.955, .980, 1.005, 1.080, 1.160)]
    sheet(m, card, [], cpts, face, CARD, clear=.016)
    for y, z in ((-1.675, .940), (-1.30, .940), (-.918, .940), (-.918, 1.075), (-.918, 1.150), (-1.30, 1.222), (-1.615, 1.222), (-1.665, 1.085)):
        s = sg * s_of_y(y, z)
        button(m, s, z, face(s, z))
    fittings(m, sg, face)
    rosette(m, sg)

    # window reveal with a slot in the sill, rubber, divider and the fixed vent pane
    n = len(win)
    slot = {i for i in range(n) if all(win[k % n].y < 1.415 for k in (i, i + 1))
            and any(S(*win[k % n]).y > DOOR_VENT_Y for k in (i, i + 1))}
    cut = {(n - 2 - i) % n for i in slot}       # the same segments, counted along the reversed loop
    wall(m, win[::-1], lambda s, z: 0, dep_cab, GREY, skip=cut)
    wall(m, win[::-1], lambda s, z: SLOT, dep_cab, GREY, skip=set(range(n)) - cut)
    rubber(m, win)
    divider(m, sg)
    vent(m, sg)
    m.write(door, sharp_deg=38)
    glass(sg, door)
    crank(sg, door)


def glass(sg, door):
    suf = door.name[-2:]
    y0, y1 = PANE_Y
    z0, z1 = PANE_Z
    ym, zm = (y0 + y1) / 2, (z0 + z1) / 2
    origin = inward(sg * s_of_y(ym, zm), zm, lift(ym))
    o = new_part('Part_Door_Glass_' + suf, loc=origin)
    o.parent, o.matrix_parent_inverse = door, Matrix()
    o.matrix_basis = world(door).inverted() @ Matrix.Translation(origin)
    bpy.context.view_layer.update()
    m = Mesh()
    pane(m, sg, y0, y1, z0, z1, [0, .048, .048, 0], lift)
    m.write(o)
    bpy.context.view_layer.update()
    down = Vector((sg * TILT, 0, -math.sqrt(TRAVEL ** 2 - TILT ** 2)))
    anchor('Anchor_GlassDown_' + suf, o.name, origin + down)


def crank(sg, door):
    """Onto a rosette on the face of the card, moved along its own axis only."""
    c = bpy.data.objects['Part_Door_WindowCrank_' + ('L' if sg > 0 else 'R')]
    y, z = CRANK_YZ
    M = world(c)
    M.translation = Vector((card_x(sg, y, z) - sg * ROSETTE, y, z))
    c.matrix_parent_inverse = Matrix()
    c.matrix_basis = world(door).inverted() @ M


# ------------------------------------------------------------------ cargo and rear doors
def plain(name, poly, r, buttons, s_at, rear=False):
    """A flat dark card over the pressed field of the inner sheet; the fittings on the old field move onto it."""
    o = bpy.data.objects[name]
    m = read(o)
    loop = ccw([Vector((s_at(p.x, p.y), p.y)) for p in rounded(poly, r, 3, .11)])
    q = [v for v, _ in poly]
    lo, hi = min(q), max(q)
    z0, z1 = min(z for _, z in poly), max(z for _, z in poly)
    d = {i: foot(m.v[i], rear) for f, mt in zip(m.f, m.m) for i in f if mt in (GREY, HARD, K, BLK) and m.v[i].z < 1.25}
    # the pressed field, its walls and stamps disappear behind the card
    drop(m, lambda i: m.m[i] in (GREY, HARD) and all(j in d for j in m.f[i]) and any(.020 < d[j][2] < .0415 for j in m.f[i]))
    moved = set()
    if not rear:    # grab rail and latch lever: whole shells standing proud of the sheet
        root = {}

        def find(a):
            while root.setdefault(a, a) != a:
                root[a] = root[root[a]]
                a = root[a]
            return a
        for f in m.f:
            for i in f[1:]:
                root[find(i)] = find(f[0])
        shells = {}
        for f in m.f:
            shells.setdefault(find(f[0]), set()).update(f)
        for sh in shells.values():
            if all(i in d and d[i][2] > .020 for i in sh):
                for i in sh:
                    m.v[i] = m.v[i] - N(d[i][0], d[i][1]) * (PLATE - .036)
                moved |= sh
        assert moved, 'grab rail not found'
    across = [lo + (hi - lo) * f for f in (.25, .5, .75)]
    pts = [(s_at(a, z), z) for a in across for z in (z0 + (z1 - z0) * f for f in (.28, .55, .80))]
    face = lambda s, z: PLATE
    wall(m, loop, lambda s, z: D - .0008, face, CARD)
    sheet(m, loop, [], pts, face, CARD, clear=.02)
    for a, z in buttons:
        button(m, s_at(a, z), z, PLATE)
    m.write(o, sharp_deg=38)


def col(door, extra):
    """The old proxy plus what now stands proud of it."""
    c = bpy.data.objects['Col_' + door[5:]]
    M = world(c)
    pts = [M @ v.co for v in c.data.vertices]
    o = bpy.data.objects[door]
    pts += [world(o) @ v.co for v in o.data.vertices if extra(world(o) @ v.co)]
    collider(c.name, door, pts)


def run():
    card_material()
    for sg in (1, -1):
        cab(sg)
        col(f'Part_Body_Door_F{"R" if sg > 0 else "L"}', lambda p: .93 < p.z < 1.30 and -1.72 < p.y < -.87 and abs(p.x) < .93)

    z0, z1 = .537, 1.230
    ys = (-.306, .551)
    plain('Part_Body_CargoDoor_R', [(ys[0], z0), (ys[1], z0), (ys[1], z1), (ys[0], z1)], .035,
          [(y, z) for y in (-.275, .122, .520) for z in (.570, 1.197)] + [(-.275, .885), (.520, .885)],
          lambda y, z: -s_of_y(y, z))
    col('Part_Body_CargoDoor_R', lambda p: p.z < 1.30 and p.x > -.95)

    z0, z1 = .777, 1.230
    xs = (.042, .680)
    for sg, k in ((1, 'R'), (-1, 'L')):
        plain('Part_Body_RearDoor_' + k, [(xs[0], z0), (xs[1], z0), (xs[1], z1), (xs[0], z1)], .035,
              [(x, z) for x in (.072, .361, .650) for z in (.807, 1.200)],
              lambda x, z, sg=sg: sg * s_of_x(x, z, True), True)
        col('Part_Body_RearDoor_' + k, lambda p: p.z < 1.25 and p.y < 2.04)
