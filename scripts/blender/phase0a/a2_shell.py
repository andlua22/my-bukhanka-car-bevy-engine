"""0A.3 / 0A.5 / 0A.7: the whole body shell, rebuilt from the measured surface."""
import bpy
from uaz_contours import *

K, BLK, WELL, CHR = 'MAT_Body_KhakiGreen', 'MAT_Body_BlackTrim', 'MAT_Body_WheelWell', 'MAT_Body_Chrome'
FLOOR, GREY, CAV = 'MAT_Body_FloorMat', 'MAT_Body_DashGrey', 'MAT_Body_GrilleCavity'

# ------------------------------------------------------------------ roof
_fx = Pchip([(0, 1), (.30, .965), (.55, .80), (.72, .645), (.86, .475), (.935, .37), (.975, .22), (1, 0)])
_gf = Pchip([(0, 0), (.02, .10), (.046, .22), (.14, .62), (.20, .84), (.27, .965), (.36, 1), (9, 1)])
_gr = Pchip([(0, 0), (.015, .28), (.035, .49), (.093, .70), (.175, .90), (.256, .98), (.36, 1), (9, 1)])
CROWN = 2.060
GROOVES = (-.729, -.268, .191, .652, 1.110, 1.569)
_edge = [S(SMAX * i / 600, Z_RAIL) for i in range(601)]


def _ey(x, rear):
    """y of the roof edge at |x|, front or rear."""
    e = [p for p in _edge if (p.y > 0) == rear]
    if not rear:
        for a, b in zip(e, e[1:]):
            if a.x <= x <= b.x and b.x > a.x:
                return a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)
    else:
        for a, b in zip(e, e[1:]):
            if b.x <= x <= a.x and a.x > b.x:
                return a.y + (b.y - a.y) * (a.x - x) / (a.x - b.x)
    return e[-1].y if not rear else e[0].y


def roof_z(x, y, groove=True):
    ax = min(abs(x), .8779)
    d0, d1 = y - _ey(ax, False), _ey(ax, True) - y
    h = _fx(ax / .878) * _gf(max(0, d0)) * _gr(max(0, d1))
    z = Z_RAIL + (CROWN - Z_RAIL) * max(0.0, h)
    if groove:
        for g in GROOVES:
            z -= .013 * (1 - smooth(.010, .024, abs(y - g))) * (1 - smooth(.70, .845, ax))
    return z


