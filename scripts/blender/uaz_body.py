"""UAZ-452 body surface, measured from references/uaz_bp_*.png (429.6 px/m on the 2x images).

Blender axes: front -Y, up +Z, driver +X.  S(s, z) maps a signed girth distance `s` (0 = nose
centre line, +SMAX / -SMAX = tail centre line, positive on the driver side) and a nominal height `z` to the outer skin.  All panels,
doors, glass and seals are cut from this one function, so they fit each other exactly.
"""
import bisect
import math
from functools import lru_cache

import bmesh
import bpy
from mathutils import Matrix, Vector
from mathutils.geometry import delaunay_2d_cdt


# ---------------------------------------------------------------- interpolation
class Pchip:
    """Monotone cubic through (x, y) knots: no overshoot, so creases stay where they are put."""

    def __init__(self, pts):
        self.x = [p[0] for p in pts]
        self.y = [p[1] for p in pts]
        n = len(pts)
        h = [self.x[i + 1] - self.x[i] for i in range(n - 1)]
        d = [(self.y[i + 1] - self.y[i]) / h[i] for i in range(n - 1)]
        m = [d[0]] + [0.0] * (n - 2) + [d[-1]]
        for i in range(1, n - 1):
            if d[i - 1] * d[i] > 0:
                a, b = 2 * h[i] + h[i - 1], h[i] + 2 * h[i - 1]
                m[i] = (a + b) / (a / d[i - 1] + b / d[i])
        self.h, self.m = h, m

    def __call__(self, x):
        X = self.x
        if x <= X[0]:
            return self.y[0] + self.m[0] * (x - X[0])
        if x >= X[-1]:
            return self.y[-1] + self.m[-1] * (x - X[-1])
        i = bisect.bisect_right(X, x) - 1
        h = self.h[i]
        t = (x - X[i]) / h
        t2, t3 = t * t, t * t * t
        return ((2 * t3 - 3 * t2 + 1) * self.y[i] + (t3 - 2 * t2 + t) * h * self.m[i]
                + (3 * t2 - 2 * t3) * self.y[i + 1] + (t3 - t2) * h * self.m[i + 1])


def smooth(a, b, x):
    t = min(1.0, max(0.0, (x - a) / (b - a)))
    return t * t * (3 - 2 * t)


# ---------------------------------------------------------------- measured profiles
Z_RAIL = 1.862
# nose / cowl / windscreen centre line (side view)
F = Pchip([(.44, -2.000), (.56, -2.030), (.68, -2.068), (.78, -2.091), (.90, -2.100), (1.05, -2.088),
           (1.16, -2.068), (1.24, -2.038), (1.29, -2.000), (1.32, -1.955), (1.343, -1.905),
           (1.38, -1.880), (1.60, -1.787), (1.83, -1.690), (Z_RAIL, -1.676)])
# half width of the side wall (front + rear view)
W = Pchip([(.44, .912), (.60, .940), (.75, .957), (.95, .970), (1.10, .970), (1.20, .966), (1.265, .957),
           (1.305, .938), (1.335, .922), (1.38, .918), (Z_RAIL, .878)])
# tail centre line (side view)
R = Pchip([(.44, 2.045), (.60, 2.058), (.75, 2.070), (1.0, 2.077), (1.25, 2.075), (1.335, 2.065),
           (1.50, 2.030), (1.70, 1.975), (Z_RAIL, 1.925)])

# plan-view corner shapes (top view): (|x| / W, distance back from the centre line)
_N = [(0, 0), (.32, .010), (.62, .038), (.80, .078), (.885, .145), (.930, .235), (.952, .36), (.975, .55), (1, .86)]
_G = [(0, 0), (.217, .012), (.457, .045), (.674, .095), (.826, .160), (.897, .225), (.935, .33), (.967, .53), (1, .86)]
_T = [(0, 0), (.228, .014), (.478, .055), (.706, .122), (.848, .235), (.911, .32), (.951, .43), (.979, .59), (1, .86)]
_RL = [(1, .30), (.975, .21), (.93, .12), (.87, .065), (.75, .030), (.50, .010), (0, 0)]
_RU = [(1, .22), (.985, .15), (.95, .085), (.88, .040), (.78, .015), (.50, .004), (0, 0)]


