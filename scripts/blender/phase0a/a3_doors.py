"""0A.5 / 0A.7: the five doors. Hollow leaves cut from the body surface, hinge pins, handles, sockets, colliders."""
import bpy
import uaz_body
from uaz_contours import *
from uaz_tools import anchor, set_origin, world

K, BLK, CHR, GL = 'MAT_Body_KhakiGreen', 'MAT_Body_BlackTrim', 'MAT_Body_Chrome', 'MAT_Body_Glass'
HNG, GREY, CARD = 'MAT_Body_HingeDark', 'MAT_Body_DashGrey', 'MAT_Body_Hardboard'
D = .0425                       # leaf thickness; the shell's rubber starts at .048
Z_LV = [.66, .78, .91, 1.05, 1.205, 1.245, 1.275, 1.300, 1.325]
# seam edge of the leaf: (inset from the opening, depth). It narrows inwards so the inner rim clears the jamb when it swings
EDGE = [(GAP / 2 + .0022, 0), (GAP / 2, .0022), (.0090, None)]
SEAL = [(-.0055, -.0015), (.0045, .0048), (.0195, -.0075)]


# ------------------------------------------------------------------ loops
def ccw(l):
    a = sum(l[i - 1][0] * l[i][1] - l[i][0] * l[i - 1][1] for i in range(len(l)))
    return list(l) if a > 0 else list(l)[::-1]


def thin(loop, tol, belt=False):
    """Drop loop points that lie within `tol` of the 3D chord between the kept ones. belt: keep all points on the crease."""
    n = len(loop)
    P = [S(p[0], p[1]) for p in loop]
    hold = {i for i, p in enumerate(loop) if belt and 1.20 < p[1] < 1.42}
    turn = lambda i: (P[i] - P[i - 1]).normalized().dot((P[(i + 1) % n] - P[i]).normalized())
    k0 = min(range(n), key=turn)
    keep, i = [k0], 0
    while i < n:
        j = i + 1
        while j < n and (k0 + j) % n not in hold:
            a, b = P[(k0 + i) % n], P[(k0 + j + 1) % n]
            d = b - a
            if any((q - a - d * max(0, min(1, (q - a).dot(d) / d.length_squared))).length > tol
                   for q in (P[(k0 + k) % n] for k in range(i + 1, j + 1))):
                break
            j += 1
        i = j
        if i < n:
            keep.append((k0 + i) % n)
    return [Vector(loop[i]) for i in keep]


class Side:
    """Drawing coordinates of one door: q = y on the side walls, |x| on the tail."""

    def __init__(self, sg, rear=False):
        self.sg, self.rear = sg, rear

    def s(self, q, z):
        return self.sg * (s_of_x(q, z, True) if self.rear else s_of_y(q, z))

    def loop(self, poly, r=.03, seg=3, edge=None):
        return ccw([Vector((self.s(p.x, p.y), p.y)) for p in rounded(poly, r, seg, edge)])

    def inset(self, loop, d):
        """Inset measured in true metres of the side or rear view: at the belt the lines of constant y run at 45 deg in (s, z)."""
        l = [(abs(S(*p).x) if self.rear else S(*p).y, p[1]) for p in loop]
        return [Vector((self.s(max(p.x, 0) if self.rear else p.x, p.y), p.y)) for p in inset(l, d)]

    def at(self, q, z, w=0.0):
        s = self.s(q, z)
        return S(s, z) + N(s, z) * w


# ------------------------------------------------------------------ leaf
def pane(poly, sd):
    """Window contour with the corner radius of glass_loop (.060) and four segments per corner."""
    return sd.loop(poly, .060, 4, .11)


def tri_rows(outer, holes, pts, clear):
    """triangulate() with an edge along every row of `pts`: no long diagonals across the belt crease (they show as streaks)."""
    real = uaz_body.delaunay_2d_cdt

    def cdt(v, e, *a):
        e = list(e)
        done = {frozenset(x) for x in e}
        for z in sorted({round(p[1], 5) for p in pts}):
            r = sorted((i for i, p in enumerate(v) if abs(p.y - z) < .0035), key=lambda i: v[i].x)
            for i, j in zip(r, r[1:]):
                d = v[j].x - v[i].x
                ok = d > .008 and all(inside(v[i].lerp(v[j], f), outer) and not any(inside(v[i].lerp(v[j], f), h) for h in holes)
                                      for f in (.02, .1, .25, .5, .75, .9, .98))
                if ok and frozenset((i, j)) not in done:
                    e.append((i, j))
        return real(v, e, *a)
    uaz_body.delaunay_2d_cdt = cdt
    try:
        return triangulate(outer, holes, pts, clear)
    finally:
        uaz_body.delaunay_2d_cdt = real