def roof(m):
    e = [S(SMAX * i / 44, Z_RAIL) for i in range(45)]
    loop = [(p.x, p.y) for p in e] + [(-p.x, p.y) for p in e[-2:0:-1]]
    pts = []
    for d in (.014, .038, .075, .13):
        pts += [tuple(p) for p in inset([Vector(q) for q in loop], d) if p.y > -1.40]
    # the forehead: regular rows that follow the front edge, so its highlight stays one clean band
    fx = [-1 + 2 * i / 18 for i in range(19)]
    for k, d in enumerate((.014, .040, .075, .115, .160, .215, .280, .355)):
        for t in fx:
            x = t * (.862 - d * .30)
            y = _ey(min(abs(x) + d * .30, .877), False) + d
            if y < -1.13:
                pts.append((x, y))
    xs = [-.70, -.53, -.36, -.18, 0, .18, .36, .53, .70]
    ys = [-1.05, -.90, -.50, -.04, .42, .88, 1.34, 1.66, 1.76]
    ys = [y for y in ys if all(abs(y - g) > .06 for g in GROOVES)]
    gx = [-.845, -.80, -.755, *xs, .755, .80, .845]
    for y in ys:
        pts += [(x, y) for x in xs]
    for g in GROOVES:
        for o in (-.024, -.010, .010, .024):
            pts += [(x, g + o) for x in gx]
    # drop ring points that would crowd a groove line
    pts = [p for i, p in enumerate(pts) if not any(abs(p[1] - g) < .034 and all(abs(abs(p[1] - g) - k) > 1e-6 for k in (.024, .010))
                                                   for g in GROOVES)]
    P, T = triangulate(loop, (), pts, .006)
    zf = lambda p: roof_z(p.x, p.y)

    def nrm(p):
        e = .004
        q = Vector((max(-.86, min(.86, p.x)), p.y))
        dx = (roof_z(q.x + e, q.y) - roof_z(q.x - e, q.y)) / (2 * e)
        dy = (roof_z(q.x, q.y + e) - roof_z(q.x, q.y - e)) / (2 * e)
        return Vector((-dx, -dy, 1)).normalized()
    a = [m.vert((p.x, p.y, zf(p)), nrm(p)) for p in P]
    low = lambda p: Vector((p.x * .985, p.y * .992, min(zf(p), roof_z(p.x, p.y, False)) - .020))
    ip = [tuple(p) for d in (.05, .13) for p in inset([Vector(q) for q in loop], d)[::2]]
    ip += [(x, y) for x in (-.6, -.3, 0, .3, .6) for y in (-1.45, -1.25, -.95, -.5, 0, .5, 1.0, 1.4, 1.7)]
    Q, U = triangulate(loop, (), ip, .006)
    c = [m.vert(low(p), -nrm(p)) for p in Q]
    for t in U:
        m.face([c[t[i]] for i in (0, 2, 1)], GREY, [tuple(Q[t[i]]) for i in (0, 2, 1)])
    at = {(round(p.x, 5), round(p.y, 5)): i for p, i in zip(Q, c)}
    b = [at.get((round(p.x, 5), round(p.y, 5))) for p in P]
    cnt = {}
    for t in T:
        m.face([a[i] for i in t], K, [tuple(P[i]) for i in t])
        for i in range(3):
            cnt[(t[i], t[(i + 1) % 3])] = 1
    for i, j in cnt:
        if (j, i) not in cnt:
            m.face([a[i], b[i], b[j], a[j]], K, flat=True)
    # drip rail: one closed sweep, flush at every corner
    n = 80
    path = [S(-SMAX + 2 * SMAX * i / n, Z_RAIL) for i in range(n)]
    fr = []
    for i in range(n):
        t = (path[(i + 1) % n] - path[i - 1]).normalized()
        fr.append((Vector((t.y, -t.x, 0)).normalized(), Vector((0, 0, 1))))
    m.sweep(path, fr, [(-.012, -.006), (.020, -.008), (.025, -.003), (.025, .012), (.019, .012), (.016, .002), (-.012, .008)], K)
    # hatch
    for lo, hi, mt, bv in (((-.150, -1.060, 2.047), (.150, -.838, 2.082), BLK, .012), ((-.165, -1.075, 2.078), (.165, -.823, 2.101), K, .010)):
        m.box(lo, hi, mt, bevel=bv)
    # bows under the headliner
    for y in (-.82, .02, .86):
        xs = [-.80 + 1.6 * i / 16 for i in range(17)]
        p = [Vector((x * .985, y, roof_z(x, y, False) - .026)) for x in xs]
        fr = []
        for i in range(17):
            t = (p[min(i + 1, 16)] - p[max(i - 1, 0)]).normalized()
            fr.append((Vector((0, 1, 0)), Vector((-t.z, 0, t.x))))
        m.sweep(p, fr, [(-.018, -.012), (.018, -.012), (.018, .008), (-.018, .008)], GREY, closed=False)


# ------------------------------------------------------------------ outer skin
Z_LV = [.53, .62, .72, .83, .95, 1.06, 1.14, 1.205, 1.245, 1.275, 1.300, 1.325, 1.355, 1.42, 1.55, 1.68, 1.80]
Z_IN = [.62, .85, 1.06, 1.205, 1.275, 1.325, 1.50, 1.68]  # inner layer: nobody sees its curvature