def _knots(t, w):
    s = [0.0]
    for (x0, y0), (x1, y1) in zip(t, t[1:]):
        s.append(s[-1] + math.hypot((x1 - x0) * w, y1 - y0))
    return s


_sf = _knots(_N, .97)
_sr = _knots(_RL, .97)
LF, LR = _sf[-1], _sr[-1]
LS = 3.02  # nominal straight side length
SMAX = LF + LS + LR
_c = lambda t, s, k: Pchip([(a, b[k]) for a, b in zip(s, t)])
_FX = [_c(t, _sf, 0) for t in (_N, _G, _T)]
_FY = [_c(t, _sf, 1) for t in (_N, _G, _T)]
_RX = [_c(t, _sr, 0) for t in (_RL, _RU)]
_RY = [_c(t, _sr, 1) for t in (_RL, _RU)]


DISH = (.516, 1.012, .142, -2.032)  # headlight recess: |x|, z, radius, y of its floor


def _raw(s, z):
    zc = min(max(z, .40), 1.95)
    w, a, b = W(zc), smooth(1.25, 1.38, zc), min(1.0, max(0.0, (zc - 1.38) / (Z_RAIL - 1.38)))
    ru = smooth(1.25, 1.80, zc)

    def fr(q):
        n, g, t = q
        return lambda u: (n(u) * (1 - a) + g(u) * a) * (1 - b) + t(u) * b
    if s <= LF:
        x, y = w * fr(_FX)(s), F(zc) + fr(_FY)(s)
    elif s >= LF + LS:
        u = s - LF - LS
        x = w * (_RX[0](u) * (1 - ru) + _RX[1](u) * ru)
        y = R(zc) - (_RY[0](u) * (1 - ru) + _RY[1](u) * ru)
    else:
        y0 = F(zc) + fr(_FY)(LF)
        y1 = R(zc) - (_RY[0](0) * (1 - ru) + _RY[1](0) * ru)
        x, y = w, y0 + (y1 - y0) * (s - LF) / LS
    # the cowl line and the windscreen base arch up towards the centre (front view)
    lift = 0.0
    if s < .85:
        lift = .030 * math.cos(s / .85 * math.pi / 2) ** 2 * smooth(1.18, 1.34, zc) * (1 - smooth(1.42, 1.84, zc))
    # moulded dish around each headlight: a flat floor that runs out where the nose curves back
    if s < LF and .85 < z < 1.18:
        r = math.hypot(x - DISH[0], z - DISH[1])
        if r < DISH[2]:
            d = DISH[3] - y
            y += (d + math.sqrt(d * d + 1e-4)) / 2 * (1 - smooth(DISH[2] - .038, DISH[2], r))
    return x, y, z + lift


@lru_cache(maxsize=400000)
def _S(s, z):
    return _raw(s, z)


def S(s, z):
    """Outer skin point; s < 0 is the passenger half (-X)."""
    x, y, zz = _S(round(min(abs(s), SMAX), 6), round(z, 6))
    return Vector((-x if s < 0 else x, y, zz))


def N(s, z):
    """Outward unit normal of the skin."""
    e = 2e-3
    q = abs(s)
    ds = S(min(SMAX, q + e), z) - S(max(0.0, q - e), z)
    n = ds.cross(S(q, z + e) - S(q, z - e))
    if q < 1e-6 or q > SMAX - 1e-6:
        n.x = 0.0
    n.normalize()
    return Vector((-n.x if s < 0 else n.x, n.y, n.z))


def _bis(f, lo, hi, v, up=True):
    for _ in range(44):
        m = (lo + hi) / 2
        if (f(m) < v) == up:
            lo = m
        else:
            hi = m
    return (lo + hi) / 2