def fill(m, outer, holes, pts, dep, mat, inner=False, clear=.014):
    """Skin (outer side) or inner sheet at depth dep(s, z)."""
    P, T = tri_rows(outer, holes, pts, clear)
    v = [m.vert(S(p.x, p.y) - N(p.x, p.y) * dep(p.x, p.y), None if inner else N(p.x, p.y)) for p in P]
    for t in T:
        t = (t[0], t[2], t[1]) if inner else t
        m.face([v[i] for i in t], mat, [tuple(P[i]) for i in t])


def ring(m, la, da, lb, db, mat, nrm=None):
    """Quads from loop la at depth da to loop lb at depth db. nrm = 'edge' rounds the shading over a chamfer."""
    n = len(la)

    def row(l, d, f):
        r = []
        for i, p in enumerate(l):
            nn = N(p[0], p[1])
            c = None
            if f is not None:
                t = (S(*l[(i + 1) % n]) - S(*l[i - 1])).normalized()
                c = (nn * (1 - f) + t.cross(nn) * f).normalized()
            r.append(m.vert(S(p[0], p[1]) - nn * d(p[0], p[1]), c))
        return r
    a = row(la, da, 0 if nrm else None)
    b = row(lb, db, 1 if nrm else None)
    L = 0
    for i in range(n):
        j = (i + 1) % n
        e = (m.v[a[j]] - m.v[a[i]]).length
        w = (m.v[a[i]] - m.v[b[i]]).length
        m.face([a[i], b[i], b[j], a[j]], mat, [(L, 0), (L, w), (L + e, w), (L + e, 0)])
        L += e


con = lambda d: (lambda s, z: d)


# Seam vertices on the belt crease are always the opening's own: other ones part from the shell's edge by up to 10 mm.
def leaf(m, sd, opening, window, pts, dep=None, ipts=(), recess=(), cup=None, tol=.0014, rim=None):
    """One hollow door leaf as a single closed solid.

    recess: [(loop, depth, material, [stamp loops])] pressed into the inner sheet. cup: loop of the handle dish.
    Returns the three seam loops (outer edge, narrowest line, inner rim)."""
    dep = dep or con(D)
    o = ccw(thin(opening, .0020, True))
    e = [sd.inset(o, u) for u, _ in EDGE]
    if rim:     # deeper bevel along the meeting edge of the rear leaves
        e[2] = [Vector((sd.s(max(abs(S(*p).x), rim), p.y), p.y)) for p in e[2]]
    win = ccw(thin(window, tol))
    ho = [win] + ([cup] if cup else [])
    fill(m, e[0], ho, pts, con(0), K)
    ring(m, e[0], con(0), e[1], con(EDGE[1][1]), K, 'edge')
    ring(m, e[1], con(EDGE[1][1]), e[2], dep, K)
    fill(m, e[2], [win] + [r[0] for r in recess], ipts, dep, GREY, True)
    ring(m, win[::-1], con(0), win[::-1], dep, GREY)
    for l, d, mat, stamps in recess:
        l2 = inset(l, .010)
        ring(m, l, dep, l2, con(d), GREY)
        fill(m, l2, stamps, (), con(d), mat, True)
        for st in stamps:
            s2 = inset(st, .009)
            ring(m, st, con(d), s2, con(d + .009), mat)
            fill(m, s2, (), (), con(d + .009), mat, True)
    if cup:
        c2 = inset(cup, .010)
        ring(m, cup[::-1], con(0), c2[::-1], con(.013), K)
        fill(m, c2, (), (), con(.013), K)
    # one rubber ring per window, then the single glass sheet facing out
    m.strip(win, SEAL, BLK)
    m.panel(inset(win, .012), (), [(sd.s(q, z), z) for q, z in glass_pts(window, (.5,) if sd.rear else (.25, .5, .75))], thick=0, lift=-.0043, mat=GL, clear=.03)
    return e


def glass_pts(w, fs):
    P = [S(p[0], p[1]) for p in w]
    q = [abs(p.x) if abs(P[0].y) > 1.75 else p.y for p in P]
    a, b = min(q), max(q)
    return [(a + (b - a) * f, 1.57) for f in fs]