def shell_holes():
    h = [screen_loop(), grille_loop(), door_loop(1), door_loop(-1), cargo_loop()]
    for g, (sd, w) in SIDE_GLASS.items():
        h.append(glass_loop(WIN[w], sd))
    x, z, r = HEADLIGHT
    h += [circle_loop(x, z, r), circle_loop(-x, z, r)]
    return h


FLANGE = [(-.012, -.018), (-.002, -.018), (-.002, -.060), (.014, -.060), (.014, -.066), (-.012, -.066)]
RUBBER = [(.0005, -.048), (.013, -.048), (.013, -.0585), (.0005, -.0585)]


def _open(loop, skip):
    """Drop the stretch of a closed (s, z) loop where skip(y, z) holds; returns an open run."""
    keep = [not skip(S(p.x, p.y).y, p.y) for p in loop]
    i0 = next(i for i in range(len(loop)) if keep[i] and not keep[i - 1])
    out = [loop[(i0 + k) % len(loop)] for k in range(len(loop))]
    return [p for p in out if not skip(S(p.x, p.y).y, p.y)]


def skin(m):
    lo = lower_edge()
    x, z0, z1 = REAR
    # the rear opening touches the tail centre line, so it is a notch in the outline, not a hole
    leaf = [p for p in rear_loop_leaf(1) if p.x < SMAX - 1e-5]
    leaf.sort(key=lambda p: math.atan2(p.y - 1.28, p.x - (SMAX - .3)))
    top_n = 88
    s_top = [SMAX * i / top_n for i in range(top_n + 1)]
    right = [*lo, Vector((SMAX, z0))]
    L = rear_loop_leaf(1)
    i0 = min(range(len(L)), key=lambda i: (abs(L[i].x - SMAX) > 1e-5, abs(L[i].y - z0)))
    L = L[i0:] + L[:i0]
    if L[1].x > SMAX - 1e-5:
        L = [L[0]] + L[:0:-1]
    leaf = [p for p in L if p.x < SMAX - 1e-5]
    half = right + leaf + [Vector((SMAX, z1))] + [Vector((s, Z_RAIL)) for s in reversed(s_top)]
    # half runs nose-bottom -> tail -> back along the rail to s = 0; mirror it for the other side
    left = [Vector((-p.x, p.y)) for p in half]
    outer = half[:-1] + [Vector((0, Z_RAIL))] + left[-2:0:-1]
    pts = []
    for sg in (1, -1):
        for zz in Z_LV:
            s = .0 if sg > 0 else .075
            while s < SMAX:
                p = S(s, zz)
                if math.hypot(p.x - DISH[0], zz - DISH[1]) > DISH[2] + .016:
                    pts.append((sg * s, zz))
                flat = LF + .2 < s < LF + LS - .35
                s += .085 if s < LF - .01 or s > LF + LS - .05 else (.33 if flat else .11)
    # aligned rings carry the headlight dish; the inner layer needs the same step, or it pokes through
    ring = lambda r, n: [circle_loop(sg * DISH[0], DISH[1], r, n) for sg in (1, -1)]
    rings = [l for r in (.148, .137, .126, .115, .104) for l in ring(r, 30)]
    irings = [l for r in (.150, .104) for l in ring(r, 15)]
    ipts = []
    for sg in (1, -1):
        for zz in Z_IN:
            s = 0.0 if sg > 0 else .15
            while s < SMAX - .05:
                ipts.append((sg * s, zz))
                s += .50 if LF + .1 < s < LF + LS - .55 else .15
    m.panel(outer, shell_holes(), pts, thick=.022, mat=K, inner=GREY, edge=K, wrap=True, clear=.016, ipts=ipts, rows=Z_LV,
            rings=rings, irings=irings)
    # return flange + rubber weatherstrip behind every door gap
    for l, low in ((door_loop(1), lambda y, z: z < .80 and y > -1.55), (door_loop(-1), lambda y, z: z < .80 and y > -1.55),
                   (cargo_loop(), None)):
        l = _open(l, low) if low else l
        m.strip(l, FLANGE, K, closed=not low)
        m.strip(l, RUBBER, BLK, closed=not low)
    # riser from the cargo sill up to the floor edge
    r = [(-.350, .484), (.595, .484), (.595, .730), (-.350, .730)]
    m.panel(side_loop(densify([Vector(p) for p in r], .16), -1), thick=.004, lift=-.0610, mat=K)
    for sd in (1, -1):
        l = [p for p in rear_loop_leaf(sd) if abs(p.x) < SMAX - 1e-5]
        k = max(range(len(l)), key=lambda i: (l[i] - l[i - 1]).length)
        l = l[k:] + l[:k]
        c = sd * (SMAX - .0005)  # stop short of the centre line so the two runs stay separate solids
        l = [Vector((c, l[0].y))] + l + [Vector((c, l[-1].y))]
        n0 = len(m.v)
        m.strip(l, FLANGE, K, closed=False)
        m.strip(l, RUBBER, BLK, closed=False)
        for v in m.v[n0:]:  # both runs end flat on the centre line instead of crossing it
            if abs(v.x) < .004:
                v.x = sd * .0002