def s_of_y(y, z):
    """Girth distance of world `y` at nominal height z (side views)."""
    return _bis(lambda s: _S(round(s, 6), round(z, 6))[1], 0.0, SMAX, y)


def s_of_x(x, z, rear=False):
    """Girth distance of |x| at nominal height z on the nose, or on the tail with rear=True."""
    if rear:
        return _bis(lambda s: _S(round(s, 6), round(z, 6))[0], LF + LS, SMAX, abs(x), up=False)
    return _bis(lambda s: _S(round(s, 6), round(z, 6))[0], 0.0, LF, abs(x))


# ---------------------------------------------------------------- contours
def rounded(poly, r, seg=6, max_edge=None):
    """Round the corners of a closed 2D polygon. r: one radius, or one per corner."""
    n, out = len(poly), []
    rs = r if isinstance(r, (list, tuple)) else [r] * n
    for i, p in enumerate(poly):
        p = Vector(p[:2])
        a, b = Vector(poly[i - 1][:2]) - p, Vector(poly[(i + 1) % n][:2]) - p
        la, lb = a.length, b.length
        a, b = a / la, b / lb
        ang = math.acos(max(-1, min(1, a.dot(b))))
        if rs[i] <= 1e-6 or ang > math.pi - .02:
            out.append(p)
            continue
        t = min(rs[i] / math.tan(ang / 2), la * .49, lb * .49)
        rr = t * math.tan(ang / 2)
        c = p + (a + b).normalized() * (rr / math.sin(ang / 2))
        v0, v1 = p + a * t - c, p + b * t - c
        sw = v0.angle_signed(v1)
        for k in range(seg + 1):
            q = v0.copy()
            q.rotate(Matrix.Rotation(-sw * k / seg, 2))
            out.append(c + q)
    out = densify(out, max_edge) if max_edge else out
    return [p for i, p in enumerate(out) if (p - out[i - 1]).length > 1e-4]


def densify(loop, max_edge, closed=True):
    out, n = [], len(loop)
    for i in range(n if closed else n - 1):
        a, b = Vector(loop[i]), Vector(loop[(i + 1) % n])
        k = max(1, math.ceil((b - a).length / max_edge))
        out += [a.lerp(b, j / k) for j in range(k)]
    if not closed:
        out.append(Vector(loop[-1]))
    return out


def inset(loop, d):
    """Offset a closed 2D loop inwards by d (negative = outwards). Any winding."""
    pts = [Vector(p) for p in loop]
    pts = [p for i, p in enumerate(pts) if (p - pts[i - 1]).length > 1e-6]
    n = len(pts)
    area = sum(pts[i - 1].x * pts[i].y - pts[i].x * pts[i - 1].y for i in range(n))
    sg, out = (1 if area > 0 else -1), []
    for i, p in enumerate(pts):
        a, b = (p - pts[i - 1]).normalized(), (pts[(i + 1) % n] - p).normalized()
        na, nb = Vector((-a.y, a.x)) * sg, Vector((-b.y, b.x)) * sg
        m = na + nb
        m = m.normalized() if m.length > 1e-6 else na
        out.append(p + m * (d / max(.35, m.dot(na))))
    return out


def side_loop(yz, side=1):
    """(y, z) contour from the side view -> (s, z) contour on the +X or -X side."""
    return [Vector((side * s_of_y(p[0], p[1]), p[1])) for p in yz]


def front_loop(xz):
    """(x, z) contour on the nose; x is signed."""
    return [Vector((math.copysign(s_of_x(p[0], p[1]), p[0]), p[1])) for p in xz]


def rear_loop(xz, side=0):
    """(x, z) contour on the tail. side forces the half for points on the centre line."""
    return [Vector((math.copysign(s_of_x(p[0], p[1], True), side or p[0]), p[1])) for p in xz]


def inside(p, poly):
    x, y, c, j = p[0], p[1], False, len(poly) - 1
    for i in range(len(poly)):
        (xi, yi), (xj, yj) = poly[i][:2], poly[j][:2]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            c = not c
        j = i
    return c