# ------------------------------------------------------------------ fittings
DISH = [(-.098, 0), (-.088, .024), (-.058, .043), (-.018, .053), (.022, .049), (.062, .029), (.090, .021)]


def dish(sd, q0, z0, k=1.0, flip=1):
    """Leaf-shaped handle dish; its tip points to the hinge."""
    p = DISH + [(a, -b) for a, b in DISH[:0:-1]]
    return ccw([Vector((sd.s(q0 + flip * k * a, z0 + k * b), z0 + k * b)) for a, b in p])


def lever(m, sd, q0, z0, k=1.0, flip=1):
    """Chrome pull lever on its pivot block, over the dish."""
    f = lambda a, w: sd.at(q0 + flip * k * a, z0, w)
    n = N(sd.s(q0, z0), z0)
    t = (f(-.05, 0) - f(.05, 0)).normalized()
    up = n.cross(t).normalized()
    path = [f(.074, .010), f(.045, .0165), (f(-.035, .0175)), f(-.074, .012)]
    prof = [(.010, 0), (.006, .005), (-.006, .005), (-.010, 0), (-.006, -.004), (.006, -.004)]
    fr = [(up * h, n) for h in (1.0, 1.0, .85, .6)]
    m.sweep(path, fr, prof, CHR, closed=False)
    M = Matrix.Translation(f(.074, 0)) @ Matrix((t, up, n)).transposed().to_4x4()
    v = [m.vert(M @ Vector((x * w, y * w, z))) for z, w in ((-.016, 1.0), (.0145, .78)) for x, y in ((-.018, -.016), (.018, -.016), (.018, .016), (-.018, .016))]
    for q in ((3, 2, 1, 0), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)):
        m.face([v[i] for i in q], CHR)


def hinge(m, sd, pin, zc, h, stat, bolt, k=0.0, n=1, neck=0.0, r=.0105, t=.0048):
    """Barrel on the pin axis and one pressed strap that lies on the door and bends out to the barrel.

    stat: |x| or y of the strap's free end, any stations on the skin, last the start of the bend.
    k: 0 = the strap runs into the barrel along the skin, 1 = square to it (goose-neck), n: bend segments.
    neck: share of the height the strap loses on its way to the barrel. Returns the bolt matrix (local +Z outward)."""
    m.revolve([(0, -h / 2), (r, -h / 2), (r, h / 2), (0, h / 2)], K, Matrix.Translation((pin[0], pin[1], zc)), 8)
    d = -1 if stat[-1] > (abs(pin[0]) if sd.rear else pin[1]) else 1     # along q towards the pin
    flat = lambda v: Vector((v.x, v.y, 0)).normalized()
    c = .005
    end = lambda z: zc + (z - zc) * (1 - 2 * c / h)

    def edge(z):
        """(point under the strap, normal) for every station at height z."""
        a = [(sd.at(stat[0], end(z), .0014), N(sd.s(stat[0], end(z)), z))]
        a += [(sd.at(q, z, .0014), N(sd.s(q, z), z)) for q in (stat[0] + d * c, *stat[1:])]
        q, (p0, n0) = stat[-1], a[-1]
        t0 = flat(sd.at(q + d * .01, z) - sd.at(q, z))
        o = flat(n0)
        left = lambda v: Vector((-v.y, v.x, 0)) * (1 if Vector((-t0.y, t0.x, 0)).dot(o) > 0 else -1)
        t3 = (t0 * (1 - k) + o * k).normalized()
        p3 = Vector((pin[0], pin[1], z)) - left(t3) * t / 2
        L = (p3 - p0).length
        b = [p0, p0 + t0 * L * .55, p3 - t3 * L * .45, p3]
        for i in range(1, n + 1):
            f = i / n
            g = 1 - f
            p = b[0] * g ** 3 + b[1] * 3 * g * g * f + b[2] * 3 * g * f * f + b[3] * f ** 3
            v = (b[1] - b[0]) * g * g + (b[2] - b[1]) * 2 * g * f + (b[3] - b[2]) * f * f
            a.append((p, (left(flat(v)) + Vector((0, 0, n0.z * g))).normalized()))
        return a
    lo, hi = edge(zc - h / 2), edge(zc + h / 2)
    rows = []       # section: a trapezoid, its slanted flanks catch the light like a bevel
    for i, ((p, a), (q, b)) in enumerate(zip(lo, hi)):
        w = (q - p).normalized() * .0016
        f = max(0, i - len(stat)) / n
        x = (q - p) * neck / 2 * smooth(0, .6, f)
        rows.append([m.vert(v) for v in (p + x, p + x + a * t + w, q - x + b * t - w, q - x)])
    st = len(m.f)
    for a, b in zip(rows, rows[1:]):
        for i in range(4):
            j = (i + 1) % 4
            m.face([a[i], a[j], b[j], b[i]], K)
    m.fan(rows[0][::-1], K)
    m.fan(rows[-1], K)
    if sum(m.v[f[0]].dot(m.v[f[i]].cross(m.v[f[i + 1]])) for f in m.f[st:] for i in range(1, len(f) - 1)) < 0:
        for i in range(st, len(m.f)):
            m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]
    s = sd.s(bolt, zc)
    nn = N(s, zc)
    return Matrix.Translation(S(s, zc) + nn * (.0014 + t)) @ nn.to_track_quat('Z', 'Y').to_matrix().to_4x4()