def details(m):
    # panel joints on the driver side (the cargo door seams take their place on the other side)
    for y in (-.345, .590):
        l = [Vector((s_of_y(y, z), z)) for z in [.445 + (1.845 - .445) * i / 18 for i in range(19)]]
        l = [p for p in l]
        m.strip(l, [(-.008, -.004), (-.005, .0035), (.005, .0035), (.008, -.004)], K, closed=False)
    # body half of the upper rear door hinges: a cheek on the corner post and two knuckle ears
    for sg in (1, -1):
        for x0, x1, y0, y1, z0, z1 in ((.7505, .7555, 1.925, 2.066, 1.697, 1.771), (.7290, .7506, 2.046, 2.066, 1.766, 1.771),
                                       (.7290, .7506, 2.046, 2.066, 1.697, 1.702)):
            m.box((min(sg * x0, sg * x1), y0, z0), (max(sg * x0, sg * x1), y1, z1), K)
    # raised blank panel on the nose
    o = front_loop(rounded(NOSE_PANEL, .020, 5, .05))
    m.panel(o, (), grid(-.2, .2, 1.00, 1.08, .06, .04), thick=.010, lift=.007, mat=K, clear=.01)
    # dark joint around it, as on the photo
    m.strip(front_loop(rounded(NOSE_PANEL, .020, 3, .12)), [(-.0055, .0006), (-.0045, .0045), (-.0004, .0045), (-.0004, .0006)], BLK)
    # UAZ gull: ring and two wings
    c, n = S(0, 1.222), N(0, 1.222)
    up = n.cross(Vector((1, 0, 0))).normalized()
    if up.z < 0:
        up = -up
    X = Vector((1, 0, 0))
    at = lambda u, v, w: c + X * u + up * v + n * w
    ring = [at(.030 * math.cos(2 * math.pi * k / 20), .030 * math.sin(2 * math.pi * k / 20), .006) for k in range(20)]
    m.tube(ring, .0045, CHR, 5, closed=True)
    for sg in (1, -1):
        out = [(.0006, -.012), (.030, .004), (.104, .036), (.060, .012), (.018, -.010), (.0006, -.026)]
        v0 = [m.vert(at(sg * a, b, .013 - .004 * a / .1)) for a, b in out]
        v1 = [m.vert(at(sg * a, b, -.004)) for a, b in out]
        for q in ((0, 1, 4, 5), (1, 2, 3, 4)):
            f = [v0[i] for i in q]
            g = [v1[i] for i in q][::-1]
            m.face(f if sg < 0 else f[::-1], CHR)
            m.face(g if sg < 0 else g[::-1], CHR)
        for i in range(6):
            j = (i + 1) % 6
            q = [v0[i], v1[i], v1[j], v0[j]]
            m.face(q if sg < 0 else q[::-1], CHR)
    # roof edge marker lamps
    for sg in (1, -1):
        s = sg * s_of_y(-.787, 1.800)
        p, n = S(s, 1.800), N(s, 1.800)
        M = Matrix.Translation(p) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        m.revolve([(0, -.004), (.030, -.004), (.030, .008), (.024, .011), (0, .011)], BLK, M, 14)
        m.revolve([(0, .010), (.0235, .010), (.021, .024), (.012, .032), (0, .034)], 'MAT_Body_Amber', M, 14)
    # mud flaps behind the rear wheels
    for sg in (1, -1):
        a, b = sorted((sg * .62, sg * .86))
        m.box((a, 1.560, .230), (b, 1.572, .520), WELL, bevel=.003)