def _segdist2(p, a, b):
    d = b - a
    t = max(0.0, min(1.0, (p - a).dot(d) / max(1e-12, d.length_squared)))
    return (p - a - d * t).length_squared


def triangulate(outer, holes=(), pts=(), clear=.012, rows=(), rings=()):
    """Constrained Delaunay fill of `outer` minus `holes` through the interior points `pts`.

    rows: heights of `pts` that get an edge along the whole row, so no long diagonal crosses a crease.
    No row runs through a headlight dish, and no row edge is longer than .55 m: a coarse layer
    would otherwise get chords straight across the cab.
    rings: closed point loops; their points join `pts` and their edges are kept where they clear the borders."""
    loops = [[Vector(p[:2]) for p in l] for l in (outer, *holes)]
    segs = [(l[i], l[(i + 1) % len(l)]) for l in loops for i in range(len(l))]
    v, e = [], []
    for l in loops:
        b = len(v)
        v += l
        e += [(b + i, b + (i + 1) % len(l)) for i in range(len(l))]
    c2 = clear * clear
    for p in pts:
        p = Vector(p[:2])
        if inside(p, loops[0]) and not any(inside(p, h) for h in loops[1:]) \
                and all(_segdist2(p, a, b) > c2 for a, b in segs):
            v.append(p)
    for l in rings:
        ids = []
        for p in l:
            p = Vector(p[:2])
            ok = inside(p, loops[0]) and not any(inside(p, h) for h in loops[1:]) \
                and all(_segdist2(p, a, b) > 36e-6 for a, b in segs)
            ids.append(len(v) if ok else None)
            if ok:
                v.append(p)
        for i, j in zip(ids, ids[1:] + ids[:1]):
            if i is not None and j is not None:
                e.append((i, j))
    if rows:
        done = {frozenset(x) for x in e}
        dish = lambda q: abs(q.x) < LF and math.hypot(S(q.x, q.y).x * (1 if q.x > 0 else -1) - math.copysign(DISH[0], q.x), q.y - DISH[1]) < DISH[2] + .012
        free = lambda q: inside(q, loops[0]) and not any(inside(q, h) for h in loops[1:]) and not dish(q)
        for z in rows:
            r = sorted((i for i, p in enumerate(v) if abs(p.y - z) < .0035), key=lambda i: v[i].x)
            for i, j in zip(r, r[1:]):
                if .008 < v[j].x - v[i].x < .55 and frozenset((i, j)) not in done \
                        and all(free(v[i].lerp(v[j], f)) for f in (.02, .1, .25, .4, .5, .6, .75, .9, .98)):
                    e.append((i, j))
    V, _, T, *_ = delaunay_2d_cdt(v, e, [], 0, 1e-6)
    keep, flat = [], []
    for t in T:
        a, b, c = (V[i] for i in t)
        ar = (b - a).cross(c - a)
        L = max((b - a).length, (c - b).length, (a - c).length)
        if abs(ar) < L * 2e-6:
            flat.append(t)
            continue
        m = (a + b + c) / 3
        if inside(m, loops[0]) and not any(inside(m, h) for h in loops[1:]):
            keep.append(t if ar > 0 else (t[0], t[2], t[1]))
    # a sliver a-b-c with b on the line a-c: give b to the neighbour across a-c instead (no T-junction)
    for _ in range(4):
        rest = []
        for t in flat:
            i = max(range(3), key=lambda k: (V[t[k]] - V[t[k - 1]]).length)
            c, a, b = t[i], t[i - 1], t[(i + 1) % 3]
            n = next((k for k, q in enumerate(keep) if a in q and c in q), None)
            if n is None:
                rest.append(t)
                continue
            q = keep.pop(n)
            for x, y in ((a, c), (c, a)):
                keep.append(tuple(b if v == x else v for v in q))
        flat = rest
    used = sorted({i for t in keep for i in t})
    ix = {o: n for n, o in enumerate(used)}
    return [V[i] for i in used], [tuple(ix[i] for i in t) for t in keep]