def bar(m, sd, q, z0, z1, w=.010, lo=-.011, hi=-.0005, n=2):
    l = [Vector((sd.s(q, z), z)) for z in [z0 + (z1 - z0) * i / n for i in range(n + 1)]]
    m.strip(l, [(-w, lo), (w, lo), (w, hi), (-w, hi)], BLK, closed=False)


def place(o, M, parent=None):
    p = parent or o.parent
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = world(p).inverted() @ M if p else M


def collider(door, planes):
    """Convex hull-like solid: the bounding box of the door cut by a few slanted planes, all enclosing the mesh."""
    c = bpy.data.objects['Col_' + door.name[5:]]
    P = [v.co for v in door.data.vertices]
    e = .002
    lo, hi = (Vector([f(p[k] for p in P) for k in range(3)]) for f in (min, max))
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1)
    for v in bm.verts:
        v.co = Vector([(lo[k] + hi[k]) / 2 + v.co[k] * (hi[k] - lo[k] + 2 * e) for k in range(3)])
    for d in planes:
        d = Vector(d).normalized()
        r = bmesh.ops.bisect_plane(bm, geom=[*bm.verts, *bm.edges, *bm.faces], plane_no=d, dist=1e-6,
                                   plane_co=d * (max(p.dot(d) for p in P) + e), clear_outer=True)
        ed = [g for g in r['geom_cut'] if isinstance(g, bmesh.types.BMEdge)]
        if ed:
            bmesh.ops.edgeloop_fill(bm, edges=ed)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    old = c.data
    me = bpy.data.meshes.new(c.name)
    bm.to_mesh(me)
    bm.free()
    c.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = c.name
    c.matrix_parent_inverse, c.matrix_basis = Matrix(), Matrix()


def finish(name, m, pin, bolts, handle, planes):
    o = bpy.data.objects[name]
    set_origin(o, pin)
    m.write(o, sharp_deg=38)
    for sock, M in bolts.items():
        place(bpy.data.objects[sock], M, o)
    anchor(handle[0], name, handle[1])
    collider(o, planes)
    bpy.context.view_layer.update()
    print(name, 'tris', sum(len(p.vertices) - 2 for p in o.data.polygons), 'pin', [round(v, 4) for v in pin])


def pin_out(sd, q, zs, half=.035, r=.0106):
    """Horizontal distance of the pin: its barrels just clear the skin over their whole height."""
    k = 1 if sd.rear else 0
    return max(abs(sd.at(q, z + dz)[k]) + r / abs(N(sd.s(q, z + dz), z + dz)[k]) for z in zs for dz in (-half, 0, half))


# ------------------------------------------------------------------ the doors
CAB_Q, CAB_Z = -1.765, (.707, 1.185)   # pin y; hinge heights as drawn
TUB_X = .921                     # outer face of the front wheel tub (a2_shell)