# ------------------------------------------------------------------ floor and inner structure
def floor(m):
    e = [S(-SMAX + 2 * SMAX * i / 120, .73) for i in range(120)]
    nn = [N(-SMAX + 2 * SMAX * i / 120, .73) for i in range(120)]
    loop = []
    for p, n in zip(e, nn):
        door = (-1.82 < p.y < -.80) or (p.x < 0 and -.38 < p.y < .63) or (p.y > 1.9 and abs(p.x) < .76)
        q = (p - n * (.072 if door else .021)).to_2d()
        q.y = max(q.y, -1.958)  # ends at the firewall, clear of the grille cavity
        loop.append(q)
    R4 = lambda x0, x1, y0, y1, r=.02: rounded([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], r, 3, .2)
    holes = [rounded([(-.396, -1.94), (.385, -1.94), (.385, -1.73), (.280, -1.73), (.280, -1.00), (.335, -1.00), (.335, -.88),
                      (.280, -.88), (.280, -.70), (.24, -.70), (.24, -.355), (.205, -.355), (.205, -.06), (-.205, -.06), (-.205, -.355),
                      (-.24, -.355), (-.24, -.70), (-.396, -.70)], .008, 2, .2)]
    for sg in (1, -1):
        f = lambda a, b: tuple(sorted((sg * a, sg * b)))
        holes.append(R4(*f(.476, .96), -1.617, -.743))       # front wells
        holes.append(R4(*f(.468, .97), .705, 1.595))         # rear wells
        holes.append(R4(*f(.660, .97), -1.790, -1.630))       # step trays, open to the doorway
    pts = [(x, y) for x in (-.8, -.6, -.4, -.2, 0, .2, .4, .6, .8) for y in [-1.85 + .25 * i for i in range(16)]]
    P, T = triangulate(loop, holes, pts, .03)
    a = [m.vert((p.x, p.y, .736), (0, 0, 1)) for p in P]
    b = [m.vert((p.x, p.y, .715), (0, 0, -1)) for p in P]
    cnt = set()
    for t in T:
        m.face([a[i] for i in t], FLOOR, [tuple(P[i]) for i in t])
        m.face([b[t[i]] for i in (0, 2, 1)], K, [tuple(P[t[i]]) for i in (0, 2, 1)])
        cnt |= {(t[i], t[(i + 1) % 3]) for i in range(3)}
    for i, j in cnt:
        if (j, i) not in cnt:
            m.face([a[i], b[i], b[j], a[j]], K, flat=True)