def grid(s0, s1, z0, z1, ds, dz, zs=None):
    ns, nz = max(1, round((s1 - s0) / ds)), max(1, round((z1 - z0) / dz))
    zz = zs or [z0 + (z1 - z0) * j / nz for j in range(nz + 1)]
    return [(s0 + (s1 - s0) * i / ns, z) for i in range(ns + 1) for z in zz if z0 - 1e-6 <= z <= z1 + 1e-6]


# ---------------------------------------------------------------- mesh builder
class Mesh:
    """Collects faces with material names, UVs (metres) and optional exact normals."""

    def __init__(self):
        self.v, self.f, self.m, self.uv, self.n, self.fn = [], [], [], [], {}, []

    def vert(self, co, n=None):
        self.v.append(Vector(co))
        if n is not None:
            self.n[len(self.v) - 1] = Vector(n)
        return len(self.v) - 1

    def face(self, idx, mat, uv=None, flat=False):
        idx = list(idx)
        if len(set(idx)) < 3:
            return
        self.f.append(idx)
        self.m.append(mat)
        # exact corner normals where every corner has one; flat=True opts a rim face out
        self.fn.append(None if flat or any(i not in self.n for i in idx) else [self.n[i] for i in idx])
        if uv is None:
            p = [self.v[i] for i in idx]
            nn = (p[1] - p[0]).cross(p[2] - p[0])
            k = max(range(3), key=lambda i: abs(nn[i]))
            a, b = [(1, 2), (0, 2), (0, 1)][k]
            uv = [(q[a], q[b]) for q in p]
        self.uv.append(uv)

    # -- panels cut from the body surface
    def panel(self, outer, holes=(), pts=(), thick=.022, mat='MAT_Body_KhakiGreen', inner=None,
              edge=None, lift=0.0, clear=.012, thick_fn=None, bulge=None, wrap=False, ipts=None, rows=(),
              rings=(), irings=()):
        """Solid (thick > 0) or single-sheet (thick = 0) panel from (s, z) loops.

        wrap: join the +SMAX and -SMAX borders on the tail centre line.
        lift: offset of the outer face along the normal. bulge(s, z): extra outward offset.
        ipts: separate (coarser) interior points for the inner layer; the rims still share their vertices."""
        def join(P, T):
            if not wrap:
                return T
            right = {round(p.y, 5): i for i, p in enumerate(P) if p.x > SMAX - 1e-5}
            rep = {i: right[round(p.y, 5)] for i, p in enumerate(P) if p.x < -SMAX + 1e-5}
            return [tuple(rep.get(i, i) for i in t) for t in T]
        P, T = triangulate(outer, holes, pts, clear, rows, rings)
        Tw = join(P, T)
        uvp = P
        nn = [N(p.x, p.y) for p in P]
        off = [lift + (bulge(p.x, p.y) if bulge else 0.0) for p in P]
        a = [self.vert(S(p.x, p.y) + n * o, n if not bulge else None) for p, n, o in zip(P, nn, off)]
        for t, w in zip(T, Tw):
            self.face([a[i] for i in w], mat, [tuple(uvp[i]) for i in t])
        if thick <= 0:
            return a
        Q, U = (P, T) if ipts is None else triangulate(outer, holes, ipts, clear, rows, irings)
        c = [self.vert(S(p.x, p.y) + N(p.x, p.y) * (lift + (bulge(p.x, p.y) if bulge else 0.0)
                                                    - (thick_fn(p.x, p.y) if thick_fn else thick)), -N(p.x, p.y)) for p in Q]
        for t, w in zip(U, join(Q, U)):
            self.face([c[w[i]] for i in (0, 2, 1)], inner or mat, [tuple(Q[t[i]]) for i in (0, 2, 1)])
        at = {(round(p.x, 5), round(p.y, 5)): i for p, i in zip(Q, c)}
        b = [at.get((round(p.x, 5), round(p.y, 5))) for p in P]  # None for points inside the outer layer only
        cnt = {}
        for t in Tw:
            for i in range(3):
                e = (t[i], t[(i + 1) % 3])
                cnt[e] = cnt.get(e, 0) + 1
        for (i, j) in cnt:
            if (j, i) in cnt:
                continue
            self.face([a[i], b[i], b[j], a[j]], edge or mat, flat=True)
        return a

    def sweep(self, path, frames, prof, mat, closed=True, caps=True):
        """Sweep the closed 2D profile [(out along b, along n)] over 3D `path`.

        frames: per path point (b, n) unit vectors: b = across the strip, n = surface normal."""
        rings = [[self.vert(p + b * u + n * w) for u, w in prof] for p, (b, n) in zip(path, frames)]
        k, m = len(prof), len(path)
        L = [0.0]
        for i in range(m):
            L.append(L[-1] + (path[(i + 1) % m] - path[i]).length)
        start = len(self.f)
        for i in range(m if closed else m - 1):
            r0, r1 = rings[i], rings[(i + 1) % m]
            for j in range(k):
                j2 = (j + 1) % k
                self.face([r0[j], r0[j2], r1[j2], r1[j]], mat,
                          [(L[i], j / k), (L[i], (j + 1) / k), (L[i + 1], (j + 1) / k), (L[i + 1], j / k)])
        if not closed and caps:
            self.fan(rings[0][::-1], mat)
            self.fan(rings[-1], mat)
        # outward orientation: test the signed volume of the new faces
        vol = 0.0
        for f in self.f[start:]:
            for a in range(1, len(f) - 1):
                vol += self.v[f[0]].dot(self.v[f[a]].cross(self.v[f[a + 1]]))
        if vol < 0:
            for i in range(start, len(self.f)):
                self.f[i] = self.f[i][::-1]
                self.uv[i] = self.uv[i][::-1]
        return rings

    def fan(self, idx, mat):
        """Cap a small ring with quads and one or two triangles (no N-gon, no centre fan)."""
        idx = list(idx)
        lo, hi = 0, len(idx) - 1
        while hi - lo >= 2:
            if hi - lo == 2:
                self.face([idx[lo], idx[lo + 1], idx[hi]], mat)
                return
            self.face([idx[lo], idx[lo + 1], idx[hi - 1], idx[hi]], mat)
            lo, hi = lo + 1, hi - 1

    def strip(self, loop, prof, mat, closed=True, lift=0.0):
        """Sweep a profile along an (s, z) contour lying on the body: seals, gutters, beads.

        Profile u > 0 points to the inside of the loop, w > 0 points out of the body."""
        P = [S(p[0], p[1]) + N(p[0], p[1]) * lift for p in loop]
        n = len(P)
        area = sum(loop[i - 1][0] * loop[i][1] - loop[i][0] * loop[i - 1][1] for i in range(n))
        sg = 1 if area > 0 else -1
        fr = []
        for i, p in enumerate(loop):
            a = P[i - 1] if (closed or i > 0) else P[i]
            b = P[(i + 1) % n] if (closed or i < n - 1) else P[i]
            t = (b - a).normalized()
            nn = N(p[0], p[1])
            fr.append((nn.cross(t).normalized() * sg, nn))
        return self.sweep(P, fr, prof, mat, closed)

    # -- plain solids
    def box(self, lo, hi, mat, M=None, bevel=0.0):
        lo, hi = Vector(lo), Vector(hi)
        b = min(bevel, *(abs(hi[i] - lo[i]) * .45 for i in range(3)))
        bm = bmesh.new()
        bmesh.ops.create_cube(bm, size=1)
        for v in bm.verts:
            v.co = Vector(((lo[i] + hi[i]) / 2 + v.co[i] * (hi[i] - lo[i]) for i in range(3)))
        if b > 1e-5:
            bmesh.ops.bevel(bm, geom=list(bm.edges), offset=b, segments=1, affect='EDGES', profile=.5)
        self.add_bm(bm, mat, M)

    def add_bm(self, bm, mat, M=None):
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.verts.index_update()
        ix = [self.vert(M @ v.co if M else v.co) for v in bm.verts]
        for f in bm.faces:
            i = [ix[v.index] for v in f.verts]
            self.fan(i, mat) if len(i) > 4 else self.face(i, mat)
        bm.free()

    def revolve(self, prof, mat, M=None, seg=24, mats=None):
        """Revolve [(radius, height)] about local +Z. Radius 0 ends are closed with a pole."""
        M = M or Matrix()
        rings = []
        for r, h in prof:
            if r < 1e-6:
                rings.append([self.vert(M @ Vector((0, 0, h)))] * seg)
            else:
                rings.append([self.vert(M @ Vector((r * math.cos(2 * math.pi * k / seg),
                                                    r * math.sin(2 * math.pi * k / seg), h))) for k in range(seg)])
        for i in range(len(prof) - 1):
            mt = mats[i] if mats else mat
            for k in range(seg):
                k2 = (k + 1) % seg
                q = [rings[i][k], rings[i][k2], rings[i + 1][k2], rings[i + 1][k]]
                q = [a for j, a in enumerate(q) if a != q[j - 1]]
                self.face(q, mt)

    def tube(self, pts, r, mat, seg=8, closed=False):
        pts = [Vector(p) for p in pts]
        up, fr, n = None, [], len(pts)
        for i in range(n):
            a = pts[i - 1] if (closed or i > 0) else pts[i]
            b = pts[(i + 1) % n] if (closed or i < n - 1) else pts[i]
            t = (b - a).normalized()
            if up is None:
                up = Vector((0, 0, 1)) if abs(t.z) < .9 else Vector((1, 0, 0))
            x = up.cross(t).normalized()
            up = t.cross(x).normalized()
            fr.append((x, up))
        self.sweep(pts, fr, [(r * math.cos(2 * math.pi * k / seg), r * math.sin(2 * math.pi * k / seg))
                             for k in range(seg)], mat, closed)

    # -- output
    def write(self, obj, sharp_deg=35.0, weld=1e-5):
        """Replace the mesh of `obj` (keeps name, origin, children). Input is in world space."""
        inv = obj.matrix_world.inverted()
        me = bpy.data.meshes.new(obj.name)
        me.from_pydata([inv @ v for v in self.v], [], self.f)
        names = list(dict.fromkeys(self.m))
        for nm in names:
            me.materials.append(bpy.data.materials[nm])
        ix = {n: i for i, n in enumerate(names)}
        me.polygons.foreach_set('material_index', [ix[m] for m in self.m])
        uv = me.uv_layers.new(name='UVMap')
        uv.data.foreach_set('uv', [c for u in self.uv for p in u for c in p])
        bad = me.validate(clean_customdata=False)
        for p in me.polygons:
            p.use_smooth = True
        bm = bmesh.new()
        bm.from_mesh(me)
        lay = bm.loops.layers.float_vector.new('xn')
        r3 = inv.to_3x3()
        for f, ns in zip(bm.faces, self.fn):
            if ns:
                for l, n in zip(f.loops, ns):
                    l[lay] = (r3 @ n).normalized()
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=weld)
        bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context='VERTS')
        lim = math.radians(sharp_deg)
        for e in bm.edges:
            e.smooth = len(e.link_faces) == 2 and e.calc_face_angle(0) <= lim
        bm.to_mesh(me)
        bm.free()
        old = obj.data
        obj.data = me
        for m in list(obj.modifiers):
            obj.modifiers.remove(m)
        if old and old.users == 0:
            bpy.data.meshes.remove(old)
        me.name = obj.name
        exact = [Vector(d.vector) for d in me.attributes['xn'].data]
        wn = [Vector(c.vector) for c in me.corner_normals]
        me.attributes.remove(me.attributes['xn'])
        me.normals_split_custom_set([(e if e.length > .5 else w)[:] for e, w in zip(exact, wn)])
        me.update()
        return bad