def cab(sg):
    name = 'Part_Body_Door_FR' if sg > 0 else 'Part_Body_Door_FL'
    sd = Side(sg)
    m = Mesh()

    def dep(s, z):
        # full thickness, less over the step tray in the foot, and thinner behind the wheel tub (z .776 to .862)
        p = S(s, z)
        d = D - .010 * (1 - smooth(.74, .80, z))
        room = max(.005, min(d, abs(p.x) - TUB_X - .0080))
        t = (1 - smooth(.868, .892, z)) * smooth(-1.668, -1.640, p.y) * max(smooth(.735, .765, z), smooth(-1.47, -1.43, p.y))
        return d - (d - room) * t
    pts = [(sd.s(y, z), z) for z in Z_LV for y in (-1.64, -1.46, -1.22, -.98)]
    ip = [(sd.s(y, z), z) for z in (.800, .868, .892) for y in (-1.668, -1.640, -1.590, -1.44, -1.20, -.96)]
    ip += [(sd.s(y, z), z) for z in (.735, .765) for y in (-1.72, -1.668, -1.640, -1.50)]
    ip += [(sd.s(y, z), z) for z in (1.255, 1.31) for y in (-1.46, -1.10)]
    rec = sd.loop([(-1.712, .912), (-.895, .912), (-.895, 1.222), (-1.632, 1.222), (-1.680, 1.10)], [.035, .035, .035, .035, 0], 2)
    st = [sd.loop([(-1.650, .940), (-1.355, .940), (-1.545, 1.085), (-1.625, 1.085)], .026, 1),
          sd.loop([(-1.225, .945), (-.935, .945), (-.935, 1.120), (-1.225, 1.120)], .030, 1)]
    qh, zh = -.968, 1.203
    leaf(m, sd, door_loop(sg), pane(DOOR_GLASS, sd), pts, dep, ip, [(rec, .030, GREY, st)], dish(sd, qh, zh))
    bar(m, sd, DOOR_VENT_Y, 1.372, 1.769)
    lever(m, sd, qh, zh)
    # inner latch lever
    a = [sd.at(-1.515, 1.190, -.030), sd.at(-1.515, 1.190, -.048), sd.at(-1.545, 1.196, -.054), sd.at(-1.600, 1.206, -.056)]
    m.tube(a, .0065, BLK, 5)
    pin = Vector((sg * pin_out(sd, CAB_Q, CAB_Z), CAB_Q, 1.0))
    k = name[-2:]
    # lower strap wholly on the leaf; the upper one is a short raised strap across the seam (y -1.704 there)
    b = {f'Socket_Bolt_M8_Door_{k}_Hinge_98': hinge(m, sd, pin, CAB_Z[0], .066, [-1.722, -1.750], -1.735, .15),
         f'Socket_Bolt_M8_Door_{k}_Hinge_126': hinge(m, sd, pin, CAB_Z[1], .052, [-1.672, -1.706], -1.6865, .35, 2)}
    finish(name, m, pin, b, (f'Anchor_DoorHandle_{k}', sd.at(qh, zh, .014)),
           [(0, -1, .32), (0, -1, .55), (sg, 0, .12), (sg, 0, .45), (-sg, 0, -.10)])


def cargo():
    sd = Side(-1)
    m = Mesh()
    pts = [(sd.s(y, z), z) for z in [.60, *Z_LV[1:]] for y in (-.16, .12, .40)]
    ip = [(sd.s(y, z), z) for z in (1.255, 1.31) for y in (-.10, .34)]
    rec = sd.loop([(-.298, .545), (.543, .545), (.543, 1.222), (-.298, 1.222)], .035, 2, .36)
    qh, zh = .452, 1.203
    leaf(m, sd, cargo_loop(), pane(WIN[2], sd), pts, None, ip, [(rec, .036, CARD, [])], dish(sd, qh, zh))
    bar(m, sd, .240, 1.372, 1.769, .009)
    fr = sd.loop([(.249, 1.379), (.536, 1.379), (.536, 1.762), (.249, 1.762)], .022, 1)
    m.strip(fr, [(-.001, -.0125), (.010, -.0125), (.010, -.0035), (-.001, -.0035)], BLK)
    lever(m, sd, qh, zh)
    # grab rail and latch lever on the inner card
    w = -.036
    m.tube([sd.at(-.23, 1.075, w + .002), sd.at(-.222, 1.078, w - .034), sd.at(-.05, 1.128, w - .036), sd.at(.122, 1.178, w - .034),
            sd.at(.13, 1.180, w + .002)], .0095, K, 6)
    m.tube([sd.at(.300, 1.030, w + .002), sd.at(.300, 1.030, w - .016), sd.at(.290, 1.000, w - .022), sd.at(.262, .950, w - .024)],
           .0065, BLK, 5)
    zz = (.760, 1.228)
    pin = Vector((-pin_out(sd, -.345, zz), -.345, 1.0))
    b = {f'Socket_Bolt_M8_CargoDoor_R_Hinge_{t}': hinge(m, sd, pin, z, .046, [-.295, -.330], -.3165) for t, z in zip((98, 126), zz)}
    finish('Part_Body_CargoDoor_R', m, pin, b, ('Anchor_DoorHandle_CargoR', sd.at(qh, zh, .014)),
           [(-1, 0, .12), (-1, 0, .45), (1, 0, -.10)])