def solid(m, V, F_, t, mat, inner=None):
    """Thicken an open sheet (list of points, list of faces) by t against its normals; closed result."""
    bm = bmesh.new()
    vs = [bm.verts.new(v) for v in V]
    for f in F_:
        bm.faces.new([vs[i] for i in f])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    bm.verts.index_update()
    n = [v.normal.copy() for v in bm.verts]
    a = [m.vert(v.co) for v in bm.verts]
    b = [m.vert(v.co - q * t) for v, q in zip(bm.verts, n)]
    for f in bm.faces:
        i = [v.index for v in f.verts]
        m.face([a[k] for k in i], mat)
        m.face([b[k] for k in reversed(i)], inner or mat)
    for e in bm.edges:
        if len(e.link_faces) == 1:
            l = e.link_loops[0]
            i, j = l.vert.index, l.link_loop_next.vert.index
            m.face([a[j], a[i], b[i], b[j]], mat)
    bm.free()


def tub(m, sg, xi, xo, y0, y1, z0, z1, r, lip, zi, xz):
    """Wheel tub: arched sheet with a rounded inner end wall and an outer closing wall above `lip`."""
    prof = lambda d: [Vector(p) for p in _arch(y0 + d, y1 - d, z0, z1 - d, max(.03, r - d))]
    up = lambda p: [Vector((q.x, max(q.y, zi))) for q in p]
    rows = [(xi, up(prof(.045))), (xi + .013, up(prof(.013))), (xi + .045, up(prof(0))), (xz - .001, up(prof(0))), (xz, prof(0)), (xo, prof(0))]
    V, F_ = [], []
    # the outer edge stays .052 inside the skin, so it never comes through the cab door
    out = lambda y, z: min(xo, S(s_of_y(y, z), z).x - .052) if z < lip else xo
    for x, p in rows:
        V += [(sg * (out(q.x, q.y) if x == xo else x), q.x, q.y) for q in p]
    k = len(rows[0][1])
    for i in range(5):
        for j in range(k - 1):
            F_.append((i * k + j, i * k + j + 1, (i + 1) * k + j + 1, (i + 1) * k + j))
    P, T = triangulate(rows[0][1], (), (), .03)
    b = len(V)
    V += [(sg * xi, p.x, p.y) for p in P]
    F_ += [tuple(b + i for i in t) for t in T]
    top = [q for q in rows[5][1] if q.y > lip + 1e-6]
    if top:
        a0, a1 = top[0], top[-1]
        pl = [Vector((a0.x, lip))] + top + [Vector((a1.x, lip))]
        P, T = triangulate(pl, (), (), .03)
        b = len(V)
        V += [(sg * out(p.x, p.y), p.x, p.y) for p in P]
        F_ += [tuple(b + i for i in t) for t in T]
    solid(m, V, F_, .006, GREY, WELL)


def _arch(y0, y1, z0, z1, r, n=7):
    p = [Vector((y0, z0))]
    p += [Vector((y0 + r - r * math.cos(math.pi / 2 * i / n), z1 - r + r * math.sin(math.pi / 2 * i / n))) for i in range(n + 1)]
    p += [Vector((y1 - r + r * math.sin(math.pi / 2 * i / n), z1 - r + r * math.cos(math.pi / 2 * i / n))) for i in range(n + 1)]
    return p + [Vector((y1, z0))]


def cover(m, x, y0, y1, z0, z1, r, hole=None):
    """Tunnel cover: arch across x, open underneath and at the front. hole = (x, z1, r): arched opening in the rear wall."""
    rows = [(y0, 0), (y0 + .03, 0), (y1 - .03, 0), (y1, .03)]
    V, F_ = [], []
    P = [_arch(-x + d, x - d, z0, z1 - d, r) for _, d in rows]
    for (y, _), p in zip(rows, P):
        V += [(q.x, y, q.y) for q in p]
    k = len(P[0])
    for i in range(3):
        for j in range(k - 1):
            F_.append((i * k + j, i * k + j + 1, (i + 1) * k + j + 1, (i + 1) * k + j))
    wall = P[3] + (_arch(-hole[0], hole[0], z0, hole[1], hole[2])[::-1] if hole else [])
    Q, T = triangulate(wall, (), (), .03)
    b = len(V)
    V += [(q.x, y1, q.y) for q in Q]
    F_ += [tuple(b + j for j in t) for t in T]
    solid(m, V, F_, .006, K)