REAR_Z = (.9615, 1.734)          # hinge plates .926 to .997 and 1.703 to 1.765 as drawn
REAR_X = .738                    # pin, just outboard of the seam: the plates reach |x| .749
REAR_RIM = .0125                 # inset of the inner rim at the meeting edge: it clears the other, closed leaf on its arc


def meeting(z0, z1, o):
    """Heights of the leaf's own vertices on the meeting edge."""
    return sorted({round(p.y, 6) for p in o if abs(S(p.x, p.y).x) < GAP / 2 + .0004 and z0 < p.y < z1 and abs(p.y - 1.245) > .001})


def gasket(m, sg, zs):
    """Rubber profile, 22 mm wide, behind the joint on the +X leaf. It fills the slit up to .2 mm from the other leaf.

    The tip sits as shallow as the other leaf's narrowest point, the back slopes away along the arc of the swing: each leaf
    opens alone past the closed other one. A lip that really reaches behind the other leaf would lock one of the two."""
    P = [S(SMAX, z) for z in zs]
    fr = [(Vector((-sg, 0, 0)), N(SMAX, z)) for z in zs]
    m.sweep(P, fr, [(GAP / 2 - .0002, -.0026), (-.0088, -.0465), (-.0195, -.0465)], BLK, closed=False)


def rear(sg):
    name = 'Part_Body_RearDoor_R' if sg > 0 else 'Part_Body_RearDoor_L'
    sd = Side(sg, True)
    m = Mesh()
    pts = [(sd.s(x, z), z) for z in (1.0, *Z_LV[4:]) for x in (.24, .48)]
    ip = [(sd.s(x, z), z) for z in (1.255, 1.31) for x in (.24, .48)]
    rec = sd.loop([(.050, .785), (.672, .785), (.672, 1.222), (.050, 1.222)], .035, 2, .24)
    st = [sd.loop([(.12, .87), (.60, .87), (.60, 1.12), (.12, 1.12)], .045, 1)]
    qh, zh = .108, 1.203
    e = leaf(m, sd, rear_loop_leaf(sg), pane(REAR_GLASS, sd), pts, None, ip, [(rec, .030, GREY, st)], dish(sd, qh, zh, .72, -1), rim=REAR_RIM)
    lever(m, sd, qh, zh, .80, -1)
    if sg > 0:
        gasket(m, sg, meeting(.725, 1.835, e[1]))
    pin = Vector((sg * REAR_X, pin_out(sd, REAR_X, REAR_Z[:1], .0355), 1.0))
    k = name[-1]
    # one vertical pin: above the belt the tail leans forward, so the upper strap is a goose-neck standing out to it
    b = {f'Socket_Bolt_M8_RearDoor_{k}_Hinge_92': hinge(m, sd, pin, REAR_Z[0], .071, [.621, .722], .648),
         f'Socket_Bolt_M8_RearDoor_{k}_Hinge_138': hinge(m, sd, pin, REAR_Z[1], .062, [.621, .668], .643, .95, 4, .30)}
    finish(name, m, pin, b, (f'Anchor_DoorHandle_Rear{k}', sd.at(qh, zh, .014)), [(0, 1, .12), (0, 1, .35), (0, -1, -.15)])


CRANK_Z = 1.116  # low enough for the turning arm to stay off the raised part of the card


def cranks():
    """Window cranks: L is on the +X door, R on the -X door. The boss sits in the pressed field of the inner sheet."""
    for n, sg in (('L', 1), ('R', -1)):
        o = bpy.data.objects[f'Part_Door_WindowCrank_{n}']
        M = world(o)
        M.translation = Side(sg).at(-1.430, CRANK_Z, -.0296)
        # the crank swings with its door
        d = bpy.data.objects['Part_Body_Door_FR' if sg > 0 else 'Part_Body_Door_FL']
        o.parent = d
        o.matrix_parent_inverse = Matrix()
        o.matrix_basis = world(d).inverted() @ M


def run():
    for sg in (1, -1):
        cab(sg)
        rear(sg)
    cargo()
    cranks()