def inner(m):
    for sg in (1, -1):
        tub(m, sg, .468, .921, -1.625, -.735, .520, .862, .13, .776, .712, .520)
        tub(m, sg, .460, .938, .697, 1.603, .565, .862, .13, .722, .7335, .600)
        # step tray in the cab doorway, ahead of the wheel
        # its floor lies on the door flange, its rear edge meets the wheel tub: no slot to the road
        ys, zl = (-1.796, -1.740, -1.685, -1.631), (.549, .640, .736)
        ox = lambda y, z: S(s_of_y(y, z), z).x - .0495
        V, F_ = [], []
        for z in zl:
            V += [(sg * .654, y, z) for y in ys] + [(sg * ox(y, z), y, z) for y in ys]
        q = lambda *i: F_.append(i if sg > 0 else i[::-1])
        for i in range(3):
            q(i, 4 + i, 5 + i, 1 + i)                              # floor
            for k in (0, 8):
                q(k + i, k + i + 1, k + i + 9, k + i + 8)          # inboard wall
        for k in (0, 8):
            q(k, k + 8, k + 12, k + 4)                             # front wall
            q(k + 3, k + 7, k + 15, k + 11)                        # rear wall
        solid(m, V, F_, .005, FLOOR, K)
        # cheek between the step, the sill and the wheel tub; it ends where the steered tyre sweeps
        c = [(-1.630, .514), (-1.545, .514), (-1.542, .5265), (-1.538, .5275), (-1.520, .556), (-1.506, .600), (-1.490, .660),
             (-1.470, .730), (-1.455, .800), (-1.455, .838), (-1.500, .838), (-1.550, .826), (-1.590, .800), (-1.614, .765),
             (-1.630, .735), (-1.630, .5275), (-1.630, .5265)]
        ledge = lambda s, z: .038 if z < .527 else 0.0         # the foot turns out to the sill
        m.panel(side_loop([Vector(p) for p in c], sg), thick=.004, lift=-.058, mat=K, bulge=ledge, clear=.0005)
    cover(m, .255, -.752, -.340, .738, .942, .07, (.2175, .8525, .06))
    cover(m, .220, -.366, -.040, .738, .855, .06)
    # firewall behind the nose, open in the middle for the radiator
    fw = [(-.790, .730), (-.400, .730), (-.400, 1.150), (.400, 1.150), (.400, .730), (.790, .730), (.790, 1.000),
          (.660, 1.200), (-.660, 1.200), (-.790, 1.000)]
    P, T = triangulate(fw, (), [(x, z) for x in (-.6, .6) for z in (.88, 1.02)], .03)
    solid(m, [(p.x, -1.968, p.y) for p in P], T, .008, K)
    # grille cavity: a dark box that closes the opening behind the mesh
    l = grille_loop()
    a = [S(p.x, p.y) - N(p.x, p.y) * .010 for p in l]
    b = [Vector((p.x * .97, -1.985, p.z)) for p in a]
    k = len(a)
    V = a + b
    F_ = [(i, (i + 1) % k, k + (i + 1) % k, k + i) for i in range(k)]
    P, T = triangulate([(q.x, q.z) for q in b], (), [(x, .82) for x in (-.2, 0, .2)], .03)
    n0 = len(V)
    V += [Vector((p.x, -1.985, p.y)) for p in P]
    F_ += [tuple(n0 + i for i in t) for t in T]
    solid(m, V, F_, .004, CAV)


def run():
    m = Mesh()
    skin(m)
    roof(m)
    details(m)
    floor(m)
    inner(m)
    o = bpy.data.objects['Part_Body_MainShell']
    print('shell validate changed:', m.write(o), 'tris', sum(len(p.vertices) - 2 for p in o.data.polygons))
